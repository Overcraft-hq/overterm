#if E2E
import AppKit

/// The database client's gaps (issue-tracker#105): checks the `database`
/// scenario runs on its SQLite file.
extension E2ERunner {
    func databaseGapChecks(_ connection: DatabaseConnection, console: SQLConsole, editor: EditorViewController) async {
        await databaseProductionChecks(connection, console: console)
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
