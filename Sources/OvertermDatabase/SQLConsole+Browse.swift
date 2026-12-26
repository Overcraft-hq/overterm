import Foundation

/// A result that is one table's, filtered and sorted on the server: its
/// statement written again (`TableBrowse`), run in the same tab, and — only
/// once the server answered — put into the console's text, where Undo gives
/// the old one back. Refused or failed, the rows before stay.
extension SQLConsole {
    /// How the connection writes SQL, where its rows can be browsed.
    package var dialect: SQLDialect? { (session?.connection.kind).flatMap(SQLParameters.dialect) }

    /// The run's statement, when its WHERE and ORDER BY can be written again.
    package func browsed(_ run: Run) -> TableBrowse? {
        guard let dialect, run.connection == nil || run.connection == connection?.id, run.plan == nil, run.tail == nil, let result = run.result, result.hasRows, result.payload == nil else {
            return nil
        }
        return browse.read(run, dialect: dialect)
    }

    /// Whose layout a result's columns keep: the table's, else the result's own.
    package func layoutKey(_ run: Run) -> String {
        guard let table = browsed(run)?.table, let connection else { return run.id.uuidString }
        return [connection.id.uuidString, table.schema ?? session?.schema ?? "", table.name].joined(separator: "/")
    }

    /// The run's rows as shown: its columns that aren't hidden, in their order on screen.
    package func shown(_ run: Run) -> [Int] {
        guard let columns = run.result?.columns else { return [] }
        return browse.shown(columns, key: layoutKey(run))
    }

    package func isBrowsing(_ run: Run) -> Bool { browsingRun == run.id }

    /// The bar shows when asked for, or when there is something to say in it.
    package func showsBar(_ run: Run) -> Bool {
        guard let read = browsed(run) else { return false }
        let bar = browse.bars[run.id]
        return bar?.open == true || !read.filter.isEmpty || bar?.error != nil
    }

    // MARK: Asked for

    /// The bar opened with the keyboard in it; a result it can't filter says why.
    package func openFilter() {
        guard let run = current else { return }
        guard browsed(run) != nil else {
            browse.said = ResultGrid.Coordinator.notOneTable
            return browse.ask(.search)
        }
        browse.bars[run.id, default: .init()].open = true
        browse.ask(.filter)
    }

    /// Esc in the bar: what was typed and not run goes; with no filter in the statement, the bar does too.
    package func closeFilter(_ id: UUID) {
        browse.bars[id]?.open = false
        browse.bars[id]?.draft = nil
        browse.bars[id]?.error = nil
        browse.ask(.grid)
    }

    /// The row as a record, the keyboard in it — or put away.
    package func toggleRecord() {
        browse.inspecting.toggle()
        browse.ask(browse.inspecting ? .record : .grid)
    }

    /// ↩ in the bar: the expression as the statement's WHERE.
    package func filter(_ id: UUID, by expression: String) async {
        browse.bars[id, default: .init()].draft = expression
        await rewrite(id) { $0.filtered(by: expression) }
    }

    /// Filter by This Value, Exclude This Value.
    package func filter(_ id: UUID, column: String, value: String?, type: String, excluding: Bool) async {
        guard let dialect else { return }
        let condition = CellCondition.make(
            column: column, value: value, type: type, excluding: excluding, nullable: nullable(column, in: id), dialect: dialect)
        // What is typed in the bar and not run isn't lost, nor run unasked: the statement's own filter is added to.
        await rewrite(id) { read in condition.flatMap(read.adding) }
    }

    /// Why a cell can't be filtered by; nil when it can.
    package func refusal(column: String, value: String?, type: String) -> String? {
        guard let dialect else { return "This connection's rows aren't filtered from a cell." }
        if case .failure(let why) = CellCondition.make(column: column, value: value, type: type, excluding: false, dialect: dialect) { return why.message }
        return nil
    }

    /// Whether the catalog, where it was read, says the column may be NULL.
    private func nullable(_ column: String, in id: UUID) -> Bool {
        guard let session, let run = runs.first(where: { $0.id == id }), let table = browsed(run)?.table else { return true }
        return session.columns(of: table.name, in: table.schema ?? session.schema ?? "").first { $0.name == column }?.nullable ?? true
    }

    /// A header click: ascending, descending, none.
    package func sortByHeader(_ id: UUID, column: String) async {
        guard let run = runs.first(where: { $0.id == id }), let read = browsed(run) else { return }
        await sort(id, column: column, read.nextDirection(of: column))
    }

    package func sort(_ id: UUID, column: String, _ direction: TableBrowse.Direction) async {
        let before = browse.bars[id]?.headerSort
        await rewrite(id, headerSort: .some(direction == .none ? nil : column)) { $0.sorted(by: column, direction, replacing: before) }
    }

    package func clearSort(_ id: UUID) async { await rewrite(id, headerSort: .some(nil)) { $0.unsorted() } }

    // MARK: Running

    private func say(_ words: String?, on id: UUID) { browse.bars[id, default: .init()].error = words }

    /// The statement changed and run again in its tab. Edits not saved are
    /// asked about first; a statement that fails leaves everything as it was.
    private func rewrite(_ id: UUID, headerSort: String?? = nil, _ change: (TableBrowse) -> Result<TableBrowse, BrowseRefusal>) async {
        guard let session, let run = runs.first(where: { $0.id == id }), let read = browsed(run) else { return }
        guard !isRunning, !run.running else { return say("A statement is running: Stop it, or wait.", on: id) }
        let kind = session.connection.kind
        let new: TableBrowse
        switch change(read) {
        case .success(let changed): new = changed
        case .failure(let refusal): return say(refusal.message, on: id)
        }
        // A read, whatever the connection allows: the bar never writes.
        guard kind.onlyReads(new.statement), kind.danger(of: new.statement) == nil else { return say(BrowseRefusal.writes.message, on: id) }
        guard editors[id]?.saving != true else { return say("The rows are being saved: wait for it.", on: id) }
        let edited = editors[id]?.edits
        let count = unsavedEdits(in: run)
        if count > 0 {
            guard await confirmDiscard(count) else { return }
        }
        // `:name`s keep the values the run had; a new one is asked for.
        var sql = new.statement
        let names = SQLParameters.names(in: [sql], kind: kind)
        if !names.isEmpty {
            if names.contains(where: { parameterValues[$0] == nil }) {
                guard let values = await askParameters(names, parameterValues) else { return }
                parameterValues.merge(values) { $1 }
            }
            guard let filled = SQLParameters.filled([sql], values: parameterValues, kind: kind)?.first else { return }
            sql = filled
        }
        // Asked meanwhile: another run may have begun, or this one gone.
        guard !isRunning, runs.contains(where: { $0.id == id }) else { return }
        say(nil, on: id)
        let mine = beginRun()
        browsingRun = id
        let work = Task { @MainActor in
            defer { endRun(mine) }
            // A stopped count's ROLLBACK goes first.
            _ = await countTask?.value
            guard !Task.isCancelled else { return }
            var answer: Result<QueryResult, Error>?
            await session.run([sql], limit: run.limit ?? Settings.shared.databaseRowLimit, byPerson: true) { _, outcome in answer = outcome }
            if case .success? = answer {
                await session.noteTransaction(after: [sql], uncertain: nil)
            } else {
                await session.noteTransaction(after: [], uncertain: sql)
            }
            // Stopped: the bar says what Stop did, the rows stay.
            guard browsingRun == id else { return }
            browsingRun = nil
            guard let answer else { return say("The statement wasn't run: the connection isn't open.", on: id) }
            guard let at = runs.firstIndex(where: { $0.id == id }) else { return }
            switch answer {
            case .failure(let error):
                say(error.localizedDescription, on: id)
                model.record(sql, on: session.connection.id, rows: nil, error: error.localizedDescription)
            case .success(let result):
                model.record(sql, on: session.connection.id, rows: result.rows.count, error: nil)
                // Rows edited, or a Save begun, while it ran: nobody was asked about those.
                if let editor = editors[id], editor.saving || editor.edits != edited ?? PendingEdits() {
                    return say("Rows were edited meanwhile, so these were kept: save or discard them, then run it again.", on: id)
                }
                let old = runs[at].written ?? runs[at].sql
                editors[id] = nil
                runs[at].sql = sql
                runs[at].written = sql == new.statement ? nil : new.statement
                runs[at].result = result
                var bar = browse.bars[id] ?? .init()
                let earlier = [old] + bar.earlier
                bar.earlier = Array(earlier.prefix(50))
                bar.draft = nil
                if let headerSort { bar.headerSort = headerSort }
                browse.bars[id] = bar
                if old != new.statement { rewrite?(earlier, new.statement) }
            }
        }
        task = work
        await work.value
    }

    /// Stop, while a result was being run again in place: its rows stay,
    /// and the bar says whether the server stopped too.
    func stopBrowsing() {
        guard let id = browsingRun else { return }
        browsingRun = nil
        say("Stopping…", on: id)
        guard let session else { return say("Stopped.", on: id) }
        stopping = Task { @MainActor [weak self] in
            let outcome = await session.cancelOnServer()
            guard let self, self.runs.contains(where: { $0.id == id }) else { return }
            self.say(DatabaseSession.stopped(outcome), on: id)
        }
    }

    // MARK: The console's text

    /// Where a rewritten statement goes in `text`: the statement it was —
    /// or one of its earlier forms, after an Undo — the nearest to the
    /// caret. Nil when none is there: it was changed by hand, and that is
    /// never written over. Pure.
    package nonisolated static func place(of forms: [String], in text: String, statements: [NSRange], caret: Int) -> NSRange? {
        let ns = text as NSString
        for form in forms {
            // A statement's range leaves its semicolon out; a run's text may not.
            let wanted = (form.trimmingCharacters(in: .whitespacesAndNewlines) as NSString)
            let found = statements.filter { $0.length == wanted.length && ns.substring(with: $0) == wanted as String }
            func distance(_ range: NSRange) -> Int { caret < range.location ? range.location - caret : max(0, caret - NSMaxRange(range)) }
            if let nearest = found.min(by: { distance($0) < distance($1) }) { return nearest }
        }
        return nil
    }
}
