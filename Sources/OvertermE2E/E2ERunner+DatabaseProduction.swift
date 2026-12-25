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
        check("a connection named …-prod is production by its name", prod.isProduction && prod.productionClass == .automatic && !local.isProduction)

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

        await databaseProductionClassChecks(prod, console: console)
        try? model.store.delete(prod)
    }

    /// The class set by hand, both ways and for every kind: a connection its
    /// name makes production lowered (asked once, at Save) loses its label
    /// and its typed name; a bucket store raised gets them.
    private func databaseProductionClassChecks(_ prod: DatabaseConnection, console: SQLConsole) async {
        let model = DatabaseModel.shared
        var lowered = prod
        lowered.productionClass = .notProduction
        let question = DatabaseProduction.loweringQuestion(lowered, saved: prod)
        check(
            "lowering one its name makes production is asked, Return on Cancel",
            question?.title == "Treat shop-prod as not production?" && question?.destroys == true, question?.title ?? "none")
        check("…once: saved lowered, not again", DatabaseProduction.loweringQuestion(lowered, saved: lowered) == nil)
        try? model.store.save(lowered)

        var media = DatabaseConnection(name: "S3 - Prod", kind: .s3)
        media.provider = .minio
        media.host = "127.0.0.1"
        check("a bucket store named “S3 - Prod” isn't production by its names", !media.isProduction)
        media.productionClass = .production
        try? model.store.save(media)
        defer { try? model.store.delete(media) }

        guard let sidebar = app.sidebarItem?.viewController.view else { return check("the sidebar", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        func said() -> [String] { Self.accessibilityElementTexts(sidebar) }
        func labelled(_ name: String) -> Bool? {
            let words = said()
            return words.firstIndex(of: name).map { words[$0...].prefix(3).contains("Production") }
        }
        check(
            "the lowered one's row has no production label", await eventually(5) { labelled("shop-prod") == false },
            said().prefix(40).joined(separator: " / "))
        check(
            "the raised bucket store's row has one", await eventually(5) { labelled("S3 - Prod") == true },
            said().prefix(40).joined(separator: " / "))

        // Lowered, a DROP is asked as any other's: no name to type.
        var asked: [WriteConfirmation] = []
        console.confirmNamed = { question in
            asked.append(question)
            return nil
        }
        console.confirm = { _, _ in false }
        _ = await eventually(10) { !console.isRunning }
        console.use(lowered)
        console.run(["DROP TABLE audit"])
        _ = await eventually(10) { !console.isRunning }
        check("a DROP on the lowered one never asks for its name", asked.allSatisfy { $0.typedName == nil }, asked.map(\.title).joined(separator: " / "))
    }
}
#endif
