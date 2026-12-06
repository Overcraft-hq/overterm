#if E2E
import AppKit

/// The database client's gaps (issue-tracker#105): checks the `database`
/// scenario runs on its SQLite file.
extension E2ERunner {
    func databaseGapChecks(_ connection: DatabaseConnection, console: SQLConsole, editor: EditorViewController) async {
        await databaseProductionChecks(connection, console: console)
        await databaseAgentAccessChecks(connection)
        await databaseExplainChecks(console)
        await databaseLoadMoreChecks(console)
        await databaseStructureChecks(connection)
        await databaseParameterChecks(console)
        databaseGroupChecks(connection)
        await databaseTransactionChecks(console)
        await databaseImportChecks(connection)
    }

    /// DB-G9: a CSV's rows go into a table in one transaction, its header
    /// matched by name, an unknown column said and skipped.
    func databaseImportChecks(_ connection: DatabaseConnection) async {
        let session = DatabaseModel.shared.session(connection)
        let file = scratch.appendingPathComponent("import-orders.csv")
        try? "ID,total,note,extra\n4,1.5,fourth,x\n5,,\"a, b\",y\n".write(to: file, atomically: true, encoding: .utf8)
        await session.loadTables("main")
        guard let table = session.tables["main"]?.first(where: { $0.name == "orders" }) else { return check("the orders table is listed", false) }
        do {
            let prepared = try await CSVImportFlow.prepare(file, table: table, session: session)
            check("the question says what is skipped", prepared.question.detail.contains("Skipped — no column of that name: extra"), prepared.question.detail)
            try await prepared.run()
        } catch {
            return check("a CSV is imported", false, error.localizedDescription)
        }
        var rows: [[String?]] = []
        await session.run(["SELECT id, total, note FROM orders WHERE id > 3 ORDER BY id"], limit: 10) { _, outcome in rows = (try? outcome.get().rows) ?? [] }
        check("its rows are in the table, an empty field NULL", rows == [["4", "1.5", "fourth"], ["5", nil, "a, b"]], "\(rows)")
        await session.run(["DELETE FROM orders WHERE id > 3"], limit: 1) { _, _ in }
    }

    /// DB-G8: a BEGIN in the console is seen by SQLite's own word, closing
    /// asks while it is open, and a Roll Back ends it.
    func databaseTransactionChecks(_ console: SQLConsole) async {
        guard let session = console.session else { return check("the console's session", false) }
        console.run(["BEGIN"])
        check("a BEGIN leaves a transaction open, SQLite says", await eventually(5) { !console.isRunning && session.transactionOpen })
        check("…and closing the console asks", console.openTransactionNote()?.contains("transaction is open") == true)
        console.run(["ROLLBACK"])
        check("Roll Back ends it", await eventually(5) { !console.isRunning && !session.transactionOpen })
        check("…and closing asks nothing", console.openTransactionNote() == nil)
    }

    /// DB-G13: pasted URLs become connections, their passwords not in the
    /// file; a group lists its connections together, folded by its header.
    func databaseGroupChecks(_ connection: DatabaseConnection) {
        let model = DatabaseModel.shared
        let before = Set(model.store.connections.map(\.id))
        var reports: [String] = []
        DatabasePanelView.importConnections(
            "postgres://app:e2e-secret@db.example.test:5433/imported nonsense", store: model.store, report: { reports.append($0.localizedDescription) })
        let added = model.store.connections.filter { !before.contains($0.id) }
        defer { for connection in added { try? model.delete(connection) } }
        check("a pasted URL becomes a connection", added.map(\.name) == ["imported on db.example.test"], "\(added.map(\.name))")
        check("…what wasn't read is said by count", reports.last?.contains("1 not read") == true, "\(reports)")
        let saved = (try? String(contentsOf: model.store.file, encoding: .utf8)) ?? ""
        check("…its password not in the file", !saved.contains("e2e-secret"))
        guard var grouped = added.first else { return }
        grouped.group = "Imported"
        try? model.store.save(grouped)
        model.collapsedGroups.insert("Imported")
        defer { model.collapsedGroups.remove("Imported") }
        check("a folded group's connections aren't walked by the keyboard", !model.keyRows().contains { $0.connection.id == grouped.id })
        model.collapsedGroups.remove("Imported")
        check("…and are once it opens", model.keyRows().contains { $0.connection.id == grouped.id })
    }

    /// DB-G7: a `:name` is asked for, written in as a value, and its value
    /// remembered for the next run.
    func databaseParameterChecks(_ console: SQLConsole) async {
        let ask = console.askParameters
        defer { console.askParameters = ask }
        var asked: [[String: String]] = []
        console.askParameters = { names, remembered in
            asked.append(remembered)
            return names == ["id"] ? ["id": "3"] : nil
        }
        console.run(["SELECT note FROM orders WHERE id = :id"])
        check("a placeholder's value is asked and written in", await eventually(5) { console.current?.result?.rows == [["third"]] }, console.current?.error ?? "-")
        console.run(["SELECT note FROM orders WHERE id = :id"])
        check("…and remembered the next time", await eventually(5) { asked.count == 2 && asked.last?["id"] == "3" }, "\(asked)")
    }

    /// DB-G4: a table opened in the panel reads its keys and definition;
    /// Copy DDL copies it.
    func databaseStructureChecks(_ connection: DatabaseConnection) async {
        let model = DatabaseModel.shared
        let session = model.session(connection)
        let key = connection.id.uuidString
        model.expanded.insert(key)
        model.expanded.insert("\(key)/main")
        model.expanded.insert("\(key)/main/orders")
        model.filter = ""
        app.showDatabase(nil)
        let structureKey = DatabaseSession.structureKey("orders", in: "main")
        check(
            "an open table reads its keys", await eventually(5) { session.structures[structureKey]?.columns["id"]?.primary == true },
            "\(String(describing: session.structures[structureKey]))")
        check("…and its definition", session.structures[structureKey]?.ddl?.contains("CREATE TABLE orders") == true, session.structures[structureKey]?.ddl ?? "-")
        guard let table = session.tables["main"]?.first(where: { $0.name == "orders" }) else { return check("the orders table is listed", false) }
        let copy = DatabaseRowMenus.table(table, connection: connection, actions: DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in }), session: session)
        check("the table's menu has Copy DDL", copy.contains { $0.title == "Copy DDL" }, "\(copy.compactMap(\.title))")
    }

    /// DB-G6: a read cut at the row limit runs again for another limit's
    /// worth, until it isn't cut.
    func databaseLoadMoreChecks(_ console: SQLConsole) async {
        let limit = Settings.shared.databaseRowLimit
        Settings.shared.set("database.rowLimit", .int(100))
        defer { Settings.shared.set("database.rowLimit", .int(limit)) }
        console.run(["WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 250) SELECT x FROM c"])
        check(
            "a read is cut at the row limit", await eventually(5) { console.current?.result?.truncated == true && console.current?.result?.rows.count == 100 },
            "\(console.current?.result?.rows.count ?? -1)")
        guard let id = console.current?.id else { return }
        console.loadMore(id)
        check("Load More runs it again for twice as many", await eventually(5) { !console.isRunning && console.current?.result?.rows.count == 200 })
        console.loadMore(id)
        check(
            "…until it isn't cut", await eventually(5) { !console.isRunning && console.current?.result?.truncated == false },
            "\(console.current?.result?.rows.count ?? -1)")
    }

    /// DB-G5: Explain shows SQLite's plan as a tree in a tab of its own;
    /// Analyze, which SQLite hasn't, is said and nothing runs.
    func databaseExplainChecks(_ console: SQLConsole) async {
        console.explain("SELECT * FROM orders WHERE total > 5 ORDER BY total;", analyze: false)
        check(
            "Explain shows the plan in a tab", await eventually(5) { console.current?.plan?.nodes.contains { $0.text.contains("orders") } == true },
            console.current?.error ?? "\(console.current?.plan?.nodes ?? [])")
        check("…not timed: nothing ran", console.current?.plan?.analyzed == false)
        console.explain("SELECT * FROM orders", analyze: true)
        check(
            "SQLite's missing Analyze is said", await eventually(3) { console.current?.error?.contains("no Explain Analyze") == true },
            console.current?.error ?? "-")
    }

    /// DB-G3: a connection closed to agents isn't listed; one that asks
    /// asks before a read, then answers it.
    func databaseAgentAccessChecks(_ connection: DatabaseConnection) async {
        let model = DatabaseModel.shared
        var closed = connection
        closed.id = UUID()
        closed.name = "Shop closed"
        closed.agentAccess = .off
        var asking = connection
        asking.id = UUID()
        asking.name = "Shop asking"
        asking.agentAccess = .ask
        try? model.store.save(closed)
        try? model.store.save(asking)
        defer {
            try? model.delete(closed)
            try? model.delete(asking)
            DatabaseMCP.askOverride = nil
        }
        func text(_ answer: [String: Any]?) -> String { ((answer?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }
        let listed = text(try? await DatabaseMCP.call("db_connections", [:], model: model))
        check("a connection closed to agents isn't listed", !listed.contains("Shop closed") && listed.contains("Shop asking"), listed)
        var asked: [String] = []
        DatabaseMCP.askOverride = {
            asked.append($0)
            return true
        }
        let answer = text(try? await DatabaseMCP.call("db_query", ["connection": "Shop asking", "sql": "SELECT count(*) AS n FROM orders"], model: model))
        check("one that asks asks before a read", asked.count == 1 && asked.first?.contains("SELECT count(*)") == true, "\(asked)")
        check("…then answers it", answer.contains("| 3"), answer)
    }

    /// DB-G2: a connection named like production is production — a
    /// destroying statement asked whatever Settings says, the question
    /// with its name typed and production's scope; the agents' list says it.
    func databaseProductionChecks(_ connection: DatabaseConnection, console: SQLConsole) async {
        let model = DatabaseModel.shared
        var production = connection
        production.id = UUID()
        production.name = "Shop-prod"
        try? model.store.save(production)
        defer {
            console.use(connection)
            try? model.delete(production)
        }
        check("a connection named like production is production", production.isProduction)
        check("…and its copy named otherwise is not", !connection.isProduction)
        let setting = Settings.shared.databaseConfirmDestructive
        Settings.shared.set("database.confirmDestructive", .bool(false))
        defer { Settings.shared.set("database.confirmDestructive", .bool(setting)) }
        console.use(production)
        let confirm = console.confirm
        defer { console.confirm = confirm }
        var asked: String?
        console.confirm = { sql, _ in
            asked = sql
            return false
        }
        console.run(["DELETE FROM orders"])
        check("production asks a destroying statement whatever Settings says", await eventually(5) { asked == "DELETE FROM orders" }, asked ?? "-")
        let question = SQLConsole.destructiveQuestion("DELETE FROM orders", why: "Every row.", on: production)
        check("…its name typed", question.typedName == "Shop-prod" && question.production, question.typedName ?? "-")
        console.run(["SELECT count(*) FROM orders"])
        check("refused, nothing was deleted", await eventually(5) { console.current?.result?.rows == [["3"]] }, console.current?.error ?? "-")
        check(
            "the agents' list says it is production",
            DatabaseMCP.describe([production], storage: false).contains("production"), DatabaseMCP.describe([production], storage: false))
    }
}
#endif
