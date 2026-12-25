#if E2E
import AppKit
import Carbon.HIToolbox

/// Open in Database… beyond the filled form, against the fake engine: why a
/// container opens in none, said where the verb was pressed; the form saved
/// and its connection listed; a second `d` that makes no copy.
extension E2ERunner {
    /// The window's sheet, or the window, as a picture where pictures are asked for.
    private func databasePicture(_ name: String, sheet: Bool = false) async {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty else { return }
        await pause(0.5)
        try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        let path = (folder as NSString).appendingPathComponent("docker-db-\(name).png")
        guard sheet else { return app.captureWindow(to: path) }
        // An alert's window may not be the window server's to give: drawn by its own view then.
        guard let shown = window.attachedSheet, let view = shown.contentView else { return }
        if await eventually(2, { self.app.windowImage(shown) != nil }) { return app.captureWindow(to: path, window: shown) }
        guard let layer = view.layer, let image = view.bitmapImageRepForCachingDisplay(in: view.bounds),
            let context = NSGraphicsContext(bitmapImageRep: image)?.cgContext
        else { return }
        context.setFillColor(gray: 0.2, alpha: 1)
        context.fill(view.bounds)
        layer.render(in: context)
        context.flush()
        try? image.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    private func databasePictureLight(_ name: String) async {
        Settings.shared.set("appearance.theme", .string("Catppuccin Latte"))
        await eventually(3) { self.app.theme?.isDark == false }
        await databasePicture(name + "-light")
        Settings.shared.set("appearance.theme", nil)
        await eventually(3) { self.app.theme?.isDark == true }
    }

    /// The rail's Docker panel shows, the page closed.
    func dockerDatabaseChecks(_ fake: FakeDockerEngine) async {
        let docker = DockerModel.shared
        let panel = app.dockerPanel
        let page = app.dockerPage
        let store = DatabaseModel.shared.store
        let before = store.connections.map(\.id)
        var copied: [String] = [], typed: [String] = []
        let saved = page.actions
        page.actions?.copy = { copied.append($0) }
        page.actions?.run = { command, _ in typed.append(command) }
        defer { page.actions = saved }
        func verb(_ id: String) -> ResourceVerb? { docker.container(id).flatMap { container in panel.verbs(container).first { $0.key == "d" } } }
        func said() -> String { sheetTexts().joined(separator: " ") }
        func putAway() async {
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(3) { self.window.attachedSheet == nil }
        }
        func press(_ characters: String) -> Bool {
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                context: nil, characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: 0
            ).map { app.sidebarKey($0) } == true
        }

        // The commonest compose database: no `ports:`.
        let unpublished = fake.add(
            name: "ot-books-db-1", image: "postgres:16", project: "ot-books", service: "db", ports: [DockerPort(PrivatePort: 5432, Type: "tcp")],
            env: ["POSTGRES_PASSWORD=hunter2"])
        guard await eventually(5, { docker.container(unpublished) != nil }) else { return check("a database without ports is listed", false) }
        check("the Docker page isn't on screen", app.store.showingOverlay != .docker && !page.visible)
        panel.keyRow = unpublished
        app.focusColumn(.sidebar)
        check("d in the rail's panel is a database's", press("d"))
        check(
            "a port not published is said over the window, the page closed",
            await eventually(5) { said().contains("PostgreSQL listens on 5432 in ot-books-db-1") && said().contains(#"ports: ["5432:5432"]"#) }, said())
        await databasePicture("rail-unpublished", sheet: true)
        check("and copies the compose file's line", clickSheetButton("Copy ports: Line") && copied == [#"ports: ["5432:5432"]"#], "\(copied)")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        // The right slot has the same verb.
        if let container = docker.container(unpublished) { app.showContainer(container) }
        check("the container opens in the right slot", await eventually(5) { panel.session?.detail?.name == "ot-books-db-1" })
        verb(unpublished)?.perform()
        check("the slot's says it too", await eventually(5) { said().contains("isn't published on this Mac") }, said())
        await databasePicture("slot-unpublished")
        check("with its own client beside it", clickSheetButton("Open psql"))
        check("opened in the container", await eventually(5) { typed.last?.contains("docker exec -it ot-books-db-1") == true }, typed.last ?? "nothing")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        app.toggleDiff(nil)

        // Stopped: Start is there.
        fake.set(unpublished, state: .exited)
        _ = await eventually(5) { docker.container(unpublished)?.state == .exited }
        verb(unpublished)?.perform()
        check("a stopped one says so", await eventually(5) { said().contains("ot-books-db-1 isn't running") }, said())
        let started = clickSheetButton("Start")
        check("and starts from there", await eventually(5) { started && docker.container(unpublished)?.state == .running })
        _ = await eventually(3) { self.window.attachedSheet == nil }

        // Published, its password in a secret's file: the form, saved.
        let port = Self.freePort()
        let ledger = fake.add(
            name: "ot-ledger-db-1", image: "bitnami/postgresql:16", project: "ot-ledger", service: "db",
            ports: [DockerPort(IP: "0.0.0.0", PrivatePort: 5432, PublicPort: port, Type: "tcp")],
            env: ["POSTGRESQL_USERNAME=app", "POSTGRESQL_DATABASE=ledger", "POSTGRESQL_PASSWORD_FILE=/run/secrets/pg"])
        _ = await eventually(5) { docker.container(ledger) != nil }
        verb(ledger)?.perform()
        check("d opens the form", await eventually(5) { self.window.attachedSheet != nil && self.app.databaseDraft?.connection.port == port })
        let draft = app.databaseDraft
        check(
            "with Bitnami's names, and the secret's file said",
            draft?.connection.user == "app" && draft?.connection.database == "ledger" && draft?.note?.contains("POSTGRESQL_PASSWORD_FILE") == true,
            "\(String(describing: draft))")
        await databasePicture("form-note", sheet: true)
        // SwiftUI's default button, by its key inside the sheet's own window.
        if !clickSheetButton("Add"), let sheet = window.attachedSheet,
            let enter = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: sheet.windowNumber,
                context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: UInt16(kVK_Return))
        {
            _ = sheet.performKeyEquivalent(with: enter)
        }
        func added() -> [DatabaseConnection] { store.connections.filter { !before.contains($0.id) } }
        check("Add saves it", await eventually(5) { self.window.attachedSheet == nil && added().map(\.name) == ["ot-ledger db"] }, "\(added().map(\.name))")
        check(
            "the Database panel shows, on it",
            await eventually(5) { self.app.sidebarPanel.panel == .database && DatabaseModel.shared.keyRow == added().first?.id.uuidString })
        await databasePicture("saved")
        let named = await shownText { $0.contains("ot-ledger db") }
        check("and lists it", named != nil)

        // The same key again: no form, no copy.
        app.showDockerPanel(nil)
        DatabaseModel.shared.keyRow = nil
        _ = await eventually(3) { self.app.sidebarPanel.panel == .docker }
        verb(ledger)?.perform()
        check(
            "a second d goes to the connection already saved",
            await eventually(5) { self.app.sidebarPanel.panel == .database && DatabaseModel.shared.keyRow == added().first?.id.uuidString })
        check("without a form or a copy", window.attachedSheet == nil && added().count == 1, "\(added().map(\.name))")
        for connection in added() { try? store.delete(connection) }

        // On the page: its banner, with the same steps.
        app.showOverlay(.docker)
        _ = await eventually(3) { page.visible }
        page.selection = [unpublished]
        page.press("d")
        check(
            "on the page its banner says it", await eventually(5) { page.error?.contains("isn't published on this Mac") == true } && window.attachedSheet == nil,
            page.error ?? "nothing")
        let offered = await shownText { $0.contains("Copy ports: Line") }
        check("with what to do beside it", offered != nil)
        await databasePicture("page-banner")
        await databasePictureLight("page-banner")
        page.error = nil
        // The feature off: greyed, with why.
        Settings.shared.set("database.enabled", .bool(false))
        check("with the Database client off the verb is greyed, and says why", verb(ledger)?.unavailable?.contains("Settings ▸ Database") == true)
        page.selection = [ledger]
        page.press("d")
        check("and its key says the same", page.keySaid?.contains("Settings ▸ Database") == true, page.keySaid ?? "nothing")
        Settings.shared.set("database.enabled", nil)
        page.selection = []
        app.hideOverlay()
        app.showDockerPanel(nil)
        for id in [unpublished, ledger] { try? await docker.remove(id, force: true) }
        _ = await eventually(5) { docker.container(ledger) == nil && docker.container(unpublished) == nil }
        panel.keyRow = nil
    }
}
#endif
