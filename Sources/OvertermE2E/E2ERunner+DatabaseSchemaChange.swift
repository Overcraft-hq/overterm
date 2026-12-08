#if E2E
import AppKit

/// The schema after DDL: an agent's statement that changes the schema, and the panel
/// listing what it made — and no longer what it dropped — with nobody
/// pressing Refresh; the history saying the agent ran it.
extension E2ERunner {
    func databaseSchemaChangeChecks(_ connection: DatabaseConnection) async {
        let model = DatabaseModel.shared
        let session = model.session(connection)
        await session.open()
        app.showDatabase(nil)
        let key = connection.id.uuidString
        model.expanded.formUnion([key, "\(key)/main"])
        await session.loadTables("main")
        check("the panel shows the connection's tables", model.panelVisible && model.shows(connection.id, schema: "main", table: nil))

        Settings.shared.set("database.agentWrites", .bool(true))
        DatabaseMCP.askOverride = { _ in true }
        defer {
            DatabaseMCP.askOverride = nil
            Settings.shared.set("database.agentWrites", nil)
        }
        func agent(_ sql: String) async -> String {
            let answer = try? await DatabaseMCP.call("db_query", ["connection": key, "sql": sql], model: model)
            return ((answer?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "nothing"
        }
        func listed(_ name: String) -> Bool { session.tables["main"]?.contains { $0.name == name } == true }

        let made = await agent("/* made by the agent */ CREATE TABLE agent_made (id INTEGER PRIMARY KEY, label TEXT)")
        check("an agent's CREATE TABLE runs", !made.contains("rror"), made)
        check("the panel lists the table without a refresh", await eventually(5) { listed("agent_made") }, "\(session.tables["main"]?.map(\.name) ?? [])")
        check(
            "and its columns are read again for completion",
            await eventually(5) { session.columns(of: "agent_made", in: "main").map(\.name) == ["id", "label"] })
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "the tree draws it", await eventually(5) { Self.accessibilityElementTexts(sidebar).contains("agent_made") },
                Self.accessibilityElementTexts(sidebar).prefix(40).joined(separator: " / "))
            Self.accessibilityTree(false)
        }
        let ran = model.history.first { $0.connection == connection.id }
        check(
            "the history keeps it as the agent's", ran?.sql.contains("CREATE TABLE agent_made") == true && ran?.agent != nil,
            "\(String(describing: ran))")

        // A row written reads nothing again; a DROP takes it off the list.
        let reads = session.catalogReads
        _ = await agent("INSERT INTO agent_made (label) VALUES ('x')")
        await pause(0.6)
        check("a row written reads no catalog again", session.catalogReads == reads && listed("agent_made"), "\(session.catalogReads - reads)")
        let dropped = await agent("DROP TABLE agent_made")
        check("an agent's DROP TABLE runs", !dropped.contains("rror"), dropped)
        check("and the panel stops listing it", await eventually(5) { session.tables["main"] != nil && !listed("agent_made") })
        model.collapse("\(key)/main")
    }
}
#endif
