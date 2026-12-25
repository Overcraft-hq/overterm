import AppKit
import Combine

/// The API client: the sidebar's panel over the checkout's Bruno
/// collections, and `.bru` requests in the editor, sent through the
/// window's APIWorkspace.
extension TerminalWindowController {
    package func wireAPI() {
        editor?.apiWorkspace = apiWorkspace
        // The window holding the pane, whichever set this last (TERM-G3).
        BrowserBridge.shared.resolveAPI = { tag in Self.locate(pane: tag)?.0.agentAPI(forPane: tag) }
        apiWorkspace.askAgent = { [weak self] text, folder in self?.askAgentAboutAPI(text, folder: folder) }
        apiWorkspace.actions = makeAPIActions()
        // A response's trace chip (API-N7): Tempo's and Loki's saved connections.
        apiWorkspace.traceActions = APITraceActions(
            hasTempo: { DatabaseModel.shared.store.connections.contains { $0.kind == .tempo } },
            hasLoki: { DatabaseModel.shared.store.connections.contains { $0.kind == .loki } },
            openTrace: { [weak self] id in self?.openTrace(id) },
            searchLogs: { [weak self] id in self?.searchLoki(for: id) })
        // A container's published port's New API Request (API-N4): the window in front's.
        DockerPortPill.newRequest = { url in WindowList.front?.newAPIRequest(to: url) }
        // A log's `file:line` (FLOW-G9): in the front window's editor, or said not found.
        LogsPane.openFile = { url, line in WindowList.front?.openInEditor(url, line: line) }
        LogsPane.notFound = { token, place in
            NSSound.beep()
            WindowList.front?.alert(
                "\(token) isn't in \(place)", "Looked for through the container's mounted folders, then in the checkout — its top, and down its folders, bounded.")
        }
        // Where to look for an API being served: the selected tab's ports.
        // A checkout's API often runs in its compose stack: those ports too.
        apiWorkspace.ports = { [weak self] in self?.store.selected.map { ($0.ports + $0.containerPorts).map(\.port) } ?? [] }
        editor?.apiWorkspaceChanged()
        sidebarPanel.$panel
            // @Published fires before the value lands.
            .sink { [weak self] panel in
                DispatchQueue.main.async { self?.updateAPIVisibility(panel: panel) }
            }
            .store(in: &cancellables)
        // A save here or an agent's edit: the tree and its names follow.
        let saved = editor?.onSaved
        editor?.onSaved = { [weak self] in
            saved?()
            if self?.apiWorkspace.visible == true { self?.apiWorkspace.reload() }
        }
        diff.$files
            .dropFirst()
            .debounce(for: .milliseconds(800), scheduler: DispatchQueue.main)
            .sink { [weak self] files in
                guard let self, self.apiWorkspace.visible, files.contains(where: { $0.path.hasSuffix(".bru") || $0.path.hasSuffix("bruno.json") })
                else { return }
                self.apiWorkspace.reload()
            }
            .store(in: &cancellables)
        updateAPIVisibility()
    }

    /// What the API panel and a request's environment chip ask the window to do.
    package func makeAPIActions() -> APIActions {
        APIActions(
            open: { [weak self] in self?.openInEditor($0) },
            prompt: { [weak self] title, initial, done in self?.askForAPIName(title: title, initial: initial, done: done) },
            report: { [weak self] in self?.reportAPIError($0) },
            run: { [weak self] items, title in self?.runAPI(items, title: title) },
            editSecrets: { [weak self] environment, collection in self?.editAPISecrets(environment, in: collection) },
            rename: { [weak self] item, name in try self?.renameAPIItem(item, to: name) ?? item.url },
            move: { [weak self] item, folder in try self?.moveAPIItem(item, into: folder) ?? item.url },
            reorder: { [weak self] item, index in try self?.reorderAPIItem(item, to: index) },
            trash: { [weak self] item in self?.trashItem(item.url) },
            openDocs: { [weak self] in self?.openAPIDocs($0) },
            openMCP: { [weak self] in self?.inspectMCP($0) },
            confirm: { [weak self] question, then in
                guard let window = self?.window else { return NSSound.beep() }
                question.present(on: window, then: then)
            }
        )
    }

    /// The panel reads the disk only while it is the one on screen and the
    /// sidebar is open (CLAUDE.md).
    package func updateAPIVisibility(panel: SidebarPanel? = nil) {
        let shown = sidebarPanelOnScreen
        apiWorkspace.visible = shown && (panel ?? sidebarPanel.panel) == .api && Settings.shared.apiEnabled
    }

    /// View ▸ API Client: the sidebar, on the API panel.
    @objc package func showAPIClient(_ sender: Any?) {
        guard Settings.shared.apiEnabled else { return }
        if hidesShownPanel(.api, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .api
        updateAPIVisibility(panel: .api)
    }

    /// The API client of the checkout an agent's pane is in: the panel's
    /// when it shows that checkout, else one of its own, read now.
    package func agentAPI(forPane tag: String) -> AgentAPI? {
        guard let tab = store.liveTabs.first(where: { $0.terminals.contains { $0.processTag == tag } }),
            let root = tab.checkoutSource?.root
        else { return nil }
        // Read on the agent's call (APIMCP awaits loadIfNeeded), off the main thread.
        if apiWorkspace.root?.standardizedFileURL == root.standardizedFileURL { return apiWorkspace }
        let workspace = agentAPIWorkspaces[root.standardizedFileURL.path] ?? APIWorkspace(personalRoot: nil, session: apiWorkspace.session)
        agentAPIWorkspaces[root.standardizedFileURL.path] = workspace
        workspace.setRoot(root)
        return workspace
    }

    package func apiSettingsChanged() {
        BrowserBridge.shared.update()
        if !Settings.shared.apiEnabled, sidebarPanel.panel == .api { sidebarPanel.panel = .files }
        // The rail lists its icons from the setting: drawn again.
        sidebarPanel.objectWillChange.send()
        updateAPIVisibility()
    }

    /// ⌘K's rows of the API client: each request of the collection already
    /// read (method, name, folders), opened in the editor; then a row a
    /// switch to each other environment. Never a read of the disk — with
    /// the panel never shown, there are none.
    package func apiPaletteItems() -> [PaletteItem] {
        guard Settings.shared.apiEnabled, let collection = apiWorkspace.collection else { return [] }
        var items = apiWorkspace.paletteRequests.map { request in
            PaletteItem(
                id: "api.request.\(request.url.path)", group: .api, title: "\(request.method.uppercased()) \(request.name)",
                subtitle: ([collection.name] + (request.folder.isEmpty ? [] : [request.folder])).joined(separator: " / "),
                symbol: "arrow.left.arrow.right"
            ) { [weak self] _, _ in
                self?.apiWorkspace.revealInTree(request.url)
                self?.openInEditor(request.url)
            }
        }
        let current = apiWorkspace.environmentName
        for name in apiWorkspace.paletteEnvironments where name != current {
            items.append(
                PaletteItem(
                    id: "api.environment.\(name)", group: .action, title: "Switch Environment to \(name)",
                    subtitle: "API client — \(collection.name)", symbol: "globe"
                ) { [weak self] _, _ in self?.switchAPIEnvironment(to: name, in: collection.root) })
        }
        if current != nil {
            items.append(
                PaletteItem(
                    id: "api.environment.none", group: .action, title: "Switch Environment to None", subtitle: "API client — \(collection.name)",
                    symbol: "globe"
                ) { [weak self] _, _ in self?.switchAPIEnvironment(to: nil, in: collection.root) })
        }
        return items
    }

    /// A palette row's switch: only while the collection it was offered
    /// for is still the one picked — a row chosen after the checkout
    /// changed would set another collection's environment.
    package func switchAPIEnvironment(to name: String?, in root: URL) {
        guard let collection = apiWorkspace.collection, collection.root.standardizedFileURL == root.standardizedFileURL else { return NSSound.beep() }
        guard name == nil || collection.environments.contains(where: { $0.name == name }) else { return NSSound.beep() }
        apiWorkspace.environmentName = name
    }

    /// Runs requests and folders into the right-hand pane's Runner.
    package func runAPI(_ items: [APIItem], title: String) {
        guard
            let collection = apiWorkspace.collection(containing: items.first?.url ?? URL(fileURLWithPath: "/"))
                ?? apiWorkspace.collection
        else { return }
        // A folder, or what changes something, on production: asked first (API-G1).
        apiWorkspace.confirmRun(items, title: title, in: collection) { [weak self] environment in
            guard let self else { return }
            self.apiWorkspace.runner.run(items, title: title, in: collection, workspace: self.apiWorkspace, environment: environment)
            self.rightPane.mode = .runner
            if self.diffItem?.isCollapsed == true { self.toggleDiff(nil) }
            self.updateRightPaneVisibility()
        }
    }

    /// The last run again, under Bruno's own CLI, in a new tab at the
    /// collection — for scripts that need npm packages.
    package func runAPIWithBru() {
        let runner = apiWorkspace.runner
        guard let root = runner.collectionRoot, let collection = apiWorkspace.collections.first(where: { $0.root == root }) else { return }
        // The environment the Runner shows, not whatever is picked by now.
        let command = APIRunner.bruCommand(for: runner.lastItems, in: collection, environment: runner.environment)
        newTab(in: root, running: command)
    }

    package func askForAPIName(title: String, initial: String, done: @escaping (String) -> Void) {
        askForName(title: title, detail: "", initial: initial, action: "OK") { name in
            guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return "A name, please." }
            done(name)
            return nil
        }
    }

    package func editAPISecrets(_ environment: String, in collection: BrunoCollection) {
        let workspace = apiWorkspace
        let file = workspace.environmentFile(environment, in: collection)
        let names = file?.secretNames ?? []
        var values: [String: String] = [:]
        for name in names { values[name] = workspace.secrets.value(collection: collection.root, environment: environment, name: name) }
        presentSheet { close in
            APISecretsView(
                environment: environment, names: names, values: values,
                save: { [weak self] names, values in
                    close()
                    do {
                        try workspace.saveSecrets(names, values: values, environment: environment, in: collection)
                    } catch {
                        self?.reportAPIError(error)
                    }
                }, cancel: close)
        }
    }

    /// New API Request to :N (API-N4) — a pane's port, a forward, a
    /// container's published port, Activity's Listening: a draft in the
    /// API client, its address the listener's, opened in the editor.
    package func newAPIRequest(to url: URL) {
        guard Settings.shared.apiEnabled else { return NSSound.beep() }
        Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                self.openInEditor(try await self.apiWorkspace.newDraft(toListener: url))
            } catch {
                self.reportAPIError(error)
            }
        }
    }

    /// A request and its response to an agent, as the browser's ✦ hands a page.
    package func askAgentAboutAPI(_ text: String, folder: URL?) {
        let selected = store.selected
        let agents = store.tabs.filter { $0.askableAgent != nil }
        let ordered = agents.filter { $0.id == selected?.id } + agents.filter { $0.id != selected?.id }
        presentAskAgent(text: text, command: nil, folder: folder?.path ?? selected?.workingDirectory, targets: ordered)
    }

    /// Renames a request or folder from the API panel. Its file is
    /// rewritten (its meta name), so a tab with unsaved edits in it is
    /// saved first — else the rename would leave them behind, and the next
    /// ⌘S would put the old file back beside the new one. The editor's tabs
    /// follow it, as they do a rename in Files.
    ///
    /// Paths are matched with their links resolved, before the move: the
    /// panel's tree lists /private/var where the editor opened /var, and
    /// a folder linked into the checkout differs the same way.
    package func renameAPIItem(_ item: APIItem, to name: String) throws -> URL {
        try relocateAPIItem(item) { try apiWorkspace.rename(item, to: name) }
    }

    /// Moves a request or folder into another folder of its collection
    /// (API-U11) — rename's path: unsaved edits saved first, the tabs and
    /// the last results following it.
    package func moveAPIItem(_ item: APIItem, into folder: URL) throws -> URL {
        try relocateAPIItem(item) { try apiWorkspace.move(item, into: folder) }
    }

    /// Puts a request at `index` among those beside it (API-U11): their
    /// tabs' unsaved edits saved first, since their files' meta seq is
    /// rewritten, then read back. A tab that isn't saved — its file changed
    /// on disk (the sheet asks), or the write failed (the alert says) —
    /// stops the reorder: written under its edits, a Save Anyway would put
    /// its old seq back over the new one.
    package func reorderAPIItem(_ item: APIItem, to index: Int) throws {
        let siblings = Set(apiWorkspace.siblingRequests(of: item).map { $0.url.resolvingSymlinksInPath().path })
        for buffer in editor?.buffers ?? [] where buffer.document.isDirty {
            guard let url = buffer.url, siblings.contains(url.resolvingSymlinksInPath().path) else { continue }
            // Formatted: written now or not at all, never after a formatter.
            editor?.save(buffer, overwriting: false, formatted: true)
            // The sheet or the alert save put up says why; nothing more here.
            guard !buffer.document.isDirty else { return }
        }
        try apiWorkspace.reorder(item, to: index)
        editor?.reloadIfChangedOnDisk()
    }

    /// What a rename and a move share: the item's file or folder changes
    /// place by `change`, and everything open on it follows.
    private func relocateAPIItem(_ item: APIItem, _ change: () throws -> URL) throws -> URL {
        let old = item.url.resolvingSymlinksInPath().path
        // Each tab's own spelling of what is being renamed, for filesMoved.
        var spellings: Set<URL> = []
        for buffer in editor?.buffers ?? [] {
            guard let url = buffer.url else { continue }
            let resolved = url.resolvingSymlinksInPath().path
            guard resolved == old || resolved.hasPrefix(old + "/") else { continue }
            spellings.insert(URL(fileURLWithPath: String(url.path.dropLast(resolved.count - old.count))))
            // Unformatted, so it is written now, before the rename reads it.
            if buffer.document.isDirty { editor?.save(buffer, overwriting: false, formatted: true) }
        }
        let target = try change()
        for spelling in spellings { editor?.filesMoved(from: spelling, to: target) }
        apiWorkspace.moveResults(from: item.url, resolved: old, to: target)
        editor?.reloadIfChangedOnDisk()
        // Their request views were made for the old path: sends recorded
        // there, Reveal and Ask Agent pointing at a file that is gone.
        editor?.requestsMoved()
        tree.reload()
        return target
    }

    package func reportAPIError(_ error: Error) {
        guard let window else { return }
        NSAlert(error: error).beginSheetModal(for: window)
    }
}
