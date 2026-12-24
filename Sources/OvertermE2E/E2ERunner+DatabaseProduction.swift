#if E2E
import AppKit
import SQLite3

/// DB-G2 (issue #20): a connection whose name says production is labelled
/// on its panel row and in its console, without anything set; a DROP there
/// is asked with its name typed and isn't sent without it; a local one is
/// asked as before, with no name.
extension E2ERunner {
    func databaseProductionChecks(_ local: DatabaseConnection, console: SQLConsole, editor: EditorViewController) async {
        let file = scratch.appendingPathComponent("shop-prod.sqlite")
        try? FileManager.default.removeItem(at: file)
        var db: OpaquePointer?
        sqlite3_open(file.path, &db)
        sqlite3_exec(db, "CREATE TABLE audit (id INTEGER PRIMARY KEY); CREATE TABLE scratch (id INTEGER);", nil, nil, nil)
        sqlite3_close(db)
        let model = DatabaseModel.shared
        var prod = DatabaseConnection(name: "shop-prod", kind: .sqlite)
        prod.filePath = file.path
        try? model.store.save(prod)
        check("a connection named …-prod is production by its name", prod.isProduction && !prod.production && !local.isProduction)

        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        if let sidebar = app.sidebarItem?.viewController.view {
            func said() -> [String] { Self.accessibilityElementTexts(sidebar) }
            func labelled() -> Bool {
                let words = said()
                guard let name = words.firstIndex(of: "shop-prod") else { return false }
                return words[name...].prefix(3).contains("Production")
            }
            check("its panel row is labelled production", await eventually(5) { labelled() }, said().prefix(40).joined(separator: " / "))
            let words = said()
            let localLabelled = words.firstIndex(of: "Shop").map { words[$0...].prefix(3).contains("Production") } ?? true
            check("and the local one's isn't", !localLabelled, words.prefix(40).joined(separator: " / "))
        } else {
            check("the sidebar", false)
        }

        let confirm = console.confirm
        let confirmNamed = console.confirmNamed
        let confirmWrite = console.confirmWrite
        defer {
            console.confirm = confirm
            console.confirmNamed = confirmNamed
            console.confirmWrite = confirmWrite
            console.use(local)
        }
        console.use(prod)
        check(
            "its console's toolbar says production", await eventually(5) { Self.accessibilityElementTexts(editor.view).contains("Production") },
            Self.accessibilityElementTexts(editor.view).prefix(30).joined(separator: " / "))

        // A DROP on production: asked with its name, not sent without it.
        var asked: [WriteConfirmation] = []
        var plainAsked = 0
        console.confirm = { _, _ in
            plainAsked += 1
            return true
        }
        console.confirmNamed = { question in
            asked.append(question)
            return "shop"
        }
        console.run(["DROP TABLE scratch"])
        check("a DROP on production is asked with its name to type", await eventually(5) { asked.count == 1 })
        let question = asked.first
        check(
            "naming the connection, in production's scope, the name greyed until typed",
            question?.typedName == "shop-prod" && question?.title.contains("shop-prod") == true
                && question?.scope?.hasPrefix(WriteConfirmation.productionMark) == true && question?.production == true
                && DestructiveKeys.enables("", name: question?.typedName) == false,
            "\(question?.title ?? "-") \(question?.scope ?? "-")")
        check("never the plain question", plainAsked == 0)
        // The console runs one thing at a time: the refused DROP done first.
        _ = await eventually(10) { !console.isRunning }
        console.run(["SELECT count(*) FROM scratch"])
        check("with the wrong name typed, nothing was dropped", await eventually(5) { console.current?.result?.rows == [["0"]] }, console.current?.error ?? "-")
        console.confirmNamed = { $0.typedName }
        _ = await eventually(10) { !console.isRunning }
        console.run(["DROP TABLE scratch"])
        _ = await eventually(10) { !console.isRunning }
        console.run(["SELECT count(*) FROM scratch"])
        check("with its name typed, it runs", await eventually(5) { console.current?.error?.contains("scratch") == true }, console.current?.error ?? "-")

        // Off production nothing changes: the counted question, no name.
        console.use(local)
        asked = []
        var counted: [WriteConfirmation] = []
        console.confirmWrite = { question in
            counted.append(question)
            return false
        }
        // The count above may still be running: a run asked for then is dropped.
        _ = await eventually(10) { !console.isRunning }
        console.run(["DELETE FROM orders"])
        check(
            "a local connection is asked as before",
            await eventually(10) { counted.count == 1 } && counted.last?.typedName == nil && counted.last?.production == false && asked.isEmpty,
            counted.last.map { "\($0.title) \($0.typedName ?? "-")" } ?? "none")
        try? model.store.delete(prod)
    }
}
#endif
