import AppKit
import Combine
import SwiftUI

/// The database client: the sidebar's panel over the saved connections, a
/// connection's console in the editor, and the sheet that makes one.
extension TerminalWindowController {
    package var databaseActions: DatabaseActions {
        var actions = DatabaseActions(
            edit: { [weak self] connection, kind in self?.editDatabaseConnection(connection, kind: kind) },
            delete: { [weak self] in self?.deleteDatabaseConnection($0) },
            console: { [weak self] in self?.openDatabaseConsole($0) },
            run: { [weak self] connection, sql in self?.runInDatabaseConsole(connection, sql) },
            openObject: { [weak self] session, bucket, object in self?.openStorageObject(session, bucket, object) },
            prompt: { [weak self] title, detail, done in
                self?.askForName(title: title, detail: detail, initial: "", action: "Create") { name in
                    guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return "A name, please." }
                    done(name)
                    return nil
                }
            },
            deleteObjects: { [weak self] session, bucket, keys, prefix in self?.deleteStorageObjects(session, bucket, keys, refreshing: prefix) },
            upload: { [weak self] session, bucket, prefix in self?.uploadToStorage(session, bucket, prefix) },
            download: { [weak self] session, bucket, object in self?.downloadStorageObject(session, bucket, object) },
            copyLink: { [weak self] session, bucket, key in self?.copyStorageLink(session, bucket, key) },
            openRedisKey: { [weak self] session, db, key in self?.openRedisKey(session, db, key) },
            newRedisKey: { [weak self] session, db in
                self?.redisSlot.newKey(in: session, db: db)
                self?.showRedisSlot()
            },
            redisServer: { [weak self] session in self?.openRedisServer(session) },
            server: { [weak self] in self?.openDatabasePage(.server, for: $0) },
            users: { [weak self] in self?.openDatabasePage(.users, for: $0) },
            deleteRedisKey: { [weak self] session, db, key in self?.deleteRedisKey(session, db, key) },
            rename: { [weak self] title, current, done in
                self?.askForName(title: title, detail: "", initial: current, action: "Rename") { name in
                    guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return "A name, please." }
                    done(name)
                    return nil
                }
            }
        )
        actions.report = { [weak self] in self?.reportDatabaseError($0) }
        actions.insert = { [weak self] connection, sql in self?.insertInDatabaseConsole(connection, sql) }
        actions.deleteSaved = { [weak self] in self?.deleteSavedQuery($0) }
        actions.compareSchemas = { [weak self] connection in
            guard let self, let theme = self.theme else { return }
            self.presentSheet { close in SchemaCompareView(model: DatabaseModel.shared, left: connection, theme: theme, close: close) }
        }
        actions.migrations = { [weak self] connection, checkout in
            guard let self, let theme = self.theme else { return }
            // The checked connection's DATABASE_URL in the new tab's environment, no password.
            let typeInTab: (String, String, [String: String]) -> Void = { [weak self] command, folder, environment in
                _ = self?.newTab(in: URL(fileURLWithPath: folder), environment: environment, kubePin: nil, typing: command)
            }
            self.presentSheet { close in
                MigrationsView(session: DatabaseModel.shared.session(connection), checkout: checkout, theme: theme, typeInTab: typeInTab, close: close)
            }
        }
        actions.typeInTab = databaseActionsTypeInTab
        actions.showCheckout = { [weak self] checkout in
            // Another window's in front: its own checkout stays the model's.
            if let front = WindowList.front, front !== self, front.showsDatabasePanel { return }
            if DatabaseModel.shared.checkout != checkout { DatabaseModel.shared.checkout = checkout }
        }
        actions.openFound = { [weak self] in self?.openFoundDatabase($0) }
        actions.connectFound = { [weak self] in self?.connectFoundDatabase($0) }
        actions.showFound = { [weak self] in self?.revealOnDockerPage($0.id) }
        actions.saveUnsaved = { [weak self] in self?.saveUnsavedDatabase($0) }
        actions.forget = { [weak self] in self?.forgetUnsavedDatabase($0) }
        actions.copyLinkValid = { [weak self] session, bucket, key, seconds in self?.copyStorageLink(session, bucket, key, expires: seconds) }
        actions.importCSV = { [weak self] connection, table in
            guard let window = self?.window else { return }
            CSVImportFlow.run(table, connection: connection, model: DatabaseModel.shared, window: window)
        }
        actions.confirm = { [weak self] confirmation, then in
            guard let window = self?.window else { return }
            confirmation.present(on: window) { typed in if DatabaseProduction.accepts(typed, for: confirmation) { then() } }
        }
        return actions
    }

    /// A command typed into a new tab in the folder, never run (DB-N6's Run in a Tab).
    package var databaseActionsTypeInTab: (String, String) -> Void {
        { [weak self] command, folder in _ = self?.newTab(in: URL(fileURLWithPath: folder), environment: [:], kubePin: nil, typing: command) }
    }

    package func wireDatabase() {
        // The catalog read again after a statement changed it only where the panel shows.
        sidebarPanel.$panel
            // @Published fires before the value lands: the emitted one.
            .sink { [weak self] panel in DispatchQueue.main.async { self?.updateDatabaseVisibility(panel: panel) } }
            .store(in: &cancellables)
        updateDatabaseVisibility()
        // The window in front, not the one that set these last (TERM-G3).
        EditorViewController.onNewDatabaseConnection = { WindowList.front?.editDatabaseConnection(nil, kind: nil) }
        EditorViewController.onOpenTrace = { id in WindowList.front?.openTrace(id) }
        EditorViewController.onShowTable = { connection, table in WindowList.front?.showDatabaseTable(table, on: connection) }
        // Ask an Agent on a failed or slow statement, a slow query, a lock (DB-N1).
        DatabaseAgentBrief.present = { brief in WindowList.front?.presentDatabaseBrief(brief) }
        // A click on a Database row puts the keyboard there (DB-U1): the model is the app's.
        DatabaseModel.shared.takeKeyboard = { _ = WindowList.front?.focusColumn(.sidebar) }
        // A saved connection's password lent to its checkout's moved port (DB-N5): asked once.
        DatabaseSession.askToLend = { connection in
            guard let window = WindowList.front?.window, let from = connection.derivedFrom, let saved = DatabaseModel.shared.store.connection(from) else {
                return false
            }
            return await DatabaseCheckouts.reuseQuestion(connection, from: saved.name).ask(on: window) != nil
        }
        // A saved connection's forward, before one is started to production.
        KubeDatabaseOrigin.askProduction = { what, context in
            guard let window = WindowList.front?.window else { return false }
            return await WriteConfirmation(
                title: "Start a port-forward to \(what)?", scope: WriteConfirmation.productionMark + context.name, production: true,
                detail: "The connection is reached through it: kubectl port-forward, listening on this Mac alone until it is stopped on Kubernetes' page.",
                button: "Forward and Connect", critical: true
            ).ask(on: window) != nil
        }
        // Start beside a stopped container's connection: asked as Docker's page asks.
        DockerDatabaseOrigin.act = { action, container, done in
            guard let page = WindowList.front?.dockerPage else { return }
            page.guardedAct(action, on: [container]) { action in
                Task {
                    do {
                        try await DockerModel.shared.perform(action, on: container.Id)
                        done()
                    } catch {
                        page.actions?.alert("\(action.rawValue.capitalized) \(container.name)" as String, error.localizedDescription)
                    }
                }
            }
        }
    }

    /// A database brief in Ask an Agent's sheet (DB-N1): the selected tab's
    /// checkout's agents first, then the rest; a new one starts in its folder.
    package func presentDatabaseBrief(_ brief: DatabaseAgentBrief) {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        let agents = store.tabs.filter { $0.askableAgent != nil }
        let here = store.selected?.checkoutSource?.root.standardizedFileURL
        let mine = agents.filter { tab in here != nil && tab.checkoutSource?.root.standardizedFileURL == here }
        presentAskAgent(
            text: brief.text, command: nil, folder: store.selected?.workingDirectory, targets: mine + agents.filter { tab in !mine.contains { $0 === tab } },
            message: brief.message, subject: brief.subject, parts: brief.parts, diff: false, showsBrief: true)
    }

    /// View ▸ Database (⌥⌘B): the sidebar, on the database panel.
    @objc package func showDatabase(_ sender: Any?) {
        guard Settings.shared.databaseEnabled else { return }
        if hidesShownPanel(.database, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .database
        updateDatabaseVisibility(panel: .database)
    }

    /// Whether this window's sidebar shows the database panel, said to the
    /// app's model (CLAUDE.md: a panel reads nothing while it isn't on screen).
    package func updateDatabaseVisibility(panel: SidebarPanel? = nil) {
        DatabaseModel.shared.setPanelVisible(showsDatabasePanel(panel ?? sidebarPanel.panel), for: self)
    }

    private func showsDatabasePanel(_ panel: SidebarPanel) -> Bool {
        sidebarPanelOnScreen && window?.isVisible != false && panel == .database && Settings.shared.databaseEnabled
    }

    package var showsDatabasePanel: Bool { showsDatabasePanel(sidebarPanel.panel) }

    /// The window in front now: its checkout's connections are the ones the keyboard walks.
    package func bringDatabaseCheckout() {
        guard showsDatabasePanel else { return }
        let checkout = store.selected?.checkoutSource?.root.path
        if DatabaseModel.shared.checkout != checkout { DatabaseModel.shared.checkout = checkout }
    }

    package func databaseSettingsChanged() {
        // Agents' database tools come and go with the setting.
        BrowserBridge.shared.update()
        if !Settings.shared.databaseEnabled, sidebarPanel.panel == .database { sidebarPanel.panel = .files }
        updateDatabaseVisibility()
        DatabaseModel.shared.restartDiscovery()
        // The rail lists its icons from the setting: drawn again.
        sidebarPanel.objectWillChange.send()
    }

    /// New Connection… (with a kind picked) and Edit Connection…, in a sheet.
    package func editDatabaseConnection(_ connection: DatabaseConnection?, kind: DatabaseKind?) {
        let model = DatabaseModel.shared
        // At the address its origin has now: Save keeps it, another is the person's own.
        let start = connection.map(model.located) ?? DatabaseConnection(name: kind?.title ?? "PostgreSQL", kind: kind ?? .postgres)
        presentSheet { close in
            DatabaseConnectionForm(connection: start, isNew: connection == nil, store: model.store) { saved in
                close()
                guard let saved else { return }
                // Edited: the open session was the old connection's.
                if connection != nil { model.disconnect(saved) }
                model.expanded.insert(saved.id.uuidString)
                if saved.kind.isStorage {
                    Task { await model.storage(saved).open(byPerson: true) }
                } else {
                    Task { await model.session(saved).open(byPerson: true) }
                }
            }
        }
    }

    package func deleteDatabaseConnection(_ connection: DatabaseConnection) {
        guard let window else { return }
        // The shared sheet: Return on Cancel, Delete takes a click (CON-U2).
        WriteConfirmation(
            title: "Delete “\(connection.name)”?", scope: connection.name,
            detail: "Its saved password or key goes from the keychain too. Its console file stays.", button: "Delete", destroys: true
        ).present(on: window) { _ in
            do {
                try DatabaseModel.shared.delete(connection)
            } catch {
                NSAlert(error: error).beginSheetModal(for: window)
            }
        }
    }

    /// The connection's console, in the editor.
    package func openDatabaseConsole(_ connection: DatabaseConnection, then done: ((EditorViewController) -> Void)? = nil) {
        let url = DatabaseModel.shared.console(for: connection)
        openInEditor(url)
        guard let editor else { return }
        editor.open(url) { opened in
            guard opened else { return }
            // Its console runs on this connection, whatever it ran on before.
            if editor.active?.sqlConsole?.connection?.id != connection.id { editor.active?.sqlConsole?.use(connection) }
            done?(editor)
        }
    }

    /// A query from the panel (Select Top 100): written at the end of the
    /// console and run there, so it stays with what else was run.
    package func runInDatabaseConsole(_ connection: DatabaseConnection, _ sql: String) {
        putInDatabaseConsole(connection, sql, run: true)
    }

    /// `sql` written at the end of `connection`'s console, the caret at it —
    /// run there when `run`, else left for ⌘↩.
    package func putInDatabaseConsole(_ connection: DatabaseConnection, _ sql: String, run: Bool, range: TimeRange? = nil) {
        openDatabaseConsole(connection) { editor in
            guard let buffer = editor.active, let console = buffer.sqlConsole else { return }
            let text = buffer.storage.string
            let separator = text.isEmpty || text.hasSuffix("\n\n") ? "" : (text.hasSuffix("\n") ? "\n" : "\n\n")
            editor.replaceText(of: buffer, with: text + separator + sql + "\n")
            // The caret at the query's start — ⌘↩ runs it again — and the
            // console saved, as DataGrip keeps its consoles.
            let start = (text as NSString).length + (separator as NSString).length
            editor.textView.setSelectedRange(NSRange(location: start, length: 0))
            editor.textView.scrollRangeToVisible(NSRange(location: start, length: 0))
            editor.save(buffer, overwriting: false)
            if let range { console.session?.range = range }
            guard run else { return }
            // A Redis one may be two lines (SELECT, then VIEW): each its own command.
            let commands = connection.kind.statements(in: sql).map { (sql as NSString).substring(with: $0) }
            console.run(commands.isEmpty ? [sql] : commands)
        }
    }
}

// MARK: Storage

extension TerminalWindowController {
    package var storageObjectActions: StorageObjectActions {
        StorageObjectActions(
            download: { [weak self] in
                guard let self, let session = self.storageObject.session, let object = self.storageObject.object else { return }
                self.downloadStorageObject(session, self.storageObject.bucket, object)
            },
            openInEditor: { [weak self] in self?.openStorageObjectInEditor() },
            delete: { [weak self] in
                guard let self, let session = self.storageObject.session, let object = self.storageObject.object else { return }
                let parent = object.key.contains("/") ? String(object.key[...object.key.lastIndex(of: "/")!]) : ""
                self.deleteStorageObjects(session, self.storageObject.bucket, [object.key], refreshing: parent) { [weak self] in
                    self?.storageObject.close()
                }
            },
            copyLink: { [weak self] in
                guard let self, let session = self.storageObject.session, let object = self.storageObject.object else { return }
                self.copyStorageLink(session, self.storageObject.bucket, object.key)
            },
            close: { [weak self] in self?.toggleDiff(nil) }
        )
    }

    /// A stored file in the right-hand pane, which it joins as every pane there does.
    package func openStorageObject(_ session: StorageSession, _ bucket: String, _ object: StorageObject) {
        storageObject.show(object, in: bucket, session: session)
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.objectOpened = true
        rightPane.mode = .object
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// Asks — how many files, the first few by name — then deletes them.
    package func deleteStorageObjects(
        _ session: StorageSession, _ bucket: String, _ keys: [String], refreshing prefix: String, then done: (() -> Void)? = nil
    ) {
        guard let window, !keys.isEmpty else { return }
        let files = keys.filter { !$0.hasSuffix("/") }
        let title = files.count <= 1 ? "Delete “\(keys.first.map { $0.split(separator: "/").last.map(String.init) ?? $0 } ?? "")”?" : "Delete \(files.count) files?"
        let detail =
            (files.count > 1 ? files.prefix(5).joined(separator: "\n") + (files.count > 5 ? "\n…" : "") + "\n\n" : "")
            + "From \(session.client.path(bucket: bucket, key: "")). This can't be undone."
        // The shared sheet: Return on Cancel, Delete takes a click (CON-U2);
        // on production the connection's name typed.
        let question = DatabaseProduction.guarded(
            WriteConfirmation(title: title, scope: session.client.path(bucket: bucket, key: ""), detail: detail, button: "Delete", destroys: true), on: session.connection)
        question.present(on: window) { typed in
            guard DatabaseProduction.accepts(typed, for: question) else { return }
            Task {
                await session.delete(keys, in: bucket, refreshing: prefix)
                done?()
            }
        }
    }

    package func uploadToStorage(_ session: StorageSession, _ bucket: String, _ prefix: String) {
        guard let window else { return }
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.prompt = "Upload"
        panel.message = "To \(session.client.path(bucket: bucket, key: prefix))"
        panel.beginSheetModal(for: window) { response in
            guard response == .OK else { return }
            let urls = panel.urls
            MainActor.assumeIsolated {
                let upload = {
                    DatabaseModel.shared.expanded.insert("\(session.connection.id.uuidString)/\(bucket)")
                    Task { await session.upload(urls, to: bucket, prefix: prefix) }
                }
                // On production, asked with its name typed first.
                let path = session.client.path(bucket: bucket, key: prefix)
                guard let question = StorageCopy.uploadQuestion(urls.map(\.lastPathComponent), to: path, on: session.connection) else {
                    upload()
                    return
                }
                question.present(on: window) { typed in if DatabaseProduction.accepts(typed, for: question) { upload() } }
            }
        }
    }

    /// The whole file to where it is saved — through a file, never in
    /// memory — in the panel's transfers: its progress, Cancel, then Show
    /// in Finder; a failure said there (DB-U14).
    package func downloadStorageObject(_ session: StorageSession, _ bucket: String, _ object: StorageObject) {
        guard let window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = object.name
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                Task {
                    let done = await session.download(object, in: bucket, to: url)
                    // The transfers' list isn't on screen (a file's own page): Finder shows it, as before.
                    guard done, let self, self.sidebarPanel.panel != .database || !self.sidebarPanelOnScreen else { return }
                    NSWorkspace.shared.activateFileViewerSelecting([url])
                }
            }
        }
    }

    /// A copy in Overterm's cache, in the editor — read as text, not sent back.
    package func openStorageObjectInEditor() {
        guard let session = storageObject.session, let object = storageObject.object else { return }
        let bucket = storageObject.bucket
        let folder = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("\(AppEnvironment.bundleIdentifier)/Storage/\(session.connection.id.uuidString.prefix(8))/\(bucket)", isDirectory: true)
        let file = folder.appendingPathComponent(object.key)
        Task {
            do {
                try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
                try await session.client.download(bucket: bucket, key: object.key, to: file)
                openInEditor(file)
            } catch {
                reportDatabaseError(error)
            }
        }
    }

    /// S3: a presigned link for an hour; GCS: the console's page.
    package func copyStorageLink(_ session: StorageSession, _ bucket: String, _ key: String, expires: TimeInterval = 3600) {
        Task {
            do {
                guard let link = try await session.client.link(bucket: bucket, key: key, expires: expires) else { return }
                // A presigned link carries its signature: whoever holds it reads
                // the object for the hour — one of Overterm's secrets on the clipboard.
                PasteboardMarks.write(link.absoluteString, secret: !(link.query ?? "").isEmpty)
            } catch {
                reportDatabaseError(error)
            }
        }
    }

    package func reportDatabaseError(_ error: Error) {
        guard let window else { return }
        NSAlert(error: error).beginSheetModal(for: window)
    }
}

// MARK: Traces

extension TerminalWindowController {
    /// A trace's id (a log line's): in a Tempo connection's console, as a
    /// tab of its own — the first saved one; with none, one is asked for.
    package func openTrace(_ id: String) {
        guard let tempo = DatabaseModel.shared.store.connections.first(where: { $0.kind == .tempo }) else {
            reportDatabaseError(DatabaseError.failed("Trace \(id) — add a Tempo connection (Database ▸ + ▸ Tempo) to open it here."))
            return
        }
        runInDatabaseConsole(tempo, id)
    }

    /// A response's request or trace id (API-N7): a search for the lines
    /// that name it, put in the first Loki connection's console over the
    /// last hour — not run: a filter over every stream is a scan of the
    /// whole store, so ⌘↩ is the person's, the window theirs to narrow.
    package func searchLoki(for id: String) {
        guard let loki = DatabaseModel.shared.store.connections.first(where: { $0.kind == .loki }) else {
            reportDatabaseError(DatabaseError.failed("\(id) — add a Loki connection (Database ▸ + ▸ Loki) to search its logs here."))
            return
        }
        putInDatabaseConsole(loki, APITraceIDs.lokiQuery(id), run: false, range: .h1)
    }
}

// MARK: Redis

extension TerminalWindowController {
    package var redisSlotActions: RedisSlotActions {
        RedisSlotActions(
            confirm: { [weak self] title, detail, button, then in self?.confirmRedis(title, detail, button, then: then) },
            openKey: { [weak self] session, db, key in self?.openRedisKey(session, db, key) },
            close: { [weak self] in
                self?.redisSlot.show(.none)
                self?.toggleDiff(nil)
            }
        )
    }

    /// The Redis page in the right-hand pane, which it joins as every pane there does.
    package func showRedisSlot() {
        // A zoomed column hides the pane: what was asked for must show.
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.redisOpened = true
        rightPane.mode = .redis
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    package func openRedisKey(_ session: DatabaseSession, _ db: Int, _ key: String) {
        redisSlot.key.show(key, db: db, session: session)
        redisSlot.show(.key)
        showRedisSlot()
    }

    package func openRedisServer(_ session: DatabaseSession) {
        Task {
            if !session.isOpen { await session.open(byPerson: true) }
            redisSlot.server.show(session)
            redisSlot.show(.server)
            showRedisSlot()
        }
    }

    package func deleteRedisKey(_ session: DatabaseSession, _ db: Int, _ key: String) {
        confirmRedis(
            "Delete “\(key)”?", "This can't be undone.", "Delete", scope: "Redis · \(session.connection.name) · db\(db)"
        ) { [weak self] in
            Task {
                guard let driver = session.redis else { return }
                do {
                    let reply = try await driver.command(["UNLINK", key], db: db)
                    if case .error(let message) = reply { throw DatabaseError.failed(message) }
                    session.browser(db).removed(key)
                    if self?.redisSlot.page == .key, self?.redisSlot.key.name == key { self?.redisSlot.show(.none) }
                } catch {
                    self?.reportDatabaseError(error)
                }
            }
        }
    }

    /// Every one of Redis' asks deletes or cuts something off — a key, keys,
    /// the slow log, a client: the shared sheet, Return on Cancel (D-1).
    /// `scope`, the connection it reaches, where the caller knows it.
    package func confirmRedis(_ title: String, _ detail: String, _ button: String, scope: String? = nil, then: @escaping () -> Void) {
        guard let window else { return }
        WriteConfirmation(title: title, scope: scope, detail: detail, button: button, destroys: true).present(on: window) { _ in then() }
    }
}

// MARK: Server and Users pages

extension TerminalWindowController {
    package var databaseSlotActions: DatabaseSlotActions {
        DatabaseSlotActions(
            confirm: { [weak self] confirmation, then in
                guard let window = self?.window else { return }
                confirmation.present(on: window) { typed in then(typed) }
            },
            close: { [weak self] in
                self?.databaseSlot.show(.none)
                self?.toggleDiff(nil)
            },
            toConsole: { [weak self] connection, sql in self?.insertInDatabaseConsole(connection, sql) })
    }

    /// A connection's Server or Users page in the right slot, which it joins
    /// as every pane there does — read only while it shows.
    package func openDatabasePage(_ page: DatabaseSlotModel.Page, for connection: DatabaseConnection) {
        let session = DatabaseModel.shared.session(connection)
        switch page {
        case .server: databaseSlot.server.show(session)
        case .users: databaseSlot.users.show(session)
        case .none: break
        }
        databaseSlot.show(page)
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.databaseOpened = true
        rightPane.mode = .database
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// ⌘K: each connection's Server and Users pages, as far as its kind has them.
    package func databasePaletteItems() -> [PaletteItem] {
        guard Settings.shared.databaseEnabled else { return [] }
        var items = databaseReachItems()
        for connection in DatabaseModel.shared.store.connections {
            let features = connection.kind.features
            if features.contains(.monitoring), !connection.kind.isRedis {
                items.append(
                    PaletteItem(
                        id: "db.server.\(connection.id)", group: .action, title: "Server: \(connection.name)",
                        subtitle: "\(connection.kind.title) — sessions, slow queries, locks, sizes", symbol: "server.rack"
                    ) { [weak self] _, _ in self?.openDatabasePage(.server, for: connection) })
            }
            if features.contains(.users) {
                items.append(
                    PaletteItem(
                        id: "db.users.\(connection.id)", group: .action, title: "Users & Roles: \(connection.name)",
                        subtitle: "\(connection.kind.title) — users, roles, grants", symbol: "person.2"
                    ) { [weak self] _, _ in self?.openDatabasePage(.users, for: connection) })
            }
            // Its saved queries, each into its console at the caret (DB-U10).
            for query in DatabaseModel.shared.saved(for: connection.id) {
                items.append(
                    PaletteItem(
                        id: "db.saved.\(query.id)", group: .action, title: "Saved Query: \(query.name) — \(connection.name)",
                        subtitle: query.text.replacingOccurrences(of: "\n", with: " "), symbol: "bookmark"
                    ) { [weak self] _, _ in self?.insertInDatabaseConsole(connection, query.text) })
            }
        }
        return items
    }

    /// Go to Table…, and a new console on each connection — the
    /// checkout's first. Nothing is read for them, and no connection opens
    /// until one is picked.
    private func databaseReachItems() -> [PaletteItem] {
        let model = DatabaseModel.shared
        let checkout = databaseCheckout
        let connections = model.consoleConnections(for: checkout)
        guard !connections.isEmpty else { return [] }
        return [goToTableItem()]
            + connections.map { connection in
                PaletteItem(
                    id: "db.console.\(connection.id)", group: .action, title: "New Console: \(connection.name)",
                    subtitle: Self.databaseWords(connection), symbol: "terminal"
                ) { [weak self] _, _ in self?.openDatabaseConsole(connection) }
            }
    }

    private var databaseCheckout: String? { store.selected?.checkoutSource?.root.path }

    /// What ⌘K says of a connection: its kind, and that it is production —
    /// never its address.
    private static func databaseWords(_ connection: DatabaseConnection) -> String {
        connection.kind.title + (connection.isProduction ? " · production" : "")
    }

    /// The most tables ⌘K draws for what is typed.
    package static let tableRows = 200

    private func goToTableItem() -> PaletteItem {
        let hasTables = DatabaseModel.shared.hasReadTables(for: databaseCheckout)
        let none = "No tables read yet: open a connection in the Database panel"
        var item = PaletteItem(
            id: "db.goToTable", group: .action, title: "Go to Table…", subtitle: hasTables ? "A table's rows, by its name and schema" : none, symbol: "tablecells",
            command: "database.goToTable"
        ) { _, _ in }
        item.keywords = "database schema view"
        item.prompt = "Table, schema or connection…"
        item.unavailable = hasTables ? nil : none
        // Folded once, as the list opens.
        var finder: DatabaseTableFinder?
        item.search = { [weak self] query in
            guard let self else { return [] }
            let read = finder ?? DatabaseTableFinder(DatabaseModel.shared.readTables(for: self.databaseCheckout))
            finder = read
            return self.tableItems(read, matching: query)
        }
        return item
    }

    private func tableItems(_ finder: DatabaseTableFinder, matching query: String) -> [PaletteItem] {
        let (found, total) = finder.find(query, limit: Self.tableRows)
        let connections = Dictionary(DatabaseModel.shared.consoleConnections(for: databaseCheckout).map { ($0.id, $0) }) { first, _ in first }
        var items = found.compactMap { entry -> PaletteItem? in
            guard let connection = connections[entry.connection] else { return nil }
            let table = entry.table
            var item = PaletteItem(
                id: "db.table.\(connection.id)/\(table.schema)/\(table.name)", group: .action, title: table.name,
                subtitle: "\(table.schema) · \(connection.name) · \(Self.databaseWords(connection))", symbol: table.isView ? "eye" : "tablecells"
            ) { [weak self] run, _ in
                if run, let sql = DatabaseRowMenus.rows(of: table, on: connection) {
                    self?.runInDatabaseConsole(connection, sql)
                } else {
                    self?.showDatabaseTable(table, on: connection)
                }
            }
            item.verb = "show its rows"
            item.alternate = "its structure in the panel"
            return item
        }
        if total > found.count {
            var more = PaletteItem(id: "db.table.more", group: .action, title: "\(total - found.count) more", subtitle: "Type more of the name", symbol: "ellipsis") { _, _ in }
            more.unavailable = "Type more of the name"
            more.verb = "nothing: type more of the name"
            items.append(more)
        }
        return items
    }

    /// Go to Table…: ⌘K, already on the tables.
    @objc package func goToDatabaseTable(_ sender: Any?) {
        guard Settings.shared.databaseEnabled else { return NSSound.beep() }
        if paletteView?.isHidden != false { openPalette(countingTip: false) }
        palette.stopChoosing()
        let item = goToTableItem()
        guard item.unavailable == nil else {
            // The row says why.
            palette.query = item.title
            return
        }
        palette.choose(item)
    }

    /// F12 on a table's name, and ⌥↩ on ⌘K's: its structure in the panel.
    package func showDatabaseTable(_ table: CatalogTable, on connection: DatabaseConnection) {
        guard Settings.shared.databaseEnabled else { return }
        openSidebarPanel()
        sidebarPanel.panel = .database
        updateDatabaseVisibility(panel: .database)
        DatabaseModel.shared.reveal(table, on: connection, checkout: databaseCheckout)
    }

    /// A saved query into the connection's console, after the caret's
    /// statement, the caret on it and the editor given the keyboard — seen
    /// and changed before ⌘↩ runs it (DB-U10).
    package func insertInDatabaseConsole(_ connection: DatabaseConnection, _ sql: String) {
        openDatabaseConsole(connection) { editor in editor.insertIntoConsole(sql) }
    }

    /// A saved query's Delete…, asked on the shared sheet first.
    package func deleteSavedQuery(_ query: DatabaseModel.SavedQuery) {
        guard let window else { return }
        let connection = DatabaseModel.shared.store.connection(query.connection)
        WriteConfirmation(
            title: "Delete the saved query “\(query.name)”?", scope: connection?.name ?? query.name,
            detail: VisibleText.displayed(query.text), button: "Delete", destroys: true
        ).present(on: window) { _ in DatabaseModel.shared.remove(query) }
    }
}

// MARK: MCP

extension TerminalWindowController {
    /// An MCP server in the right-hand pane, connected — as every pane there joins it.
    package func inspectMCP(_ server: MCPServerConfig) {
        apiWorkspace.mcp.open(server)
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.mcpOpened = true
        rightPane.mode = .mcp
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }
}
