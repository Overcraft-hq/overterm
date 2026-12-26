import AppKit
import Combine
import Foundation

/// A `.sql` file in the editor, as a console: the connection it runs on, and
/// what its statements gave back — one tab a statement, as DataGrip shows.
/// The text stays the file's; this is what sits under it.
@MainActor
package final class SQLConsole: ObservableObject {
    package struct Run: Identifiable {
        package let id = UUID()
        package var sql: String
        package var result: QueryResult?
        package var error: String?
        package var running = false
        /// A Kafka TAIL's live tab: its records followed while it shows.
        package var tail: KafkaTopicTail?
        /// Explain's tab: the plan as a tree (DB-G5).
        package var plan: QueryPlan?
        /// The rows it was run for; nil, Settings' row limit (DB-G6).
        package var limit: Int?
        /// The statement as the console has it, its `:name`s not filled in;
        /// nil when it ran as written.
        package var written: String?
        /// The connection it ran on: another picked since, it isn't run again there.
        var connection: UUID?
        /// Where its statement is in the text (`ConsolePlaces`); nil when it wasn't run from there.
        var place: UUID?
    }

    package private(set) var file: URL
    let model: DatabaseModel
    @Published package private(set) var connection: DatabaseConnection?
    @Published package internal(set) var runs: [Run] = []
    @Published package var selected: UUID?
    @Published package private(set) var isRunning = false
    var task: Task<Void, Never>?
    private var sessionChanges: AnyCancellable?
    private var browseChanges: AnyCancellable?
    /// Asked before a statement that destroys: true to send it.
    package var confirm: (_ sql: String, _ why: String) async -> Bool = { _, _ in true }
    /// Asked with a name to type (a Kafka topic's delete): what was typed, nil if cancelled.
    package var confirmNamed: (WriteConfirmation) async -> String? = { _ in nil }
    /// Asked before a Save of edited rows, its statements shown: true to run
    /// them — on production only with the connection's name typed.
    package var confirmWrite: (WriteConfirmation) async -> Bool = { _ in false }
    /// Asked for the values of a run's `:name` placeholders, with those
    /// given before (DB-G7): the values, nil if cancelled.
    package var askParameters: (_ names: [String], _ remembered: [String: String]) async -> [String: String]? = { _, _ in nil }
    /// The values given for placeholders, kept while the console is open —
    /// never on disk.
    package internal(set) var parameterValues: [String: String] = [:]
    /// Asked before rows edited and not saved are lost (a result's tab or
    /// the console closed): true to discard them.
    package var confirmDiscard: (_ edits: Int) async -> Bool = { _ in true }
    /// The bars, the header sorts and the columns' layouts of its results
    /// (docs/architecture.md, Database: Browsing a table).
    package let browse = ResultBrowse()
    /// The console's text rewritten: the statement as it was last written
    /// (and before that, newest first), and as it is now.
    package var rewrite: ((_ old: [String], _ new: String) -> Void)?
    /// The statements run from the text, where they are in it now and where
    /// they failed. Its errors came, moved or went: `placesChanged`.
    package private(set) var places = ConsolePlaces()
    package var placesChanged: (() -> Void)?
    /// The result run again in place, its rows still showing (`browse(_:…)`).
    var browsingRun: UUID?
    /// Each run's rows as edited (`ResultEditor`), made when its grid first shows.
    var editors: [UUID: ResultEditor] = [:]

    /// Row edits not saved, in a run or in all of them — never kept on
    /// disk, so closing loses them (CLAUDE.md: closing always asks).
    package func unsavedEdits(in run: Run? = nil) -> Int {
        editors.filter { id, editor in (run == nil || id == run?.id) && !editor.saving }.values.reduce(0) { $0 + $1.edits.count }
    }

    package init(file: URL, model: DatabaseModel) {
        self.file = file
        self.model = model
        connection = model.connection(for: file)
        observeSession()
        browseChanges = browse.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
    }

    package var session: DatabaseSession? { connection.map(model.session) }

    /// Its file went elsewhere: an unsaved connection's console, once saved.
    package func moved(from old: URL, to new: URL) {
        if file.standardizedFileURL == old.standardizedFileURL { file = new }
    }

    package func use(_ connection: DatabaseConnection?) {
        for run in runs { run.tail?.stop() }
        // Another server says nothing of these.
        if connection?.id != self.connection?.id { change { $0.removeAll() } }
        self.connection = connection
        model.attach(file, to: connection?.id)
        observeSession()
        if let session { Task { await session.open(byPerson: true) } }
    }

    /// The session's catalog and state redraw the toolbar.
    private func observeSession() {
        sessionChanges = session?.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
    }

    /// The question a statement that destroys is asked with: the
    /// connection by name and where it is, the whole statement with every
    /// character visible, then why it destroys — what an agent's write is
    /// shown with (`DatabaseMCP.allow`). Pure.
    package static func destructiveQuestion(_ sql: String, why: String, on connection: DatabaseConnection) -> WriteConfirmation {
        WriteConfirmation(
            title: "Run this on “\(connection.name)”?", scope: "\(connection.kind.title) · \(connection.summary)",
            detail: VisibleText.displayed(sql) + "\n\n" + why, button: "Run", cancel: "Don't Run", destroys: true)
    }

    /// The question a statement confirmed by its name typed is asked with:
    /// the statement, why it destroys, the name as the field's placeholder. Pure.
    package static func namedQuestion(_ sql: String, name: String, why: String?, on connection: DatabaseConnection) -> WriteConfirmation {
        WriteConfirmation(
            title: "Run this on “\(connection.name)”?", scope: "\(connection.kind.title) · \(connection.summary)",
            detail: VisibleText.displayed(sql) + (why.map { "\n\n\($0)" } ?? "") + "\n\nType “\(name)” to run it.", button: "Run",
            cancel: "Don't Run", typedName: name, critical: true, destroys: true)
    }

    /// The question a statement with a preview is asked with (a Kafka
    /// offset reset, a Connect config's UPDATE or REPLACE): the statement,
    /// then what its preview read — each partition's or key's old → new. Pure.
    package static func previewQuestion(_ sql: String, preview: QueryResult, on connection: DatabaseConnection) -> WriteConfirmation {
        WriteConfirmation(
            title: "Run this on “\(connection.name)”?", scope: "\(connection.kind.title) · \(connection.summary)",
            detail: VisibleText.displayed(sql) + "\n\n" + connection.kind.previewText(preview)
                + (connection.kind.previewNote(of: sql).map { "\n\n" + $0 } ?? ""),
            button: "Run", cancel: "Don't Run", destroys: true)
    }

    /// The statements in order, each a tab. One with a preview is asked
    /// with what the preview read (its failure shown, nothing run); one confirmed by a name typed
    /// is asked so always; another destroying one first when Settings ▸
    /// Database says; a read-only connection refuses a write.
    /// `:name` placeholders are asked for first (DB-G7), their values
    /// written in as the connection's SQL writes values.
    /// `starts`: where each is in the console's text, for an error to be marked at.
    package func run(_ statements: [String], at starts: [Int]? = nil) {
        guard let session, !statements.isEmpty, !isRunning else { return }
        let placed = starts.map { place(statements, at: $0) }
        let names = SQLParameters.names(in: statements, kind: session.connection.kind)
        guard names.isEmpty else {
            Task { @MainActor in
                guard let values = await askParameters(names, parameterValues) else { return forget(placed) }
                parameterValues.merge(values) { $1 }
                guard !isRunning, let filled = SQLParameters.filled(statements, values: parameterValues, kind: session.connection.kind) else { return forget(placed) }
                send(filled, written: statements, placed: placed)
            }
            return
        }
        send(statements, placed: placed)
    }

    // MARK: An error at its place

    private func change(_ edit: (inout ConsolePlaces) -> Void) {
        let before = places.errors
        edit(&places)
        let after = places.errors
        guard before.map(\.id) != after.map(\.id) || before.map(\.range) != after.map(\.range) else { return }
        // Its button comes and goes; a move alone draws nothing here.
        if before.map(\.id) != after.map(\.id) { objectWillChange.send() }
        placesChanged?()
    }

    private func place(_ statements: [String], at starts: [Int]) -> [UUID] {
        let ids = statements.map { _ in UUID() }
        change { places in for (index, id) in ids.enumerated() where starts.indices.contains(index) { places.add(id, at: starts[index], text: statements[index]) } }
        return ids
    }

    private func forget(_ placed: [UUID]?) {
        guard let placed else { return }
        change { places in placed.forEach { places.remove($0) } }
    }

    /// The text changed: said by its buffer while it processes the edit.
    package func textEdited(at location: Int, oldLength: Int, newLength: Int) {
        guard !places.places.isEmpty else { return }
        let before = places
        places.edited(at: location, oldLength: oldLength, newLength: newLength)
        guard before != places else { return }
        // Once the edit is over: what draws the marks reads the text.
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                if before.errors.count != self.places.errors.count { self.objectWillChange.send() }
                self.placesChanged?()
            }
        }
    }

    /// Where the run's statement failed, in the text as it is now.
    package func errorRange(of run: Run) -> NSRange? { run.place.flatMap { places.places[$0]?.error } }

    /// What a server said of the place, mapped into the statement as written.
    private func mark(_ run: Run, _ error: Error) {
        guard let id = run.place else { return }
        var place: NSRange?
        if case .failed(_, let at?)? = error as? DatabaseError {
            if let written = run.written {
                place = dialect.flatMap { SQLErrorPlace.written(at, statement: written, values: parameterValues, dialect: $0, sent: run.sql) }
            } else {
                place = at
            }
        }
        change { $0.fail(id, at: place, message: error.localizedDescription) }
    }

    /// `written`: the statements as the console has them, when `:name`s were filled in.
    private func send(_ statements: [String], written: [String]? = nil, placed: [UUID]? = nil) {
        guard let session, !statements.isEmpty, !isRunning else { return }
        // Running from the first question on — a count, a preview, what is
        // asked —: Stop shows, and Run, Commit and Roll Back wait, so two
        // never go at once.
        let mine = beginRun()
        task = Task { @MainActor in
            defer {
                endRun(mine)
                // Not followed any more but where it failed.
                forget(placed?.filter { places.places[$0]?.error == nil })
            }
            // A stopped count's ROLLBACK goes first.
            _ = await countTask?.value
            for (index, sql) in statements.enumerated() {
                guard !Task.isCancelled else { return }
                // A write the connection refuses anyway isn't asked about.
                if let preview = session.connection.kind.preview(of: sql), !session.connection.readOnly {
                    var answer: Result<QueryResult, Error>?
                    await session.run([preview], limit: Settings.shared.databaseRowLimit, byPerson: true) { _, outcome in answer = outcome }
                    switch answer {
                    case .success(let result)?:
                        guard await confirmWrite(DatabaseProduction.guarded(Self.previewQuestion(sql, preview: result, on: session.connection), on: session.connection))
                        else { return }
                    case .failure(let error)?:
                        runs.append(Run(sql: sql, error: error.localizedDescription))
                        selected = runs.last?.id
                        return
                    case nil:
                        return
                    }
                    continue
                }
                if let name = session.connection.kind.typedName(of: sql), !session.connection.readOnly {
                    let question = DatabaseProduction.guarded(
                        Self.namedQuestion(sql, name: name, why: session.connection.kind.danger(of: sql), on: session.connection), on: session.connection)
                    guard DatabaseProduction.accepts(await confirmNamed(question), for: question) else { return }
                    continue
                }
                // Its rows counted first and said (DB-N8) — one question, the danger's words in it too.
                if Settings.shared.databaseCountBeforeWrite, !session.connection.readOnly, SQLRowCount.applies(to: sql, kind: session.connection.kind) {
                    // Only before the run's first change: the later ones'
                    // counts would read rows the earlier ones haven't changed yet.
                    let outcome: SQLRowCount.Outcome
                    if SQLRowCount.changedEarlier(in: statements, before: index, kind: session.connection.kind) {
                        outcome = .notCounted(SQLRowCount.earlierChange)
                    } else {
                        outcome = await countRows(sql, session: session, run: mine)
                    }
                    // Stopped while counting: nothing more is asked.
                    guard !Task.isCancelled else { return }
                    let question = DatabaseProduction.guarded(
                        SQLRowCount.question(sql, outcome: outcome, why: session.connection.kind.danger(of: sql), on: session.connection), on: session.connection)
                    guard await confirmWrite(question), !Task.isCancelled else { return }
                    continue
                }
                if let why = session.connection.kind.danger(of: sql) {
                    if session.connection.isProduction {
                        // Production: always asked, whatever Settings ▸
                        // Database says, and only with its name typed.
                        let question = DatabaseProduction.guarded(Self.destructiveQuestion(sql, why: why, on: session.connection), on: session.connection)
                        guard DatabaseProduction.accepts(await confirmNamed(question), for: question) else { return }
                    } else if Settings.shared.databaseConfirmDestructive, !(await confirm(sql, why)) {
                        return
                    }
                }
            }
            guard !Task.isCancelled else { return }
            let first = runs.count
            runs += statements.enumerated().map { Run(sql: $1, running: true, written: written?[safe: $0], connection: session.connection.id, place: placed?[safe: $0]) }
            selected = runs[first].id
            // What ran, for the transaction's state: those that answered,
            // and the one that failed — whatever came after never ran.
            var answered = 0
            var failed: Int?
            // Old tabs go: the last ten runs are kept.
            await session.run(statements, limit: Settings.shared.databaseRowLimit, byPerson: true) { [weak self] index, outcome in
                if case .success = outcome { answered = max(answered, index + 1) } else { failed = index }
                guard let self else { return }
                let at = first + index
                guard self.runs.indices.contains(at) else { return }
                // Stopped: the tab says what Stop did, not what came after.
                guard !self.stopped.contains(self.runs[at].id) else { return }
                self.runs[at].running = false
                switch outcome {
                case .success(let result):
                    self.runs[at].result = result
                    // TAIL checked by the driver: its tab follows the topic.
                    if case .tail(let topic, let partition, let from)? = try? KafkaText.parse(statements[index]), let kafka = session.kafka {
                        self.runs[at].tail = KafkaTopicTail(driver: kafka, topic: topic, partition: partition, start: from)
                        self.selected = self.runs[at].id
                    }
                    self.model.record(statements[index], on: session.connection.id, rows: result.hasRows ? result.rows.count : result.affected, error: nil)
                    if result.hasRows { self.selected = self.runs[at].id }
                case .failure(let error):
                    self.runs[at].error = error.localizedDescription
                    self.mark(self.runs[at], error)
                    self.selected = self.runs[at].id
                    self.model.record(statements[index], on: session.connection.id, rows: nil, error: error.localizedDescription)
                }
            }
            // Statements not reached (one before failed): their tabs go.
            runs.removeAll { $0.running }
            // Whether they left a transaction open (DB-G8).
            await session.noteTransaction(after: Array(statements.prefix(answered)), uncertain: failed.map { statements[$0] })
            // The oldest go past ten — never one with row edits not saved.
            while runs.count > 10, let old = runs.firstIndex(where: { unsavedEdits(in: $0) == 0 }) {
                runs[old].tail?.stop()
                editors[runs[old].id] = nil
                browse.forget(runs[old].id)
                forget(runs[old].place.map { [$0] })
                runs.remove(at: old)
            }
            if !runs.contains(where: { $0.id == selected }) { selected = runs.last?.id }
        }
    }

    /// An UPDATE's or a DELETE's rows, counted on its connection (DB-N8):
    /// a plain read, kept out of the history.
    private func countRows(_ sql: String, session: DatabaseSession, run number: Int) async -> SQLRowCount.Outcome {
        switch SQLRowCount.count(for: sql, kind: session.connection.kind) {
        case .failure(let refusal):
            return .notCounted(refusal.words)
        case .success(let count):
            // Inside the console's transaction its own BEGIN and ROLLBACK
            // would end it: not counted, said.
            if session.transactionOpen { return .notCounted("a transaction is open in the console, and counting inside it could end it") }
            // MySQL's START TRANSACTION commits whatever is open first:
            // autocommit changed in this session, one may be, so none is started.
            if [.mysql, .mariadb].contains(session.connection.kind), session.autocommitTouched {
                return .notCounted("autocommit was changed in this session, so a transaction may be open, and counting would commit it")
            }
            // Read only, under a time limit, where the engine has them;
            // the transaction ended whatever the count did.
            let sending = SQLRowCount.sending(count, kind: session.connection.kind)
            guard !Task.isCancelled else { return .notCounted("the run was stopped") }
            countingRun = number
            // Its transaction from start to ROLLBACK, one task of its own,
            // kept before anything is sent: every run after — Run, Commit,
            // Roll Back, Explain, More — waits for it, so none sends a
            // statement inside the count's transaction. Stop cancels it (a
            // DuckDB count is interrupted so; the others are also asked on
            // the server, under their time limit), and its ROLLBACK is sent
            // all the same, from a task the cancellation doesn't reach.
            let work = Task { @MainActor () -> Result<QueryResult, Error>? in
                var answer: Result<QueryResult, Error>?
                if !sending.before.isEmpty {
                    await session.run(sending.before, limit: 1, byPerson: true) { _, outcome in if case .failure = outcome { answer = outcome } }
                }
                if answer == nil { await session.run([sending.count], limit: 1, byPerson: true) { _, outcome in answer = outcome } }
                if !sending.after.isEmpty {
                    let cleanup = Task { @MainActor in await session.run(sending.after, limit: 1, byPerson: true) { _, _ in } }
                    await cleanup.value
                }
                return answer
            }
            countTask = work
            let answer = await work.value
            if countingRun == number { countingRun = nil }
            switch answer {
            case .success(let result)?:
                guard let rows = SQLRowCount.rows(in: result) else { return .notCounted("the count gave no number") }
                // A DELETE's rows may take others with them (ON DELETE CASCADE): said, from the catalog.
                var cascades: [String] = []
                if count.deletes, rows > 0, let query = SQLRowCount.cascadeQuery(kind: session.connection.kind, schema: count.schema ?? session.schema, table: count.name) {
                    var found: Result<QueryResult, Error>?
                    await session.run([query], limit: 50, byPerson: true) { _, outcome in found = outcome }
                    if case .success(let tables)? = found { cascades = SQLRowCount.cascades(in: tables) }
                }
                return .counted(rows, table: count.table, deletes: count.deletes, cascades: cascades)
            case .failure(let error)?:
                return .notCounted("the count failed — \(error.localizedDescription)")
            case nil:
                return .notCounted("the count didn't run")
            }
        }
    }

    // MARK: A transaction open (DB-G8)

    /// Why a row save waits while the console's transaction is open.
    package nonisolated static let transactionRefusal =
        "A transaction is open in the console: Commit or Roll Back it first — a save's own transaction would end it."

    /// What closing the console says while its connection holds a
    /// transaction it opened; nil when none is open.
    package func openTransactionNote() -> String? {
        guard let session, session.transactionOpen else { return nil }
        return
            "A transaction is open on “\(session.connection.name)”: closing the console leaves it open on the connection, holding its locks, until it is committed, rolled back or the connection closes."
    }

    // MARK: Explain

    /// The statement's plan in a tab of its own (DB-G5). Analyze runs the
    /// statement, so it is always asked first — a write refused on a
    /// read-only connection, its question destructive elsewhere, the name
    /// typed on production.
    package func explain(_ sql: String, analyze: Bool) {
        guard let session, !isRunning else { return }
        let connection = session.connection
        let statement: String
        do {
            statement = try QueryPlan.statement(for: sql, kind: connection.kind, analyze: analyze)
        } catch {
            runs.append(Run(sql: sql, error: error.localizedDescription))
            selected = runs.last?.id
            return
        }
        task = Task { @MainActor in
            if analyze {
                let writes = !connection.kind.agentReads(QueryPlan.trimmed(sql))
                if writes, connection.readOnly {
                    runs.append(Run(sql: statement, error: "“\(connection.name)” is read-only: Explain Analyze runs the statement, and it writes."))
                    selected = runs.last?.id
                    return
                }
                guard await confirmWrite(QueryPlan.analyzeQuestion(sql, writes: writes, on: connection)) else { return }
            }
            let mine = beginRun()
            defer { endRun(mine) }
            // A stopped count's ROLLBACK goes first.
            _ = await countTask?.value
            guard !Task.isCancelled else { return }
            runs.append(Run(sql: statement, running: true))
            let id = runs[runs.count - 1].id
            selected = id
            await session.run([statement], limit: 10_000, byPerson: true) { [weak self] _, outcome in
                guard let self, let at = self.runs.firstIndex(where: { $0.id == id }), !self.stopped.contains(id) else { return }
                self.runs[at].running = false
                switch outcome {
                case .success(let result):
                    self.runs[at].result = result
                    self.runs[at].plan = QueryPlan.parse(result, analyzed: analyze)
                    self.model.record(statement, on: connection.id, rows: result.rows.count, error: nil)
                case .failure(let error):
                    self.runs[at].error = error.localizedDescription
                    self.model.record(statement, on: connection.id, rows: nil, error: error.localizedDescription)
                }
            }
            runs.removeAll { $0.running }
        }
    }

    /// Stops waiting for the statement, and asks the server to stop it
    /// where its kind can (DB-U3); the tab says which it was — stopped on
    /// the server, or maybe still running there.
    package func stop() {
        task?.cancel()
        task = nil
        isRunning = false
        stopBrowsing()
        // A count going on: its task cancelled — DuckDB's interrupted so,
        // its ROLLBACK still sent — and asked to stop on the server too.
        countTask?.cancel()
        if countingRun != nil, let session {
            stopping = Task { @MainActor in _ = await session.cancelOnServer() }
        }
        var stoppedNow: [UUID] = []
        for index in runs.indices where runs[index].running {
            runs[index].running = false
            runs[index].error = "Stopping…"
            stoppedNow.append(runs[index].id)
        }
        stopped.formUnion(stoppedNow)
        guard !stoppedNow.isEmpty else { return }
        guard let session else {
            say(DatabaseSession.stopped(.unsupported), in: stoppedNow)
            return
        }
        stopping = Task { @MainActor [weak self] in
            let outcome = await session.cancelOnServer()
            self?.say(DatabaseSession.stopped(outcome), in: stoppedNow)
        }
    }

    /// The run whose row count (DB-N8) is on its way to the server: only
    /// that run clears it.
    private var countingRun: Int?
    /// A count's whole transaction, from its start to its ROLLBACK — sent
    /// even when Stop cancels it: Run, Commit, Roll Back, Explain and More
    /// wait for it, so their statements never go inside it.
    var countTask: Task<Result<QueryResult, Error>?, Never>?

    /// The run going now, by number: Stop clears `isRunning` at once, and
    /// a stopped run's end clears it again only while no newer run began.
    private var runNumber = 0

    func beginRun() -> Int {
        runNumber += 1
        isRunning = true
        return runNumber
    }

    func endRun(_ number: Int) {
        if runNumber == number { isRunning = false }
    }

    /// Runs stopped by Stop: what their statements answer later is not shown.
    private var stopped: Set<UUID> = []
    /// Stop's question to the server, while it is asked.
    package internal(set) var stopping: Task<Void, Never>?

    private func say(_ words: String, in ids: [UUID]) {
        for id in ids {
            guard let at = runs.firstIndex(where: { $0.id == id }) else { continue }
            runs[at].error = words
        }
    }

    /// Every run's row edits dropped (its file closing, asked first).
    package func discardAllEdits() {
        for editor in editors.values { editor.discard() }
    }

    /// A result's tab closed — asked first when its rows have edits not saved.
    package func requestClose(_ run: Run) {
        let edits = unsavedEdits(in: run)
        guard edits > 0 else { return close(run) }
        Task { @MainActor in
            if await confirmDiscard(edits) { close(run) }
        }
    }

    package func close(_ run: Run) {
        if live == run.id { stopFollowing() }
        run.tail?.stop()
        editors[run.id] = nil
        if browsingRun == run.id { stop() }
        browse.forget(run.id)
        forget(run.place.map { [$0] })
        runs.removeAll { $0.id == run.id }
        if selected == run.id { selected = runs.last?.id }
    }

    package var current: Run? { runs.first { $0.id == selected } ?? runs.last }

    /// The most rows Save All Rows reads.
    package static let allRowsCap = 1_000_000

    /// The rows a cut read is run again for (DB-G6): another row limit's
    /// worth, up to `allRowsCap`. Pure.
    package static func nextLimit(after limit: Int?, step: Int) -> Int {
        min((limit ?? step) + step, allRowsCap)
    }

    /// A cut read run again for more rows (DB-G6) — a read only: a write is
    /// never run twice; and never over rows edited and not saved.
    package func loadMore(_ id: UUID) {
        guard let session, !isRunning, let at = runs.firstIndex(where: { $0.id == id }), runs[at].result?.truncated == true,
            session.connection.kind.onlyReads(runs[at].sql), unsavedEdits(in: runs[at]) == 0
        else { return }
        let sql = runs[at].sql
        let limit = Self.nextLimit(after: runs[at].limit, step: Settings.shared.databaseRowLimit)
        let mine = beginRun()
        runs[at].running = true
        editors[id] = nil
        task = Task { @MainActor in
            defer { endRun(mine) }
            // A stopped count's ROLLBACK goes first.
            _ = await countTask?.value
            await session.run([sql], limit: limit, byPerson: true) { [weak self] _, outcome in
                guard let self, let at = self.runs.firstIndex(where: { $0.id == id }) else { return }
                self.runs[at].running = false
                self.runs[at].limit = limit
                switch outcome {
                case .success(let result): self.runs[at].result = result
                case .failure(let error): self.runs[at].error = error.localizedDescription
                }
            }
            if let at = runs.firstIndex(where: { $0.id == id }) { runs[at].running = false }
        }
    }

    /// A read's rows past the grid's limit, run again for a file (DB-U8):
    /// up to `allRowsCap`, a read only — a write is never run twice.
    package func allRows(of sql: String) async throws -> QueryResult {
        guard let session else { throw DatabaseError.notConnected }
        guard session.connection.kind.onlyReads(sql) else { throw DatabaseError.failed("Only a read is run again for all its rows.") }
        var answer: Result<QueryResult, Error>?
        await session.run([sql], limit: Self.allRowsCap, byPerson: true) { _, outcome in answer = outcome }
        guard let answer else { throw DatabaseError.failed("The statement didn't run.") }
        return try answer.get()
    }

    /// The next (or previous) result's tab, wrapping. False with none.
    @discardableResult
    package func selectResult(by step: Int) -> Bool {
        guard !runs.isEmpty else { return false }
        let at = runs.firstIndex { $0.id == current?.id } ?? runs.count - 1
        selected = runs[((at + step) % runs.count + runs.count) % runs.count].id
        return true
    }

    // MARK: Editing rows

    /// A run's editor — when its connection edits rows and the run has rows;
    /// whether these rows can be is its own to say (`ResultEditor.state`).
    package func editor(for run: Run) -> ResultEditor? {
        guard let session, session.editing != nil, let result = run.result, result.hasRows, result.payload == nil, !run.running else { return nil }
        if let editor = editors[run.id] { return editor }
        let editor = ResultEditor(runID: run.id, sql: run.sql, console: self, session: session)
        editors[run.id] = editor
        // Runs gone take their editors with them.
        editors = editors.filter { id, _ in runs.contains { $0.id == id } }
        Task { await editor.resolve() }
        return editor
    }

    /// A run's statement again, its rows replacing the old ones — after a
    /// Save. Not recorded in the history: the statement was, when first run.
    package func reread(_ id: UUID) async {
        guard let session, let at = runs.firstIndex(where: { $0.id == id }) else { return }
        let sql = runs[at].sql
        await session.run([sql], limit: runs[at].limit ?? Settings.shared.databaseRowLimit, byPerson: true) { [weak self] _, outcome in
            guard let self, let at = self.runs.firstIndex(where: { $0.id == id }) else { return }
            switch outcome {
            case .success(let result): self.runs[at].result = result
            case .failure(let error): self.runs[at].error = error.localizedDescription
            }
        }
    }

    // MARK: Refresh (Prometheus, DB-G12)

    /// A PromQL graph asked again this often — only while the console shows
    /// and its window runs up to now: a Custom one doesn't move.
    @Published package var refreshEvery = ObservabilityRefresh.off {
        didSet { restartRefresh() }
    }
    /// Whether the console is on screen: the view says so.
    package var visible = false {
        didSet { if visible != oldValue { restartRefresh() } }
    }
    private var refresher: Task<Void, Never>?

    /// Whether the shown run is refreshed now. Pure over the console's state.
    package var refreshes: Bool {
        visible && refreshEvery.seconds != nil && connection?.kind == .prometheus && session?.range.isCustom == false
    }

    private func restartRefresh() {
        refresher?.cancel()
        refresher = nil
        guard refreshes, let seconds = refreshEvery.seconds else { return }
        refresher = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(seconds))
                guard !Task.isCancelled, let self, self.refreshes else { return }
                guard !self.isRunning, let run = self.current, case .series? = run.result?.payload else { continue }
                await self.reread(run.id)
            }
        }
    }

    /// A graph's dragged span as the window (DB-G12): the session's range
    /// Custom, the run asked again over it.
    package func zoom(_ run: Run, from start: Date, to end: Date) {
        guard let session, !isRunning else { return }
        session.range = .between(start, end)
        restartRefresh()
        Task { await reread(run.id) }
    }

    // MARK: Live (Loki)

    /// The run whose lines are followed: new ones polled every two seconds
    /// and put on top, as `logcli --tail` shows them.
    @Published package private(set) var live: UUID?
    private var liveTask: Task<Void, Never>?
    /// Lines a live run keeps; the oldest go.
    package static let liveKeep = 5000

    package func follow(_ run: Run) {
        stopFollowing()
        guard let driver = session?.observability, case .logs(let lines)? = run.result?.payload else { return }
        live = run.id
        let id = run.id
        let query = run.sql
        var after = lines.map(\.nanos).max() ?? Int64(Date().timeIntervalSince1970 * 1e9)
        liveTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                guard !Task.isCancelled else { return }
                do {
                    let new = try await driver.tail(query, after: after, limit: 1000)
                    guard let self, self.live == id, let at = self.runs.firstIndex(where: { $0.id == id }) else { return }
                    guard !new.isEmpty else { continue }
                    after = new.map(\.nanos).max() ?? after
                    var all = ObservabilityParse.ordered(new)
                    if case .logs(let old)? = self.runs[at].result?.payload { all += old }
                    if all.count > Self.liveKeep { all.removeLast(all.count - Self.liveKeep) }
                    var result = ObservabilityRows.result(.logs(all), limit: Self.liveKeep)
                    result.duration = self.runs[at].result?.duration ?? 0
                    self.runs[at].result = result
                } catch {
                    guard let self, let at = self.runs.firstIndex(where: { $0.id == id }) else { return }
                    self.runs[at].error = error.localizedDescription
                    self.stopFollowing()
                    return
                }
            }
        }
    }

    package func stopFollowing() {
        liveTask?.cancel()
        liveTask = nil
        live = nil
    }
}
