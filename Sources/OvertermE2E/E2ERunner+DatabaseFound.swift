#if E2E
import AppKit
import Carbon.HIToolbox

/// Found Here, against the fake engine and with nothing saved: the
/// databases running are listed by themselves, ↩ is the form filled in,
/// Connect Without Saving a connection of this run only, and Save… keeps it.
extension E2ERunner {
    func databaseFoundChecks() async {
        let model = DatabaseModel.shared
        let docker = DockerModel.shared
        let socket = "/tmp/ot-found-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        do {
            try fake.start()
        } catch {
            return check("the fake engine starts", false, "\(error)")
        }
        let redis = E2ERedisServer()
        let port = redis?.port ?? Self.freePort()
        let checkout = app.store.selected?.checkoutSource?.root.path
        docker.use(DockerEndpoint(address: .unix(socket), context: nil, source: "OVERTERM_DOCKER_HOST"))
        docker.stop()
        defer {
            docker.use(nil)
            docker.stop()
            fake.stop()
            redis?.stop()
        }
        let cache = fake.add(
            name: "ot-shop-cache-1", image: "bitnami/redis:7", project: "ot-shop", workingDir: checkout ?? "/work/ot-shop", service: "cache",
            ports: [DockerPort(IP: "127.0.0.1", PrivatePort: 6379, PublicPort: port, Type: "tcp")], env: ["REDIS_PASSWORD=otpass"])
        _ = fake.add(
            name: "ot-blog-db-1", image: "postgres:16", project: "ot-blog", workingDir: "/work/ot-blog", service: "db",
            ports: [DockerPort(PrivatePort: 5432, Type: "tcp")], env: ["POSTGRES_PASSWORD=x"])
        _ = fake.add(name: "ledger", image: "mysql:8", state: .exited)
        _ = fake.add(name: "ot-shop-web-1", image: "nginx:1.27", project: "ot-shop", service: "web")

        check("nothing is saved", model.store.connections.isEmpty && !model.hasConnections)
        check("Docker isn't watched before the panel shows", !docker.isWatching && model.found.isEmpty && fake.requests.isEmpty, "\(fake.requests)")
        app.showDatabase(nil)
        let listed = await eventually(10) { model.listedFound().count == 3 }
        check(
            "the databases running are listed, no key pressed", listed && Set(model.listedFound().map(\.name)) == ["ot-shop cache", "ot-blog db", "ledger"],
            "\(model.listedFound().map(\.name))")
        check("without an inspect of any", !fake.requests.contains { $0.contains(cache) }, "\(fake.requests)")
        func texts() -> [String] { app.sidebarItem.map { Self.accessibilityElementTexts($0.viewController.view) } ?? [] }
        Self.accessibilityTree(true)
        check(
            "the empty panel draws them, each with its state",
            await eventually(5) {
                let said = texts().joined(separator: " / ")
                return ["ot-shop cache", "Redis · running", "PostgreSQL · port not published", "MySQL · stopped", "New Connection…", "Import URLs…"]
                    .allSatisfy(said.contains)
            }, texts().joined(separator: " / "))
        Self.accessibilityTree(false)
        await databaseFoundPictures("empty")

        // By keyboard: ↩ is the form, as Docker's `d`.
        app.focusColumn(.sidebar)
        model.keyRow = "found-\(cache)"
        var titles: [String] = []
        app.sidebarMenuRecorder = {
            titles = $0
            return true
        }
        _ = databaseSidebarKey(46, "m")
        app.sidebarMenuRecorder = nil
        check("its menu has both ways in, and Docker", Array(titles.prefix(2)) == ["New Connection…", "Connect Without Saving"] && titles.contains("Show in Docker"), "\(titles)")
        _ = databaseSidebarKey(36, "\r")
        check(
            "↩ opens the form, filled in",
            await eventually(5) {
                self.window.attachedSheet != nil && self.app.databaseDraft?.connection.port == port && self.app.databaseDraft?.password == "otpass"
            }, "\(String(describing: app.databaseDraft?.connection))")
        await databasePicture("found-form", sheet: true)
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(3) { self.window.attachedSheet == nil }
        check("closed, nothing is saved", model.store.connections.isEmpty && !model.hasConnections)

        // One that can't be reached: why, over the window.
        if let stopped = model.listedFound().first(where: { $0.name == "ledger" }) {
            app.connectFoundDatabase(stopped)
            check("a stopped one says so, with Start", await eventually(5) { self.sheetTexts().joined(separator: " ").contains("ledger isn't running") }, "\(sheetTexts())")
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(3) { self.window.attachedSheet == nil }
        }

        // Connected to for this run alone.
        guard let row = model.listedFound().first(where: { $0.id == cache }) else { return check("the cache is still listed", false) }
        app.connectFoundDatabase(row)
        guard await eventually(10, { model.unsaved.count == 1 }), let connection = model.unsaved.first else {
            return check("Connect Without Saving makes a connection of this run", false, "\(sheetTexts())")
        }
        let id = connection.id
        if redis != nil {
            check("it connects, with the container's password", await eventually(10) { model.session(connection).isOpen }, "\(model.session(connection).state)")
        } else {
            note("no redis-server here: the unsaved connection's opening isn't checked")
        }
        check("its row stands for the container's", !model.listedFound().contains { $0.id == cache } && model.keyRow == id.uuidString, model.keyRow ?? "none")
        app.runInDatabaseConsole(connection, "PING")
        check("its console opens", await eventually(5) { self.app.editor?.active?.sqlConsole?.connection?.id == id })
        let console = app.editor?.active?.url
        check("in the run's own folder, no session's", DatabaseModel.isRunConsole(console) && app.editor?.sessionFiles(shown: true)?.files.contains { $0.path == console?.path } != true)
        _ = await eventually(5) { redis == nil || !model.history(for: id).isEmpty }
        func written(_ words: String) -> [String] {
            let folder = AppEnvironment.supportDirectory.appendingPathComponent("Database")
            return (FileManager.default.enumerator(at: folder, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? [])
                .filter { (try? String(contentsOf: $0, encoding: .utf8))?.contains(words) == true }.map(\.lastPathComponent)
        }
        check(
            "nothing of it is written: not it, its password nor what it ran",
            written(id.uuidString).isEmpty && written("otpass").isEmpty && model.store.secrets.value(.password, for: id) == nil, "\(written(id.uuidString))")
        let agents = (try? await DatabaseMCP.call("db_connections", [:], model: model)).map { "\($0)" } ?? ""
        check("no agent sees it, nor what was found", !agents.isEmpty && !agents.contains("ot-shop") && !agents.contains("ot-blog"), agents)
        await databaseFoundPictures("unsaved")

        // Save…: the same connection, kept.
        app.saveUnsavedDatabase(connection)
        check("Save… is the form", await eventually(5) { self.window.attachedSheet != nil })
        await pause(0.5)
        if !clickSheetButton("Add"), let sheet = window.attachedSheet,
            let enter = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: sheet.windowNumber,
                context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: UInt16(kVK_Return))
        {
            _ = sheet.performKeyEquivalent(with: enter)
        }
        check(
            "and keeps it, its password with the saved ones'",
            await eventually(5) { model.store.connections.map(\.id) == [id] && model.unsaved.isEmpty && model.store.secrets.value(.password, for: id) == "otpass" },
            "\(model.store.connections.map(\.name))")
        check(
            "its console goes on, a file that is kept",
            await eventually(5) { self.app.editor?.active?.sqlConsole?.connection?.id == id && !DatabaseModel.isRunConsole(self.app.editor?.active?.url) },
            app.editor?.active?.url?.path ?? "none")
        if redis != nil { check("still connected", model.session(connection).isOpen, "\(model.session(connection).state)") }
        check("and it isn't found again", model.listedFound().map(\.name).sorted() == ["ledger", "ot-blog db"], "\(model.listedFound().map(\.name))")
        await databaseFoundPictures("saved")
        if let saved = model.store.connection(id) {
            await databaseOriginChecks(saved, fake: fake, container: cache, port: port, checkout: checkout, answers: redis != nil)
        }

        // Off: nothing listed, nothing read.
        Settings.shared.set("database.discover", .bool(false))
        check("the setting off, none is listed", await eventually(5) { model.found.isEmpty && !docker.isWatching })
        Settings.shared.set("database.discover", nil)
        check("on again, they are", await eventually(10) { model.listedFound().count == 2 })
        app.sidebarPanel.panel = .files
        check("another panel up, Docker is let go", await eventually(5) { model.found.isEmpty && !docker.isWatching })
        if let saved = model.store.connection(id) { try? model.delete(saved) }
        if let kept = app.editor?.active?.url { app.editor?.filesRemoved(at: kept) }
    }

    /// The saved one's container made again on another port, while another
    /// project takes the old: it opens where its container is, or says why not.
    private func databaseOriginChecks(
        _ saved: DatabaseConnection, fake: FakeDockerEngine, container: String, port: Int, checkout: String?, answers: Bool
    ) async {
        let model = DatabaseModel.shared
        let said = saved.origin?.said ?? "none"
        check("it remembers its service", said == "ot-shop cache", said)
        if checkout != nil {
            check(
                "This Checkout has it, bound to nothing",
                model.bindings[saved.id] == nil
                    && model.panelSections().first { $0.title == DatabaseCheckouts.sectionTitle }?.connections.map(\.id) == [saved.id],
                "\(model.panelSections().map(\.title))")
        }
        func add(_ project: String, _ folder: String, _ port: Int, _ state: ContainerState = .running) -> String {
            fake.add(
                name: "\(project)-cache-1", image: "bitnami/redis:7", state: state, project: project, workingDir: folder, service: "cache",
                ports: [DockerPort(IP: "127.0.0.1", PrivatePort: 6379, PublicPort: port, Type: "tcp")], env: ["REDIS_PASSWORD=otpass"])
        }
        let home = checkout ?? "/work/ot-shop"
        model.disconnect(saved)
        _ = await eventually(5) { !model.session(saved).isOpen }
        fake.removeContainer(container)
        let other = add("ot-blog", "/work/ot-blog", port)
        // The panel's own verb, as a click on the row's Connect.
        func connect() async { await model.session(saved).open(byPerson: true) }
        await connect()
        let gone = "\(model.session(saved).state)"
        check("its container gone, the other project's on its port isn't opened", gone.contains("ot-shop has no cache container"), gone)
        // Open, its row says why beneath it.
        model.expanded.insert(saved.id.uuidString)
        await databaseFoundPictures("origin-gone")

        let stopped = add("ot-shop", home, port, .exited)
        await connect()
        check(
            "stopped, it says so, with Start", "\(model.session(saved).state)".contains("running, so its database can") && model.session(saved).steps.first?.title == "Start",
            "\(model.session(saved).state) \(model.session(saved).steps.map(\.title))")
        await databaseFoundPictures("origin-stopped")
        fake.removeContainer(stopped)

        let moved = E2ERedisServer()
        defer { moved?.stop() }
        let there = moved?.port ?? Self.freePort()
        let again = add("ot-shop", home, there)
        await connect()
        let session = model.session(saved)
        if answers, moved != nil {
            check("made again on another port, the saved connection opens there", session.isOpen && session.address.port == there, "\(session.state) \(String(describing: session.address.port))")
        } else {
            check("made again on another port, it is looked for there", session.address.port == there, "\(session.state)")
        }
        check("what is saved is as it was", model.store.connection(saved.id) == saved)
        check(
            "and it isn't found again, the other project's is",
            await eventually(5) { !model.listedFound().contains { $0.id == again } && model.listedFound().contains { $0.id == other } },
            "\(model.listedFound().map(\.name))")
        let help = model.help(saved)
        check("its row says where it is from", help.contains("From ot-shop cache") && help.contains(String(there)), help)
        await databaseFoundPictures("origin-moved")

        app.editDatabaseConnection(saved, kind: nil)
        Self.accessibilityTree(true)
        func form() -> String { (window.attachedSheet?.contentView).map { Self.accessibilityElementTexts($0).joined(separator: " / ") } ?? "" }
        check("its form says so too", await eventually(5) { form().contains("looked up at each connect") }, form())
        Self.accessibilityTree(false)
        await databasePicture("origin-form", sheet: true)
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(3) { self.window.attachedSheet == nil }
        fake.removeContainer(other)
        fake.removeContainer(again)
        // As the checks after this left it: its row still stands for the cache.
        _ = add("ot-shop", home, there)
        _ = await eventually(5) { model.listedFound().count == 2 }
    }

    /// The window dark, light, and with the panel at its narrowest.
    private func databaseFoundPictures(_ name: String) async {
        await databasePicture("found-\(name)")
        let split = app.split.splitView
        let width = app.sidebarItem?.viewController.view.frame.width ?? 260
        split.setPosition(app.sidebarItem?.minimumThickness ?? 180, ofDividerAt: 0)
        Settings.shared.set("appearance.theme", .string("Claude Light"))
        await pause(1)
        await databasePicture("found-\(name)-narrow-light")
        Settings.shared.set("appearance.theme", nil)
        split.setPosition(width, ofDividerAt: 0)
        await pause(0.5)
    }
}
#endif
