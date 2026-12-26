import AppKit
import SwiftUI

/// Under a `.sql` file in the editor: the connection and schema it runs on,
/// Run (⌘↩), and what came back — a tab a statement, a grid or a message.
package struct SQLConsoleView: View {
    @ObservedObject package var console: SQLConsole
    @ObservedObject package var store: DatabaseStore
    @ObservedObject package var theme: ChromeTheme
    package let runStatement: () -> Void
    package let runAll: () -> Void
    package let newConnection: () -> Void
    /// A query from the history, written into the console.
    package var insert: (String) -> Void = { _ in }
    /// A trace's id, from a log line — to a Tempo connection's console.
    package var openTrace: (String) -> Void = { _ in }
    /// The statement at the caret, or the selection — what Save keeps.
    package var statement: () -> String? = { nil }
    /// Format Statement (DB-N10): the statement at the caret laid out, one undoable edit.
    package var format: () -> Void = {}
    /// The caret to where a run's statement failed.
    package var goToError: (SQLConsole.Run.ID) -> Void = { _ in }
    @ObservedObject private var keys = Keybindings.shared
    @State private var saving = false
    @State private var savedName = ""
    @State private var showingHistory = false
    /// The shown result's search, selection and inspector (DB-G6).
    @State private var search = ""
    @State private var selection: ResultSelection?
    /// The fetched rows sorted by the grid itself.
    @State private var sortedHere: GridSort?
    @FocusState private var searching: Bool
    /// The shown result drawn as a chart instead of its grid (DB-N7).
    @State private var charting = false
    /// The shown result's foreign keys both ways, by its run (DB-N4).
    @State private var relations: (run: UUID, relations: ResultRelations)?

    private var relationsKey: String {
        guard let run = console.current else { return "" }
        return "\(run.id.uuidString)/\(run.result?.columns.count ?? -1)/\(run.running)"
    }

    private func loadRelations() async {
        guard let run = console.current, !run.running, let result = run.result, result.hasRows, result.payload == nil, let session = console.session,
            session.isOpen, ResultRelations.kinds.contains(session.connection.kind), relations?.run != run.id
        else { return }
        if let read = await ResultRelations.read(sql: run.sql, columns: result.columns, session: session), !read.isEmpty {
            relations = (run.id, read)
        }
    }

    /// The relations of a run, when read for it.
    private func foreignKeys(of run: SQLConsole.Run) -> ResultRelations? {
        relations?.run == run.id ? relations?.relations : nil
    }
    @ObservedObject package var model = DatabaseModel.shared

    package var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(height: 1)
            toolbar
            if !console.runs.isEmpty {
                tabs
                Rectangle().fill(theme.border.opacity(0.6)).frame(height: 1)
                if let run = console.current { body(of: run) }
            }
        }
        // Refreshed only while it shows (DB-G12).
        .onAppear { console.visible = true }
        .onDisappear { console.visible = false }
        // Another result: its own search and selection.
        .onChange(of: console.current?.id) { _, _ in
            search = ""
            selection = nil
            charting = false
            sortedHere = nil
            console.browse.said = nil
        }
        .onChange(of: console.browse.focus) { _, place in
            if place == .search, console.browse.takes(.search) { searching = true }
        }
        // Its table's foreign keys, read once its rows are in (DB-N4).
        .task(id: relationsKey) { await loadRelations() }
        .background(theme.panelGround)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    // MARK: Toolbar

    private var toolbar: some View {
        HStack(spacing: 8) {
            Menu {
                ForEach(store.connections) { connection in
                    Button(connection.name) { console.use(connection) }
                }
                // Those of this run only, said so.
                ForEach(model.unsaved) { connection in
                    Button("\(connection.name) (not saved)" as String) { console.use(connection) }
                }
                if model.hasConnections { Divider() }
                Button("New Connection…", action: newConnection)
                if console.connection != nil { Button("No Connection") { console.use(nil) } }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "cylinder").font(.system(size: ChromeMetrics.text(10)))
                    Text(verbatim: console.connection?.name ?? "Choose a connection").font(.system(size: ChromeMetrics.text(11.5), weight: .medium)).lineLimit(1)
                    if let state = console.session?.state { stateDot(state) }
                }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .accessibilityIdentifier("consoleConnection")
            // Which console runs on production, said where Run is (DB-G2).
            if let connection = console.connection, connection.isProduction {
                DatabaseProductionLabel().accessibilityIdentifier("consoleProduction")
            }
            // A transaction the console left open, and its two ends (DB-G8).
            if console.session?.transactionOpen == true {
                Text("Transaction open").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).foregroundStyle(theme.orangeText)
                    .help("Its statements wait for Commit or Roll Back; a row save waits too, and closing or disconnecting asks first")
                    .accessibilityIdentifier("consoleTransaction")
                Button("Commit") { console.run(["COMMIT"]) }.controlSize(.small).disabled(console.isRunning)
                    .accessibilityIdentifier("consoleCommit")
                Button("Roll Back") { console.run(["ROLLBACK"]) }.controlSize(.small).disabled(console.isRunning)
                    .accessibilityIdentifier("consoleRollback")
            }
            if let session = console.session, session.connection.kind.isObservability {
                RangeMenu(session: session, console: console, theme: theme)
            } else if let session = console.session, !session.schemas.isEmpty {
                Menu {
                    ForEach(session.schemas, id: \.self) { schema in
                        Button(schema) { session.schema = schema }
                    }
                } label: {
                    Text(verbatim: session.schema ?? "schema").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .help("The schema completion and unqualified names are about")
            }
            Spacer(minLength: 4)
            if let connection = console.connection {
                Button {
                    showingHistory = true
                } label: {
                    Image(systemName: "clock.arrow.circlepath").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("What was run on this connection — searched, with when, rows and who; chosen, it goes into the console")
                .accessibilityLabel("History")
                .accessibilityIdentifier("consoleHistory")
                .popover(isPresented: $showingHistory, arrowEdge: .bottom) {
                    HistoryPopover(model: model, connection: connection, theme: theme) { sql in
                        showingHistory = false
                        insert(sql)
                    }
                }
            }
            if let connection = console.connection {
                Button {
                    savedName = statement().flatMap { connection.kind.subject(of: $0) } ?? ""
                    saving = true
                } label: {
                    Image(systemName: "bookmark").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Save the query at the caret — under the connection in the panel")
                .accessibilityLabel("Save Query")
                .accessibilityIdentifier("consoleSave")
                .popover(isPresented: $saving, arrowEdge: .bottom) { savePopover(connection) }
            }
            if let kind = console.connection?.kind, SQLFormatter.dialect(kind) != nil {
                Button(action: format) {
                    Image(systemName: "text.alignleft").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Format the statement at the caret, or the selection — a clause a line; only whitespace changes, and one Undo puts it back")
                .accessibilityLabel("Format Statement")
                .accessibilityIdentifier("consoleFormat")
            }
            if console.isRunning {
                ProgressView().controlSize(.mini)
                Button("Stop", action: console.stop).controlSize(.small)
            }
            // The plan of the statement at the caret (DB-G5).
            if let kind = console.connection?.kind, QueryPlan.kinds.contains(kind) {
                Menu {
                    Button("Explain") { explain(analyze: false) }
                    if QueryPlan.noAnalyze(kind) == nil { Button("Explain Analyze…") { explain(analyze: true) } }
                } label: {
                    Text("Explain").font(.system(size: ChromeMetrics.text(11.5)))
                } primaryAction: {
                    explain(analyze: false)
                }
                .controlSize(.small)
                .fixedSize()
                .disabled(console.isRunning)
                .help("The plan of the statement at the caret, or the selection — Explain Analyze runs it, asked first")
                .accessibilityIdentifier("consoleExplain")
            }
            Button(action: runStatement) {
                Label("Run", systemImage: "play.fill").font(.system(size: ChromeMetrics.text(11.5)))
            }
            .controlSize(.small)
            .disabled(console.connection == nil || console.isRunning)
            .help("Run the statement at the caret, or the selection (⌘↩)")
            .accessibilityIdentifier("consoleRun")
            Button("Run All", action: runAll)
                .controlSize(.small)
                .disabled(console.connection == nil || console.isRunning)
                .help("Run every statement of the file, in order")
        }
        .padding(.horizontal, 10)
        .frame(height: ChromeMetrics.row(32))
    }

    /// The brief gathered — the version, the tables' columns — then the window's sheet (DB-N1).
    private func askAgent(_ about: DatabaseAgentBrief.Subject, session: DatabaseSession, rows: QueryResult? = nil) {
        Task { @MainActor in
            let brief = await DatabaseAgentBrief.gather(about, session: session, rows: rows)
            DatabaseAgentBrief.present?(brief)
        }
    }

    private func explain(analyze: Bool) {
        guard let sql = statement(), !sql.isEmpty else { return }
        console.explain(sql, analyze: analyze)
    }

    private func savePopover(_ connection: DatabaseConnection) -> some View {
        let text = statement() ?? ""
        let replaced = Self.replaced(savedName, among: model.saved(for: connection.id))
        return VStack(alignment: .leading, spacing: 8) {
            Text("Save Query").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
            TextField("Name", text: $savedName).textFieldStyle(.roundedBorder).frame(width: 260)
                .onSubmit { keep(text, connection) }
            Text(verbatim: text.isEmpty ? "Put the caret in a query first." : text).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                .foregroundStyle(theme.text3).lineLimit(4).frame(width: 260, alignment: .leading)
            // The same name replaces: said before, never after (DB-U10).
            if let replaced {
                Text(verbatim: "Replaces the one saved as “\(replaced.name)”.").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                    .frame(width: 260, alignment: .leading).accessibilityIdentifier("consoleSaveReplaces")
            }
            HStack {
                Text(verbatim: "Under \(connection.name) in the panel").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                Spacer()
                Button(replaced == nil ? "Save" : "Replace") { keep(text, connection) }.keyboardShortcut(.defaultAction)
                    .disabled(text.isEmpty || savedName.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(12)
    }

    /// The saved query a name would replace — `DatabaseModel.save`'s rule:
    /// the same name, trimmed, on the connection. Pure.
    package static func replaced(_ name: String, among saved: [DatabaseModel.SavedQuery]) -> DatabaseModel.SavedQuery? {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return nil }
        return saved.first { $0.name == name }
    }

    private func keep(_ text: String, _ connection: DatabaseConnection) {
        guard !text.isEmpty, !savedName.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        model.save(savedName, text: text, on: connection.id)
        // The panel shows where it went.
        model.expanded.insert(connection.id.uuidString)
        model.expanded.insert("\(connection.id.uuidString)/saved")
        saving = false
    }

    private func stateDot(_ state: DatabaseSession.State) -> some View {
        DatabaseStatusDot.dot(state, theme: theme) ?? StatusDot(.idle, color: theme.text3, label: "Closed", size: 6)
    }

    // MARK: Results

    private var tabs: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 2) {
                ForEach(Array(console.runs.enumerated()), id: \.element.id) { index, run in
                    let picked = run.id == (console.current?.id)
                    HStack(spacing: 4) {
                        if run.running {
                            ProgressView().controlSize(.mini).scaleEffect(0.7)
                        } else if run.error != nil {
                            Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(DiffColors.removed)
                        }
                        if let connection = console.connection, connection.isProduction { DatabaseProductionLabel(compact: true) }
                        Text(verbatim: Self.title(run, index: index, kind: console.connection?.kind ?? .postgres)).font(.system(size: ChromeMetrics.text(11))).lineLimit(1)
                        Button {
                            console.requestClose(run)
                        } label: {
                            Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(7), weight: .bold))
                        }
                        .buttonStyle(.plain)
                        .opacity(picked ? 1 : 0.5)
                        .accessibilityLabel("Close Result")
                    }
                    .foregroundStyle(picked ? theme.text : theme.text2)
                    .padding(.horizontal, 8)
                    .frame(height: ChromeMetrics.row(22))
                    .background(RoundedRectangle(cornerRadius: 5).fill(picked ? theme.selected : .clear))
                    .contentShape(Rectangle())
                    .onTapGesture { console.selected = run.id }
                    .help(run.sql)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
        }
    }

    /// A tab's name: the statement's verb and its first table, else its start.
    package static func title(_ run: SQLConsole.Run, index: Int, kind: DatabaseKind = .postgres) -> String {
        if kind.isObservability { return kind.subject(of: run.sql) ?? "Query \(index + 1)" }
        // `GET orders/_search`, as it was written.
        if kind.isSearch { return (try? SearchRequest.parse(run.sql)).map { "\($0.method) \($0.route.dropFirst().prefix(40))" } ?? "Request \(index + 1)" }
        // insertOne stays insertOne: capitalized would say Insertone.
        let verb = kind.isMongo ? kind.verb(of: run.sql) : kind.verb(of: run.sql).capitalized
        if let table = kind.subject(of: run.sql) { return "\(verb) \(table)" }
        return verb.isEmpty ? "Result \(index + 1)" : verb
    }

    @ViewBuilder private func body(of run: SQLConsole.Run) -> some View {
        if let error = run.error {
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    Text(verbatim: error).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(DiffColors.removed)
                        .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    HStack(spacing: 8) {
                        // Where the server said it is, still in the text.
                        if console.errorRange(of: run) != nil {
                            Button("Go to Error") { goToError(run.id) }
                                .controlSize(.small)
                                .help(KeyHints.help("The caret to where the server says it failed" as String, command: "database.goToError", keys: keys))
                                .accessibilityIdentifier("consoleGoToError")
                        }
                        // Why it failed, to an agent (DB-N1): the engine, the statement masked, the error, its tables.
                        if let session = console.session, DatabaseAgentBrief.present != nil, !run.sql.isEmpty, !error.hasPrefix("Stop") {
                            Button("Ask Why") { askAgent(.failed(sql: run.sql, error: error), session: session) }
                                .controlSize(.small)
                                .help("The engine and its version, the statement with secrets masked, this error and its tables' columns — to an agent's prompt, each part yours to leave out")
                                .accessibilityIdentifier("consoleAskAgent")
                        }
                    }
                    // The connection went (DB-U7): open it again, then run the statement again.
                    if error.hasPrefix(DatabaseSession.lostPrefix), let session = console.session, session.lost {
                        HStack(spacing: 8) {
                            Button("Reconnect") { Task { await session.reconnect(byPerson: true) } }.controlSize(.small)
                                .accessibilityIdentifier("consoleReconnect")
                            Button("Reconnect and Run Again") {
                                let sql = run.sql
                                Task {
                                    await session.reconnect(byPerson: true)
                                    if session.isOpen { console.run([sql]) }
                                }
                            }
                            .controlSize(.small)
                        }
                    }
                }
                .padding(12)
            }
        } else if let plan = run.plan {
            QueryPlanView(plan: plan, theme: theme)
        } else if let tail = run.tail {
            // Its own identity: another TAIL's tab picked hides this one.
            KafkaTailView(tail: tail, theme: theme).id(tail.id)
        } else if let result = run.result {
            if let payload = result.payload {
                ObservabilityResultView(
                    run: run, payload: payload, result: result, console: console, theme: theme,
                    openTrace: { id in
                        // Tempo's own console opens it as a tab; Loki's asks a Tempo connection.
                        if console.connection?.kind == .tempo { console.run([id]) } else { openTrace(id) }
                    },
                    grid: { AnyView(ResultGrid(result: result, theme: theme, table: "result")) })
                status(result, sql: run.sql)
            } else if result.hasRows {
                let table = SQLText.tables(in: run.sql).first?.name ?? "table_name"
                if charting, ResultChart.chartable(result) {
                    // The rows drawn (DB-N7); the grid a press away.
                    ResultChartView(result: result, theme: theme).id(run.id)
                    status(result, sql: run.sql, run: run)
                } else if let editor = console.editor(for: run) {
                    filterBar(run)
                    besideRecord(run) {
                        EditableGrid(
                            result: result, editor: editor, theme: theme, table: table, kind: console.connection?.kind, search: search,
                            selectionChanged: { selection = $0 }, relations: foreignKeys(of: run), open: { console.run([$0]) },
                            console: console, run: run, shown: console.shown(run), sortedHere: { sortedHere = $0 })
                    }
                    status(result, sql: run.sql, editor: editor, run: run)
                } else {
                    filterBar(run)
                    besideRecord(run) {
                        ResultGrid(
                            result: result, theme: theme, table: table, kind: console.connection?.kind, search: search,
                            selectionChanged: { selection = $0 }, relations: foreignKeys(of: run), open: { console.run([$0]) },
                            console: console, run: run, shown: console.shown(run), sortedHere: { sortedHere = $0 })
                    }
                    status(result, sql: run.sql, run: run)
                }
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: Self.summary(result)).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text)
                    Text(verbatim: run.sql).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3).lineLimit(3)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding(12)
            }
        } else {
            Text("Running…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// The bar over the rows of one table: hidden until asked for, or while there is a filter.
    @ViewBuilder private func filterBar(_ run: SQLConsole.Run) -> some View {
        if console.showsBar(run), let read = console.browsed(run) {
            ResultFilterBar(console: console, browse: console.browse, theme: theme, run: run, read: read).id(run.id)
            Rectangle().fill(theme.border.opacity(0.6)).frame(height: 1)
        }
    }

    /// The grid, and the selected row as a record beside it (DB-G6) — less of a narrow pane.
    private func besideRecord(_ run: SQLConsole.Run, @ViewBuilder grid: () -> some View) -> some View {
        let grid = grid()
        return GeometryReader { room in
            HStack(spacing: 0) {
                grid
                if console.browse.inspecting {
                    Rectangle().fill(theme.border.opacity(0.6)).frame(width: 1)
                    ResultRecordView(console: console, browse: console.browse, theme: theme, run: run, selection: selection, shown: console.shown(run))
                        .frame(width: min(300, max(150, room.size.width * 0.45)))
                }
            }
        }
    }

    private func columnsButton(_ result: QueryResult, run: SQLConsole.Run) -> some View {
        let shown = console.shown(run)
        let hidden = result.columns.count - shown.count
        return Button {
            console.browse.listingColumns.toggle()
        } label: {
            HStack(spacing: 2) {
                Image(systemName: "rectangle.split.3x1").font(.system(size: ChromeMetrics.text(11)))
                if hidden > 0 { Text(verbatim: "\(hidden) hidden").font(ChromeText.supporting.font()).lineLimit(1).fixedSize() }
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(hidden > 0 ? theme.accentText : theme.text2)
        .help("Which columns show (c in the rows; h hides one) — copies and saves have those shown")
        .accessibilityLabel(hidden > 0 ? "Columns, \(hidden) hidden" : "Columns")
        .accessibilityIdentifier("consoleColumns")
        .popover(isPresented: Binding(get: { console.browse.listingColumns }, set: { console.browse.listingColumns = $0 }), arrowEdge: .bottom) {
            ResultColumnsList(browse: console.browse, theme: theme, columns: result.columns, types: result.types, key: console.layoutKey(run))
        }
    }

    /// The status bar's sort, said whole.
    private func here(_ words: String) -> String {
        sortedHere == nil ? "\(words): the database sorted the whole table (the statement's ORDER BY)" : "\(words): sorted here; the database wasn't asked"
    }

    /// Which of the two sorts the rows are in: the server's, over the whole
    /// table, or the grid's own over the rows fetched. Nil for neither. Pure.
    package static func sortWords(_ read: TableBrowse?, here: GridSort?) -> String? {
        if let read {
            guard let first = read.sort.first else { return nil }
            let more = read.sort.count > 1 ? " and \(read.sort.count - 1) more" : ""
            return "\(first.column ?? first.text)\(first.column == nil ? "" : first.ascending ? " ↑" : " ↓")\(more), server-sorted"
        }
        return here.map { "\($0.column) \($0.ascending ? "↑" : "↓"), fetched rows only" }
    }

    /// Over the save formats when columns are hidden; nil when none is. Pure.
    package static func columnsWords(shown: Int, of all: Int) -> String? {
        shown < all ? "\(shown) of \(all) Columns, Those Shown" : nil
    }

    package static func summary(_ result: QueryResult) -> String {
        var parts: [String] = []
        if result.hasRows {
            parts.append(result.truncated ? "first \(result.rows.count) rows" : "\(result.rows.count) row\(result.rows.count == 1 ? "" : "s")")
        } else if let affected = result.affected {
            parts.append("\(affected) row\(affected == 1 ? "" : "s") affected")
        } else {
            parts.append(result.message ?? "Done")
        }
        parts.append(Self.duration(result.duration))
        if result.hasRows, let message = result.message { parts.append(message) }
        return parts.joined(separator: " · ")
    }

    package static func duration(_ seconds: TimeInterval) -> String { InfoText.duration(seconds) }

    private func status(_ result: QueryResult, sql: String, editor: ResultEditor? = nil, run: SQLConsole.Run? = nil) -> some View {
        HStack(spacing: 8) {
            Text(verbatim: Self.summary(result)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(result.truncated ? theme.orangeText : theme.text3)
                .help(result.truncated ? "More rows than Settings ▸ Database ▸ Rows fetched" : "")
                .lineLimit(1)
                .layoutPriority(2)
            if let run, let words = Self.sortWords(console.browsed(run), here: sortedHere) {
                Text(verbatim: words).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.head)
                    .layoutPriority(1)
                    .help(here(words))
                    .accessibilityIdentifier("consoleSorted")
            }
            // Why the last key did nothing.
            if run != nil, let said = console.browse.said {
                Text(verbatim: said).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText).lineLimit(1).help(said)
                    .accessibilityIdentifier("consoleSaid")
            }
            // A cut read, run again for more — said so (DB-G6).
            if let run, result.truncated, (console.connection?.kind ?? .postgres).onlyReads(sql) {
                let step = Settings.shared.databaseRowLimit
                Button("Load \(step) More" as String) { console.loadMore(run.id) }
                    .buttonStyle(.plain).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.accentText)
                    .disabled(console.isRunning || console.unsavedEdits(in: run) > 0)
                    .help(
                        "Runs the statement again for up to \(SQLConsole.nextLimit(after: run.limit, step: step)) rows"
                            + (console.unsavedEdits(in: run) > 0 ? " — save or discard the row edits first" : "")
                    )
                    .accessibilityIdentifier("consoleLoadMore")
            }
            if let editor { EditBar(editor: editor, theme: theme) }
            if let run, result.hasRows {
                if let summary = selection?.summary {
                    Text(verbatim: summary).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                        .accessibilityIdentifier("consoleSelection")
                }
                Spacer(minLength: 0)
                // Only the rows fetched are searched: said in its prompt.
                TextField("Search fetched rows", text: $search).textFieldStyle(.roundedBorder).controlSize(.small).frame(minWidth: 60, maxWidth: 160)
                    .focused($searching)
                    .onExitCommand { console.browse.ask(.grid) }
                    .help("Shows only the fetched rows holding every word — the database isn't asked")
                    .accessibilityIdentifier("consoleSearch")
                if ResultChart.chartable(result) {
                    Button {
                        charting.toggle()
                    } label: {
                        Image(systemName: charting ? "tablecells" : "chart.xyaxis.line").font(.system(size: ChromeMetrics.text(11)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(charting ? theme.accentText : theme.text2)
                    .help(charting ? "Back to the rows" : "Draw the rows fetched: a time or text column along the bottom, the numbers as lines or bars")
                    .accessibilityLabel(charting ? "Show Rows" : "Show Chart")
                    .accessibilityIdentifier("consoleChart")
                }
                if console.browsed(run) != nil {
                    Button {
                        if console.showsBar(run) { console.closeFilter(run.id) } else { console.openFilter() }
                    } label: {
                        Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(11)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(console.showsBar(run) ? theme.accentText : theme.text2)
                    .help("Filter the table on the server: the statement's WHERE (/ in the rows)")
                    .accessibilityLabel("Filter Rows")
                    .accessibilityIdentifier("consoleFilter")
                }
                columnsButton(result, run: run)
                Button {
                    console.browse.inspecting.toggle()
                } label: {
                    Image(systemName: "sidebar.right").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(console.browse.inspecting ? theme.accentText : theme.text2)
                .help("The selected row as a record: a name and a value a line, long ones whole (Space in the rows)")
                .accessibilityLabel(console.browse.inspecting ? "Hide Record" : "Show Record")
                .accessibilityIdentifier("consoleInspect")
                // Why it was slow, to an agent (DB-N1): the selected rows only when ticked in the sheet.
                if let session = console.session, DatabaseAgentBrief.present != nil, SQLParameters.dialect(session.connection.kind) != nil {
                    Button {
                        let rows = selection.map { QueryResult(columns: $0.columns, rows: $0.rows).only(console.shown(run)) }
                        askAgent(.ran(sql: sql, duration: result.duration, rows: result.rows.count), session: session, rows: rows)
                    } label: {
                        Image(systemName: "sparkles").font(.system(size: ChromeMetrics.text(11)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.text2)
                    .help("Ask an agent about this statement — its plan, its speed; the selected rows go only if you tick them in the sheet")
                    .accessibilityLabel("Ask an Agent About This Statement")
                    .accessibilityIdentifier("consoleAskAgentResult")
                }
            } else {
                Spacer(minLength: 0)
            }
            Menu {
                // What is saved is what is shown: said over the formats.
                if let run, let words = Self.columnsWords(shown: console.shown(run).count, of: result.columns.count) {
                    Button(words) {}.disabled(true)
                    Divider()
                }
                ForEach(ResultExport.Format.allCases) { format in
                    Button(Self.saveTitle(format, result: result)) { save(run.map { result.only(console.shown($0)) } ?? result, sql: sql, format: format) }
                }
                // Cut at the row limit: a read is run again for every row (DB-U8).
                if result.truncated, (console.connection?.kind ?? .postgres).onlyReads(sql) {
                    Divider()
                    ForEach(ResultExport.Format.allCases) { format in
                        Button("Save All Rows as \(format.title)…" as String) { saveAll(sql: sql, format: format, run: run) }
                    }
                }
            } label: {
                Image(systemName: "square.and.arrow.down").font(.system(size: ChromeMetrics.text(11)))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("Save the rows")
            .accessibilityLabel("Save Rows")
        }
        .padding(.horizontal, 10)
        .frame(height: ChromeMetrics.row(24))
    }

    /// A save's title: what it writes — the first N rows when the result
    /// was cut at the limit, never "Save as" over a part. Pure.
    package static func saveTitle(_ format: ResultExport.Format, result: QueryResult) -> String {
        result.truncated ? "Save the First \(result.rows.count) Rows as \(format.title)…" : "Save as \(format.title)…"
    }

    /// The rows as a file of `format` — INSERTs in the connection's own
    /// quoting, each column's type deciding a number. Pure.
    package static func fileText(_ result: QueryResult, format: ResultExport.Format, table: String, kind: DatabaseKind) -> String {
        ResultExport.text(format, columns: result.columns, rows: result.rows, table: table, insert: kind.insertStyle(types: result.types))
    }

    private func save(_ result: QueryResult, sql: String, format: ResultExport.Format) {
        let kind = console.connection?.kind ?? .postgres
        let table = kind.subject(of: sql) ?? "result"
        guard let url = Self.askWhere(table: table, format: format) else { return }
        Self.write(Self.fileText(result, format: format, table: table, kind: kind), to: url)
    }

    /// Save All Rows: the read run again up to `SQLConsole.allRowsCap`, then
    /// written — a failure of either said.
    private func saveAll(sql: String, format: ResultExport.Format, run: SQLConsole.Run?) {
        let kind = console.connection?.kind ?? .postgres
        let table = kind.subject(of: sql) ?? "result"
        guard let url = Self.askWhere(table: table, format: format) else { return }
        let console = self.console
        Task { @MainActor in
            do {
                var result = try await console.allRows(of: sql)
                // The same statement's columns, those shown.
                if let run, result.columns == run.result?.columns { result = result.only(console.shown(run)) }
                Self.write(Self.fileText(result, format: format, table: table, kind: kind), to: url)
            } catch {
                Self.report(error)
            }
        }
    }

    @MainActor private static func askWhere(table: String, format: ResultExport.Format) -> URL? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "\(table).\(format.fileExtension)"
        guard panel.runModal() == .OK else { return nil }
        return panel.url
    }

    /// Written, or why not said — never a silent nothing (DB-U8).
    @MainActor private static func write(_ text: String, to url: URL) {
        do {
            try text.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            report(error)
        }
    }

    @MainActor private static func report(_ error: Error) {
        if let window = NSApp.keyWindow {
            NSAlert(error: error).beginSheetModal(for: window)
        } else {
            NSAlert(error: error).runModal()
        }
    }
}

/// The window a Prometheus, Loki or Tempo console's queries look at.
private struct RangeMenu: View {
    @ObservedObject var session: DatabaseSession
    @ObservedObject var console: SQLConsole
    @ObservedObject var theme: ChromeTheme
    @State private var custom = false
    @State private var start = Date().addingTimeInterval(-3600)
    @State private var end = Date()

    var body: some View {
        HStack(spacing: 6) {
            Menu {
                ForEach(TimeRange.allCases) { range in
                    Button(range.title) { session.range = range }
                }
                Divider()
                // From one time to another (DB-G12).
                Button("Custom…") {
                    let window = session.range.window()
                    start = window.start
                    end = window.end
                    custom = true
                }
            } label: {
                HStack(spacing: 3) {
                    Image(systemName: "clock").font(.system(size: ChromeMetrics.text(10)))
                    Text(verbatim: session.range.title).font(.system(size: ChromeMetrics.text(11.5)))
                }
                .foregroundStyle(theme.text2)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("The window every query looks at — up to now, or Custom; a graph's dragged span sets it too")
            .accessibilityIdentifier("consoleRange")
            .popover(isPresented: $custom, arrowEdge: .bottom) { customPopover }
            if session.connection.kind == .prometheus {
                Menu {
                    ForEach(ObservabilityRefresh.allCases) { every in
                        Button(every.title) { console.refreshEvery = every }
                    }
                } label: {
                    HStack(spacing: 3) {
                        Image(systemName: "arrow.clockwise").font(.system(size: ChromeMetrics.text(10)))
                        if console.refreshEvery != .off { Text(verbatim: console.refreshEvery.title).font(.system(size: ChromeMetrics.text(11))) }
                    }
                    .foregroundStyle(console.refreshEvery == .off ? theme.text3 : theme.text2)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .help(
                    session.range.isCustom
                        ? "A Custom window doesn't move: its graph isn't refreshed" : "Ask the graph again on its own, only while the console shows"
                )
                .accessibilityIdentifier("consoleRefresh")
            }
        }
    }

    private var customPopover: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Custom Window").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
            DatePicker("From", selection: $start, displayedComponents: [.date, .hourAndMinute])
            DatePicker("To", selection: $end, displayedComponents: [.date, .hourAndMinute])
            if end <= start {
                Text("“To” comes after “From”.").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
            }
            HStack {
                Spacer()
                Button("Cancel") { custom = false }
                Button("Apply") {
                    session.range = .between(start, end)
                    custom = false
                }
                .keyboardShortcut(.defaultAction)
                .disabled(end <= start)
            }
        }
        .padding(12)
        .frame(width: 300)
    }
}

/// A result whose rows may be edited: the grid redrawn as its changes do.
private struct EditableGrid: View {
    let result: QueryResult
    @ObservedObject var editor: ResultEditor
    @ObservedObject var theme: ChromeTheme
    let table: String
    let kind: DatabaseKind?
    var search = ""
    var selectionChanged: ((ResultSelection) -> Void)? = nil
    var relations: ResultRelations? = nil
    var open: ((String) -> Void)? = nil
    var console: SQLConsole? = nil
    var run: SQLConsole.Run? = nil
    var shown: [Int]? = nil
    var sortedHere: ((GridSort?) -> Void)? = nil

    var body: some View {
        ResultGrid(
            result: result, theme: theme, table: table, editor: editor, edits: editor.edits, editable: editor.editable, kind: kind, search: search,
            selectionChanged: selectionChanged, relations: relations, open: open, console: console, run: run, shown: shown, sortedHere: sortedHere)
    }
}

/// Beside a result's summary: whether its rows can be edited (and why not),
/// then — with changes pending — how many, their statements, Discard, Save.
package struct EditBar: View {
    @ObservedObject package var editor: ResultEditor
    @ObservedObject package var theme: ChromeTheme
    @State private var previewing = false
    @State private var preview = ""
    @State private var showingWhy = false
    @State private var showingError = false

    package var body: some View {
        HStack(spacing: 6) {
            switch editor.state {
            case .checking:
                EmptyView()
            case .refused(let why):
                if !why.isEmpty {
                    // Why, a press away — not only a tooltip (DB-U13).
                    Button {
                        showingWhy = true
                    } label: {
                        Label("Read only", systemImage: "lock").labelStyle(.titleAndIcon)
                            .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                    }
                    .buttonStyle(.plain)
                    .help(why)
                    .accessibilityLabel("Read only")
                    .accessibilityHint(Text(verbatim: why))
                    .accessibilityIdentifier("editRefused")
                    .popover(isPresented: $showingWhy, arrowEdge: .bottom) {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Why these rows can't be edited").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                            Text(verbatim: why).font(.system(size: ChromeMetrics.text(11.5))).textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .padding(12)
                        .frame(width: 340, alignment: .leading)
                    }
                }
            case .editable(let result):
                if editor.edits.isEmpty {
                    Image(systemName: "pencil").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                        .help(
                            "Double-click a cell to edit it; the menu adds, duplicates and deletes rows. Rows are found by their \(result.key.summary)." as String
                                + (result.key.note.map { " \($0)" } ?? ""))
                    if let label = result.key.label {
                        Text(verbatim: label).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                            .help(result.key.note ?? label).accessibilityIdentifier("editNote")
                    }
                    Button("+ Row") { editor.addRow() }.buttonStyle(.plain).font(.system(size: ChromeMetrics.text(10.5)))
                        .foregroundStyle(theme.accentText).help("A new row, its columns DEFAULT until set")
                } else {
                    Text(verbatim: "\(editor.edits.count) change\(editor.edits.count == 1 ? "" : "s")")
                        .font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).foregroundStyle(theme.orangeText)
                        .accessibilityIdentifier("editCount")
                    Button("Preview") {
                        Task {
                            preview = await editor.preview()
                            previewing = true
                        }
                    }
                    .controlSize(.small)
                    .help(editor.editable?.key.note ?? "The statements Save runs, in one transaction")
                    .popover(isPresented: $previewing, arrowEdge: .bottom) {
                        ScrollView {
                            Text(verbatim: preview).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading).padding(10)
                        }
                        .frame(width: 520, height: 220)
                    }
                    Button("Discard") { editor.discard() }.controlSize(.small)
                    if editor.saving {
                        ProgressView().controlSize(.mini)
                    } else {
                        Button("Save") { Task { await editor.save() } }.controlSize(.small)
                            .help(editor.editable?.key.note.map { "Ask, then run them. \($0)" } ?? "Ask, then run every change in one transaction and read the rows again")
                            .accessibilityIdentifier("editSave")
                    }
                }
            }
            if let error = editor.error {
                // The whole error, and what Save ran, a press away (DB-U13).
                Button {
                    showingError = true
                } label: {
                    Text(verbatim: error).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(DiffColors.removed).lineLimit(1).truncationMode(.middle)
                }
                .buttonStyle(.plain)
                .help(error)
                .accessibilityIdentifier("editError")
                .popover(isPresented: $showingError, arrowEdge: .bottom) {
                    ScrollView {
                        Text(verbatim: Self.errorDetail(error, statements: editor.failedStatements))
                            .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading).padding(10)
                    }
                    .frame(width: 520, height: 220)
                }
            }
        }
    }

    /// A Save's failure as its popover says it: the server's words, then
    /// the statements it ran together — none kept. Pure.
    package static func errorDetail(_ error: String, statements: String?) -> String {
        guard let statements, !statements.isEmpty else { return error }
        return error + "\n\nSave ran these in one transaction; none of them were kept:\n\n" + statements
    }
}


/// Explain's tab: the plan as an indented tree, each level a step in,
/// copied whole (DB-G5).
package struct QueryPlanView: View {
    package let plan: QueryPlan
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        VStack(spacing: 0) {
            ScrollView([.vertical, .horizontal]) {
                LazyVStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(plan.nodes.enumerated()), id: \.offset) { _, node in
                        HStack(alignment: .firstTextBaseline, spacing: 4) {
                            if node.depth > 0 { Text(verbatim: "↳").foregroundStyle(theme.text3) }
                            Text(verbatim: node.text).foregroundStyle(node.depth == 0 ? theme.text : theme.text2).textSelection(.enabled)
                        }
                        .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                        .padding(.leading, CGFloat(node.depth) * 16)
                        .fixedSize()
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: 8) {
                Text(verbatim: plan.analyzed ? "Explain Analyze — the statement ran; its times are real" : "Explain — how it would run; nothing ran")
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                Spacer(minLength: 0)
                Button("Copy Plan") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(plan.text, forType: .string)
                }
                .controlSize(.small)
            }
            .padding(.horizontal, 10)
            .frame(height: ChromeMetrics.row(24))
        }
        .accessibilityIdentifier("consolePlan")
    }
}
