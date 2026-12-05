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
            inform: { [weak self] title, detail in self?.informAPI(title: title, detail: detail) },
            editSecrets: { [weak self] environment, collection in self?.editAPISecrets(environment, in: collection) },
            rename: { [weak self] item, name in try self?.renameAPIItem(item, to: name) ?? item.url },
            trash: { [weak self] item in self?.trashItem(item.url) },
            openDocs: { [weak self] in self?.openAPIDocs($0) },
            openMCP: { [weak self] in self?.inspectMCP($0) }
        )
    }

    /// The panel reads the disk only while it is the one on screen and the
    /// sidebar is open (CLAUDE.md).
    package func updateAPIVisibility(panel: SidebarPanel? = nil) {
        let shown = sidebarItem?.isCollapsed == false
        apiWorkspace.visible = shown && (panel ?? sidebarPanel.panel) == .api && Settings.shared.apiEnabled
    }

    /// View ▸ API Client: the sidebar, on the API panel.
    @objc package func showAPIClient(_ sender: Any?) {
        guard Settings.shared.apiEnabled else { return }
        if sidebarItem?.isCollapsed == true { toggleFileTree(nil) }
        sidebarPanel.panel = .api
        updateAPIVisibility(panel: .api)
    }

    /// The API client of the checkout an agent's pane is in: the panel's
    /// when it shows that checkout, else one of its own, read now.
    package func agentAPI(forPane tag: String) -> AgentAPI? {
        guard let tab = store.tabs.first(where: { $0.terminals.contains { $0.processTag == tag } }),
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
            ) { [weak self] _, _ in self?.openInEditor(request.url) }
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
        apiWorkspace.runner.run(items, title: title, in: collection, workspace: apiWorkspace)
        rightPane.mode = .runner
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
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
        let target = try apiWorkspace.rename(item, to: name)
        for spelling in spellings { editor?.filesMoved(from: spelling, to: target) }
        apiWorkspace.moveResults(from: item.url, resolved: old, to: target)
        editor?.reloadIfChangedOnDisk()
        // Their request views were made for the old path: sends recorded
        // there, Reveal and Ask Agent pointing at a file that is gone.
        editor?.requestsMoved()
        tree.reload()
        return target
    }

    /// A sheet that says something. A long text scrolls in a box of its
    /// own, the sheet's height capped: as informative text, an import's 40
    /// notes made the sheet taller than the window.
    package func informAPI(title: String, detail: String) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        let lines = detail.split(separator: "\n", omittingEmptySubsequences: false).count
        if lines <= Self.informLines {
            alert.informativeText = detail
        } else {
            let width: CGFloat = 440
            let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: width, height: 260))
            scroll.hasVerticalScroller = true
            scroll.borderType = .bezelBorder
            scroll.autohidesScrollers = true
            let text = NSTextView(frame: NSRect(x: 0, y: 0, width: width, height: 260))
            text.isEditable = false
            text.isSelectable = true
            text.drawsBackground = false
            text.textContainerInset = NSSize(width: 4, height: 6)
            text.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
            text.string = detail
            text.isVerticallyResizable = true
            text.autoresizingMask = [.width]
            text.textContainer?.widthTracksTextView = true
            scroll.documentView = text
            alert.accessoryView = scroll
        }
        alert.beginSheetModal(for: window)
    }

    /// Lines an informing sheet shows as its text; more scroll in a box.
    package static let informLines = 12

    package func reportAPIError(_ error: Error) {
        guard let window else { return }
        NSAlert(error: error).beginSheetModal(for: window)
    }
}
