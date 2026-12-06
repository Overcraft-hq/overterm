#if E2E
import AppKit

/// The database client's gaps (issue-tracker#105): checks the `database`
/// scenario runs on its SQLite file.
extension E2ERunner {
    func databaseGapChecks(_ connection: DatabaseConnection, console: SQLConsole, editor: EditorViewController) async {
        await databaseProductionChecks(connection, console: console)
        await databaseAgentAccessChecks(connection)
        await databaseExplainChecks(console)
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
