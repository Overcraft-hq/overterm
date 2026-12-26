import AppKit
import Combine
import SwiftUI

/// A `.sql` file in the editor is a console: the connection it runs on and
/// what its statements gave back, under its text (SQLConsoleView). ⌘↩ runs
/// the statement at the caret — or the selection — as DataGrip's does.
extension EditorViewController {
    /// The window's: a new connection asked for from a console's menu.
    package static var onNewDatabaseConnection: (() -> Void)?
    /// A trace's id from a log line: opened in a Tempo connection's console.
    package static var onOpenTrace: ((String) -> Void)?
    /// A table's structure, in the Database panel.
    package static var onShowTable: ((DatabaseConnection, CatalogTable) -> Void)?

    package func attachConsole(_ buffer: EditorBuffer) {
        guard Settings.shared.databaseEnabled, let url = buffer.url, url.pathExtension.lowercased() == "sql",
            buffer.document.unavailable == nil
        else { return }
        let console = SQLConsole(file: url, model: DatabaseModel.shared)
        console.confirm = { [weak self, weak console] sql, why in
            guard let connection = console?.connection else { return false }
            return await self?.confirmDestructive(sql, why: why, on: connection) ?? false
        }
        console.confirmNamed = { [weak self] confirmation in
            guard let window = self?.view.window else { return nil }
            return await confirmation.ask(on: window)
        }
        console.confirmWrite = { [weak self] confirmation in
            guard let window = self?.view.window else { return false }
            return DatabaseProduction.accepts(await confirmation.ask(on: window), for: confirmation)
        }
        console.askParameters = { [weak self] names, remembered in
            guard let window = self?.view.window else { return nil }
            return await Self.askParameters(names, remembered: remembered, on: window)
        }
        console.confirmDiscard = { [weak self] edits in
            guard let window = self?.view.window else { return false }
            return await Self.askDiscardRowEdits(edits, on: window)
        }
        // A filter or a header's sort, once the server answered, is an edit to the text: Undo gives the old statement back.
        console.rewrite = { [weak self, weak buffer] old, new in
            guard let self, let buffer else { return }
            self.rewriteConsole(buffer, old: old, new: new)
        }
        console.placesChanged = { [weak self, weak buffer] in
            guard let self, let buffer else { return }
            self.showConsoleErrors(buffer)
        }
        buffer.sqlConsole = console
        if let session = console.session { Task { await session.open() } }
    }

    /// The console of the buffer showing, or none.
    package func showConsole(_ buffer: EditorBuffer?) {
        guard isViewLoaded, let consoleHost else { return }
        consoleObserver = nil
        guard let console = buffer?.sqlConsole else {
            // The detail's YAML tab draws its bar over the editor itself.
            // A manifest's or a Terraform folder's bar in the same place (`EditorHooks.panel`).
            if let buffer, !embedded, Self.hooks.panel.contains(where: { $0(self, buffer) }) { return }
            consoleHost.rootView = AnyView(EmptyView())
            consoleHeight.constant = 0
            return
        }
        consoleHost.rootView = AnyView(
            VStack(spacing: 0) {
                ConsoleDragEdge(height: { [weak self] in self?.consoleHeight.constant ?? 0 }) { [weak self] height in
                    self?.resizeConsole(to: height)
                }
                SQLConsoleView(
                    console: console, store: DatabaseModel.shared.store, theme: chrome,
                    runStatement: { [weak self] in _ = self?.runConsoleStatement() },
                    runAll: { [weak self] in self?.runConsoleAll() },
                    newConnection: { Self.onNewDatabaseConnection?() },
                    insert: { [weak self] sql in self?.insertIntoConsole(sql) },
                    openTrace: { id in Self.onOpenTrace?(id) },
                    statement: { [weak self] in self?.consoleStatementText() },
                    format: { [weak self] in _ = self?.formatConsoleStatement() },
                    goToError: { [weak self] id in _ = self?.goToConsoleError(of: id) })
            })
        // Results arriving make room for them; the toolbar alone is a strip.
        consoleObserver = console.$runs.map(\.isEmpty).removeDuplicates().sink { [weak self] empty in
            guard let self else { return }
            self.consoleHeight.constant = empty ? 33 : self.consoleResultsHeight
        }
    }

    /// The selection, else the statement at the caret — as ⌘↩ would run it.
    package func consoleStatementText() -> String? {
        guard let console = active?.sqlConsole else { return nil }
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        if selection.length > 0 { return text.substring(with: selection).trimmingCharacters(in: .whitespacesAndNewlines) }
        let kind = console.connection?.kind ?? .postgres
        return kind.statement(at: selection.location, in: text as String).map { text.substring(with: $0).trimmingCharacters(in: .whitespacesAndNewlines) }
    }

    private func resizeConsole(to height: CGFloat) {
        let limit = max(120, view.bounds.height - 160)
        consoleResultsHeight = min(max(height, 80), limit)
        consoleHeight.constant = consoleResultsHeight
    }

    /// A query from the history, on a line of its own at the caret's
    /// statement's end, the caret on it — ⌘↩ runs it.
    package func insertIntoConsole(_ sql: String) {
        guard let buffer = active else { return }
        let text = textView.string as NSString
        let caret = textView.selectedRange().location
        let kind = buffer.sqlConsole?.connection?.kind ?? .postgres
        let end = kind.statement(at: caret, in: text as String).map(NSMaxRange) ?? text.length
        let line = text.lineRange(for: NSRange(location: min(end, text.length), length: 0))
        let at = min(NSMaxRange(line), text.length)
        let lead = at > 0 && text.character(at: at - 1) != 0x0A ? "\n\n" : "\n"
        let statement = sql.trimmingCharacters(in: .whitespacesAndNewlines)
        // A Redis command or a mongo shell statement is its line; SQL ends with a semicolon.
        // A search request ends at a blank line, so one goes before it.
        let terminator = kind.consoleText?.terminator ?? (kind.isRedis || kind.isMongo || kind.isSearch ? "" : ";")
        // An Oracle block ends at a `/` line, as SQL*Plus has it.
        let close = kind == .oracle && OracleText.isBlock(statement) ? (statement.hasSuffix(";") ? "" : ";") + "\n/" : nil
        let piece =
            (kind.isSearch ? "\n" : "") + lead + statement + (close ?? (statement.hasSuffix(terminator) ? "" : terminator)) + "\n"
        replaceText(of: buffer, with: text.replacingCharacters(in: NSRange(location: at, length: 0), with: piece))
        textView.setSelectedRange(NSRange(location: at + (lead as NSString).length, length: 0))
        textView.scrollRangeToVisible(textView.selectedRange())
        focus()
    }

    /// The statement a result's bar or header wrote again, in the text where
    /// the old one is; one changed by hand since is left, the new one put
    /// at the end. One undoable edit, the caret where it was.
    package func rewriteConsole(_ buffer: EditorBuffer, old: [String], new: String) {
        let isActive = buffer === active
        guard !isActive || textView.isEditable else { return }
        let text = buffer.storage.string as NSString
        let selection = isActive ? textView.selectedRange() : NSRange(location: 0, length: 0)
        let kind = buffer.sqlConsole?.connection?.kind ?? .postgres
        if isActive { textView.breakUndoCoalescing() }
        guard let place = SQLConsole.place(of: old, in: text as String, statements: kind.statements(in: text as String), caret: selection.location) else {
            let end = text.length
            let lead = end == 0 ? "" : text.character(at: end - 1) == 0x0A ? "\n" : "\n\n"
            replaceText(of: buffer, with: (text as String) + lead + new + ";\n")
            if isActive { textView.setSelectedRange(selection) }
            return
        }
        let new = new.trimmingCharacters(in: .whitespacesAndNewlines)
        replaceText(of: buffer, with: text.replacingCharacters(in: place, with: new))
        guard isActive else { return }
        let length = (new as NSString).length
        let caret =
            selection.location <= place.location
            ? selection.location
            : selection.location > NSMaxRange(place) ? selection.location - place.length + length : min(selection.location, place.location + length)
        textView.setSelectedRange(NSRange(location: caret, length: 0))
        textView.breakUndoCoalescing()
    }

    /// The selection, else the statement at the caret.
    @discardableResult
    package func runConsoleStatement() -> Bool {
        guard let buffer = active, let console = buffer.sqlConsole else { return false }
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        let kind = console.connection?.kind ?? .postgres
        if selection.length > 0 {
            let picked = text.substring(with: selection)
            let ranges = kind.statements(in: picked)
            console.run(ranges.map { (picked as NSString).substring(with: $0) }, at: ranges.map { selection.location + $0.location })
        } else if let range = kind.statement(at: selection.location, in: text as String) {
            console.run([text.substring(with: range)], at: [range.location])
            // The statement run, marked a moment, as DataGrip does.
            textView.showFindIndicator(for: range)
        }
        return true
    }

    /// Format Statement (DB-N10): the selection, else the statement at the
    /// caret, laid out a clause a line — one edit, undone at once. Only
    /// whitespace moves (`SQLFormatter`); a statement it can't read is left
    /// as it is, with a beep.
    @discardableResult
    package func formatConsoleStatement() -> Bool {
        guard let buffer = active, let console = buffer.sqlConsole else { return false }
        let kind = console.connection?.kind ?? .postgres
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        guard let range = selection.length > 0 ? selection : kind.statement(at: selection.location, in: text as String) else { return false }
        let original = text.substring(with: range)
        let lead = String(original.prefix { $0.isWhitespace })
        let trail = String(original.reversed().prefix { $0.isWhitespace }.reversed())
        guard let formatted = SQLFormatter.format(original, kind: kind) else {
            NSSound.beep()
            return false
        }
        let replacement = lead + formatted + (trail.count == original.count ? "" : trail)
        guard replacement != original else { return true }
        replaceText(of: buffer, with: text.replacingCharacters(in: range, with: replacement))
        let placed = NSRange(location: range.location + (lead as NSString).length, length: (formatted as NSString).length)
        textView.setSelectedRange(selection.length > 0 ? placed : NSRange(location: placed.location, length: 0))
        textView.scrollRangeToVisible(placed)
        return true
    }

    /// The keyboard to the result's grid, its first row picked when none
    /// is (DB-U1). False when the result has no grid.
    @discardableResult
    package func focusConsoleResults() -> Bool {
        guard isViewLoaded, let consoleHost, let window = view.window, let grid = Self.grid(in: consoleHost) else { return false }
        if grid.selectedRow < 0, grid.numberOfRows > 0 { grid.selectRowIndexes([0], byExtendingSelection: false) }
        return window.makeFirstResponder(grid)
    }

    /// The first result grid inside `view`, depth first.
    package static func grid(in view: NSView) -> GridTableView? {
        if let grid = view as? GridTableView { return grid }
        for sub in view.subviews {
            if let found = grid(in: sub) { return found }
        }
        return nil
    }

    package func runConsoleAll() {
        guard let console = active?.sqlConsole else { return }
        let text = textView.string as NSString
        let ranges = (console.connection?.kind ?? .postgres).statements(in: text as String)
        console.run(ranges.map(text.substring), at: ranges.map(\.location))
    }

    // MARK: Errors at their place, and F12

    /// The places its statements failed at, drawn as any problem is.
    private func showConsoleErrors(_ buffer: EditorBuffer) {
        guard let console = buffer.sqlConsole else { return }
        buffer.consoleDiagnostics = console.places.errors.map {
            EditorDiagnostic(range: $0.range, severity: .error, message: DatabaseAgentBrief.masked($0.message), source: console.connection?.name)
        }
        guard buffer === active, isViewLoaded else { return }
        textView.diagnostics = buffer.diagnostics
        updateProblemLines()
        updateStatus()
    }

    /// The caret to where a run's statement failed — the shown result's,
    /// else the first in the text —, the keyboard in the text.
    @discardableResult
    package func goToConsoleError(of id: SQLConsole.Run.ID? = nil) -> Bool {
        guard let console = active?.sqlConsole else { return false }
        let run = id.map { id in console.runs.first { $0.id == id } } ?? console.current
        guard let range = run.flatMap(console.errorRange) ?? console.places.errors.first?.range else {
            // Why there is nowhere to go.
            tell(
                run?.error == nil ? "No statement of this console has failed at a place its server gave." : "The server didn't say where, or the statement has changed since.",
                at: textView.selectedRange().location)
            return true
        }
        recordPosition()
        reveal(NSRange(location: range.location, length: 0), flash: false)
        focus()
        showHover(at: range.location, fromKeyboard: true)
        return true
    }

    /// F12 and ⌘-click in a console with a connection: the table the name
    /// stands for, its structure shown in the Database panel. False leaves
    /// the key as it is.
    package func goToConsoleTable(_ buffer: EditorBuffer, at index: Int) -> Bool {
        guard let console = buffer.sqlConsole, let session = console.session, let dialect = SQLParameters.dialect(session.connection.kind) else { return false }
        guard session.isOpen else {
            tell("“\(session.connection.name)” isn't connected, so its tables can't be looked up.", at: index)
            return true
        }
        let text = buffer.storage.string as NSString
        guard let range = session.connection.kind.statement(at: index, in: text as String), index >= range.location, index <= NSMaxRange(range) else {
            tell("No table's name at the caret.", at: index)
            return true
        }
        let statement = text.substring(with: range)
        let version = buffer.version
        Task { [weak self, weak buffer] in
            // A schema not read yet is read once, for being asked about.
            var asked: Set<String> = []
            while true {
                let catalog = SQLCompletion.Catalog(schemas: session.schemas, defaultSchema: session.schema, tables: session.tables, columns: session.columns)
                let answer = SQLTarget.find(at: index - range.location, in: statement, dialect: dialect, catalog: catalog)
                if case .read(let schema) = answer, asked.insert(schema).inserted {
                    await session.loadSchema(schema)
                    continue
                }
                guard let self, let buffer, buffer === self.active, buffer.version == version else { return }
                switch answer {
                case .tables(let tables) where tables.count == 1: Self.onShowTable?(session.connection, tables[0])
                case .tables(let tables): self.pickTable(tables, on: session.connection)
                case .read(let schema):
                    let why = session.gaps[.tables(schema)]?.said ?? session.gaps[.columns(schema)]?.said
                    self.tell("\(schema) couldn't be read" + (why.map { ": \($0)" } ?? "."), at: index)
                case .nothing(let why): self.tell(why, at: index)
                }
                return
            }
        }
        return true
    }

    /// One name in several schemas: which.
    private func pickTable(_ tables: [CatalogTable], on connection: DatabaseConnection) {
        var shown = tables
        showPicker(
            EditorPicker(
                placeholder: "“\(tables[0].name)” is in \(tables.count) schemas", theme: theme, showsList: true,
                provider: { query in
                    shown = query.isEmpty ? tables : tables.filter { "\($0.schema).\($0.name)".localizedCaseInsensitiveContains(query) }
                    return shown.map {
                        EditorListItem(title: "\($0.schema).\($0.name)", detail: $0.isView ? "view" : "table", badge: $0.isView ? "V" : "T", badgeColor: .secondaryLabelColor, matched: [])
                    }
                },
                choose: { row, _ in
                    guard shown.indices.contains(row) else { return }
                    let table = shown[row]
                    // Once the picker has given the keyboard back.
                    DispatchQueue.main.async { MainActor.assumeIsolated { Self.onShowTable?(connection, table) } }
                }))
    }

    /// DROP, TRUNCATE, an UPDATE or DELETE with no WHERE: asked first.
    /// A statement that destroys, asked about as an agent's is (DB-U2):
    /// which connection, where it is, every character of the statement —
    /// two consoles side by side, the question says which one.
    /// A run's `:name` values (DB-G7): a field each, those given before
    /// filled in. Nil if cancelled.
    package static func askParameters(_ names: [String], remembered: [String: String], on window: NSWindow) async -> [String: String]? {
        let alert = NSAlert()
        alert.messageText = names.count == 1 ? "A value for :\(names[0])" : "Values for \(names.count) parameters"
        alert.informativeText = "Each is written in as a value: a number as it is, NULL as NULL, anything else as a string."
        alert.addButton(withTitle: "Run")
        alert.addButton(withTitle: "Cancel")
        var fields: [NSTextField] = []
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 6
        for name in names {
            let label = NSTextField(labelWithString: ":" + name)
            label.font = .monospacedSystemFont(ofSize: 11.5, weight: .medium)
            let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 300, height: 24))
            field.stringValue = remembered[name] ?? ""
            field.setAccessibilityLabel(name)
            field.translatesAutoresizingMaskIntoConstraints = false
            field.widthAnchor.constraint(equalToConstant: 300).isActive = true
            stack.addArrangedSubview(label)
            stack.addArrangedSubview(field)
            fields.append(field)
        }
        stack.frame = NSRect(origin: .zero, size: NSSize(width: 300, height: stack.fittingSize.height))
        alert.accessoryView = stack
        alert.window.initialFirstResponder = fields.first
        let response = await withCheckedContinuation { continuation in
            alert.beginSheetModal(for: window) { continuation.resume(returning: $0) }
        }
        guard response == .alertFirstButtonReturn else { return nil }
        return Dictionary(uniqueKeysWithValues: zip(names, fields.map { $0.stringValue }))
    }

    package func confirmDestructive(_ sql: String, why: String, on connection: DatabaseConnection) async -> Bool {
        guard let window = view.window else { return false }
        return await SQLConsole.destructiveQuestion(sql, why: why, on: connection).ask(on: window) != nil
    }
}

/// The console's top edge: dragged, it resizes the results.
private struct ConsoleDragEdge: View {
    let height: () -> CGFloat
    let resize: (CGFloat) -> Void
    @State private var start: CGFloat?

    var body: some View {
        Color.clear
            .frame(height: 5)
            .contentShape(Rectangle())
            .onHover { inside in if inside { NSCursor.resizeUpDown.push() } else { NSCursor.pop() } }
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .onChanged { value in
                        if start == nil { start = height() }
                        resize((start ?? 0) - value.translation.height)
                    }
                    .onEnded { _ in start = nil })
    }
}

// MARK: Completion

extension EditorViewController {
    /// Tables, columns and keywords from the console's connection, for what
    /// the caret is writing; a schema not read yet is read, and the list
    /// comes back with it. False when there is nothing to offer.
    @discardableResult
    package func updateSQLCompletion() -> Bool {
        guard let buffer = active, let console = buffer.sqlConsole, let session = console.session, session.isOpen,
            textView.selectedRanges.count == 1, textView.selectedRange().length == 0, let window = view.window
        else { return false }
        let text = textView.string as NSString
        let caret = textView.selectedRange().location
        if session.connection.kind.isRedis { return updateRedisCompletion(session: session, buffer: buffer, caret: caret, window: window) }
        // Kibana's requests aren't SQL: nothing of SQL's to offer.
        if session.connection.kind.isSearch || session.connection.kind.consoleText?.completesSQL == false { return false }
        if session.connection.kind.isMongo { return updateMongoCompletion(session: session, buffer: buffer, caret: caret, window: window) }
        if session.connection.kind.isObservability {
            return updateObservabilityCompletion(session: session, buffer: buffer, caret: caret, window: window)
        }
        let range = session.connection.kind.statement(at: caret, in: text as String) ?? NSRange(location: 0, length: text.length)
        let start = min(range.location, caret)
        let before = text.substring(with: NSRange(location: start, length: caret - start))
        let statement = text.substring(with: NSRange(location: start, length: max(NSMaxRange(range), caret) - start))
        let context = SQLText.completionContext(before: before)
        let catalog = SQLCompletion.Catalog(
            schemas: session.schemas, defaultSchema: session.schema, tables: session.tables, columns: session.columns)
        // A schema whose read failed isn't asked for at every key: its
        // Retry in the panel, or a reconnect, reads it.
        let missing = SQLCompletion.missing(context, statement: statement, catalog: catalog).filter { !session.failed($0) }
        if !missing.isEmpty {
            Task { [weak self, weak buffer] in
                for schema in missing { await session.loadSchema(schema) }
                guard missing.contains(where: session.settled), let self, let buffer, buffer === self.active, self.textView.selectedRange().location == caret else { return }
                self.updateSQLCompletion()
            }
        }
        let prefix: String
        switch context {
        case .table(_, let typed), .qualifiedColumn(_, let typed), .any(let typed): prefix = typed
        }
        let found = SQLCompletion.candidates(context, statement: statement, catalog: catalog).prefix(200)
        guard !found.isEmpty else {
            completionPopup.hide()
            completion = nil
            return missing.isEmpty ? false : true
        }
        return showConsoleCompletion(Array(found), typed: prefix, buffer: buffer, caret: caret, window: window)
    }

    /// A Redis console's: commands at a line's start, keys after them —
    /// the keys the panel's browser has scanned in the console's database.
    private func updateRedisCompletion(session: DatabaseSession, buffer: EditorBuffer, caret: Int, window: NSWindow) -> Bool {
        let text = textView.string as NSString
        let lineStart = text.lineRange(for: NSRange(location: caret, length: 0)).location
        let before = text.substring(with: NSRange(location: lineStart, length: caret - lineStart))
        let db = RedisDriver.database(session.schema ?? session.connection.database)
        let browser = session.browser(db)
        if !browser.scanned { Task { await browser.scan() } }
        guard let answer = RedisCompletion.complete(before, keys: browser.keys.map(\.name)) else {
            completionPopup.hide()
            completion = nil
            return false
        }
        return showConsoleCompletion(answer.candidates, typed: answer.typed, buffer: buffer, caret: caret, window: window)
    }

    /// A MongoDB console's: the console database's collections after `db.`,
    /// a collection's methods after `db.<collection>.`.
    private func updateMongoCompletion(session: DatabaseSession, buffer: EditorBuffer, caret: Int, window: NSWindow) -> Bool {
        let text = textView.string as NSString
        let lineStart = text.lineRange(for: NSRange(location: caret, length: 0)).location
        let before = text.substring(with: NSRange(location: lineStart, length: caret - lineStart))
        let schema = session.schema ?? session.connection.database
        if session.tables[schema] == nil, !session.failed(schema) {
            // The collections not read yet: read them, then offer again.
            Task { [weak self, weak buffer] in
                await session.loadTables(schema)
                guard let self, let buffer, buffer === self.active, self.textView.selectedRange().location == caret,
                    session.tables[schema] != nil
                else { return }
                self.updateSQLCompletion()
            }
        }
        guard let answer = MongoCompletion.complete(before, collections: (session.tables[schema] ?? []).map(\.name)) else {
            completionPopup.hide()
            completion = nil
            return false
        }
        return showConsoleCompletion(answer.candidates, typed: answer.typed, buffer: buffer, caret: caret, window: window)
    }

    /// PromQL's functions and the metrics, LogQL's words and the labels,
    /// TraceQL's and the tags — the names as the panel's catalog read them.
    private func updateObservabilityCompletion(session: DatabaseSession, buffer: EditorBuffer, caret: Int, window: NSWindow) -> Bool {
        let text = textView.string as NSString
        let lineStart = text.lineRange(for: NSRange(location: caret, length: 0)).location
        let before = text.substring(with: NSRange(location: lineStart, length: caret - lineStart))
        let catalog = session.observabilityCatalog()
        if !catalog.loaded { Task { await catalog.load() } }
        guard let answer = ObservabilityText.complete(before, kind: session.connection.kind, names: catalog.names) else {
            completionPopup.hide()
            completion = nil
            return false
        }
        return showConsoleCompletion(answer.candidates, typed: answer.typed, buffer: buffer, caret: caret, window: window)
    }

    private func showConsoleCompletion(
        _ found: [SQLCompletion.Candidate], typed prefix: String, buffer: EditorBuffer, caret: Int, window: NSWindow
    ) -> Bool {
        let candidates = found.map { candidate in
            let (badge, color): (String, NSColor) =
                switch candidate.kind {
                case .table: ("T", theme.style(for: "type")?.color ?? theme.info)
                case .view: ("V", theme.style(for: "type")?.color ?? theme.info)
                case .column: ("col", theme.style(for: "property")?.color ?? theme.info)
                case .schema: ("S", theme.style(for: "namespace")?.color ?? theme.hint)
                case .keyword: ("kw", theme.style(for: "keyword")?.color ?? theme.hint)
                }
            return CompletionState.Candidate(
                label: candidate.label, filterText: candidate.label, insertText: candidate.insert, isSnippet: false, badge: badge,
                badgeColor: color, detail: candidate.detail, edit: nil, additionalEdits: [], sortText: candidate.label, fromServer: false)
        }
        completionRequests += 1
        let anchor = caret - (prefix as NSString).length
        var state = CompletionState(anchor: anchor, requestedAt: caret, buffer: buffer, candidates: candidates, generation: completionRequests)
        state.isSQL = true
        state.shown = Array(candidates.indices)
        completion = state
        let items = candidates.map { EditorListItem(title: $0.label, detail: $0.detail, badge: $0.badge, badgeColor: $0.badgeColor, matched: []) }
        completionPopup.show(items, details: candidates.map(\.detail), at: textView.screenRect(forCharacterAt: anchor), in: window)
        return true
    }
}

extension EditorViewController {
    /// Rows edited in a result and not saved: Cancel, or Discard. They are
    /// never on disk — the database has the rows as they were.
    package static func askDiscardRowEdits(_ edits: Int, on window: NSWindow) async -> Bool {
        let alert = NSAlert()
        alert.messageText = edits == 1 ? "Discard 1 row edit not saved?" : "Discard \(edits) row edits not saved?"
        alert.informativeText = "Edited rows are held here until you Save them; the database still has them as they were."
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Discard Edits").hasDestructiveAction = true
        return await alert.beginSheetModal(for: window) == .alertSecondButtonReturn
    }
}
