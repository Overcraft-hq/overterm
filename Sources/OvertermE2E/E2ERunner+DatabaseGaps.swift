#if E2E
import AppKit

/// The database client's gaps (issue-tracker#105): checks the `database`
/// scenario runs on its SQLite file.
extension E2ERunner {
    func databaseGapChecks(_ connection: DatabaseConnection, console: SQLConsole, editor: EditorViewController) async {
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
}
#endif
