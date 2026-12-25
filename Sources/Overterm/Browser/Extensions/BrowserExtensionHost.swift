import AppKit
import Combine
import WebKit

/// WebKit's extension controller, with what it needs to run anything
/// (Spike P4: without tabs nothing works): every browser workspace — a
/// terminal tab's — is an extension "window", each of its pages a "tab",
/// and every change is told to the controller. One for the app, on the
/// shared profile's store.
@MainActor
final class BrowserExtensionHost: NSObject, WKWebExtensionControllerDelegate {
    let controller: WKWebExtensionController
    private unowned let owner: BrowserExtensions
    private var contexts: [String: WKWebExtensionContext] = [:]
    private(set) var problems: [String: String] = [:]
    private var windows: [ObjectIdentifier: ExtensionWindow] = [:]
    private var tabs: [ObjectIdentifier: ExtensionTab] = [:]
    private var tabObservers: [ObjectIdentifier: AnyCancellable] = [:]
    private var focused: ExtensionWindow?
    /// When the controller was made: WebKit counts a load within 5 s of it
    /// as the browser starting (`runtime.onStartup`), never an install, so
    /// an extension the person adds is loaded after that window
    /// (`WebExtensionController::freshlyCreatedTimeout`, read in WebKit's
    /// source; docs/design/browser/spikes.md, 1.3).
    private let made = Date()
    static let freshWindow: TimeInterval = 5.5
    /// Extensions whose background page hasn't answered yet, and how long
    /// a launch waits for them.
    private var starting: Set<String> = []
    private static let backgroundLimit: Duration = .seconds(5)

    init(owner: BrowserExtensions) {
        self.owner = owner
        let configuration: WKWebExtensionController.Configuration
        if AppEnvironment.isIsolated {
            // An isolated run's identifier is its own, and its storage goes
            // in its own support folder (a private setter, guarded): never
            // under the user's ~/Library/WebKit. Without the setter, memory.
            let id = BrowserExtensions.controllerIdentifier(namespace: AppEnvironment.browserDataStoreNamespace)
            let candidate = WKWebExtensionController.Configuration(identifier: id)
            let setter = NSSelectorFromString("_setStorageDirectoryPath:")
            if candidate.responds(to: setter) {
                let folder = BrowserExtensionStore.folder.appendingPathComponent("Storage", isDirectory: true)
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                candidate.perform(setter, with: folder.path)
                configuration = candidate
            } else {
                configuration = .nonPersistent()
            }
        } else {
            configuration = WKWebExtensionController.Configuration(identifier: BrowserExtensions.controllerIdentifier(namespace: "user"))
        }
        configuration.defaultWebsiteDataStore = BrowserDataStores.shared
        controller = WKWebExtensionController(configuration: configuration)
        super.init()
        controller.delegate = self
    }

    func tearDown() {
        for context in contexts.values { try? controller.unload(context) }
        contexts = [:]
        starting = []
        tabObservers = [:]
        windows = [:]
        tabs = [:]
    }

    // MARK: Loading

    func loadAll() async {
        for record in owner.store.running where contexts[record.id] == nil {
            await load(record, fresh: owner.justAdded.contains(record.id))
        }
        await backgroundsStarted()
        owner.refreshEntries()
    }

    func load(_ record: BrowserExtensionRecord, fresh: Bool) async {
        guard contexts[record.id] == nil, owner.store.running.contains(where: { $0.id == record.id }) else { return }
        problems[record.id] = nil
        // A new extension past the controller's first 5 s, when WebKit
        // fires onStartup instead of onInstalled (spikes.md 1.3).
        if fresh || owner.justAdded.contains(record.id) {
            let wait = made.addingTimeInterval(Self.freshWindow).timeIntervalSinceNow
            if wait > 0 { try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000)) }
        }
        let webExtension: WKWebExtension
        do {
            webExtension = try await WKWebExtension(resourceBaseURL: URL(fileURLWithPath: record.path, isDirectory: true))
        } catch {
            problems[record.id] = error.localizedDescription
            return
        }
        guard contexts[record.id] == nil else { return }
        owner.justAdded.remove(record.id)
        let context = WKWebExtensionContext(for: webExtension)
        context.uniqueIdentifier = record.id
        if let base = URL(string: "webkit-extension://\(record.id)/") { context.baseURL = base }
        context.isInspectable = true
        context.inspectionName = record.name
        context.hasAccessToPrivateData = record.inPrivatePages
        for permission in webExtension.requestedPermissions where record.permissions.contains(permission.rawValue) {
            context.setPermissionStatus(.grantedExplicitly, for: permission)
        }
        // Native messaging is refused (spikes 1.5): never granted, so the
        // delegate is never asked to reach another app.
        context.setPermissionStatus(.deniedExplicitly, for: .nativeMessaging)
        setGrants(record, on: context)
        do {
            try controller.load(context)
        } catch {
            problems[record.id] = error.localizedDescription
            return
        }
        contexts[record.id] = context
        if webExtension.hasBackgroundContent { loadBackground(of: context, id: record.id) }
        owner.actionsChanged.send()
    }

    /// Its background page started on its own: WebKit may never answer, and
    /// a load that waited for it held everything after it — the other
    /// extensions' too.
    private func loadBackground(of context: WKWebExtensionContext, id: String) {
        starting.insert(id)
        Task { [weak self] in
            var problem: String?
            do { try await context.loadBackgroundContent() } catch { problem = error.localizedDescription }
            guard let self, self.contexts[id] === context else { return }
            self.starting.remove(id)
            if let problem { self.problems[id] = problem }
            self.owner.refreshEntries()
            self.owner.actionsChanged.send()
        }
    }

    /// Waits for the background pages still starting, all together and
    /// never past the limit: a page opened before they run asks them
    /// something nobody answers.
    private func backgroundsStarted() async {
        let limit = ContinuousClock.now + Self.backgroundLimit
        while !starting.isEmpty, ContinuousClock.now < limit { try? await Task.sleep(for: .milliseconds(50)) }
    }

    func unload(_ id: String) {
        guard let context = contexts.removeValue(forKey: id) else { return }
        starting.remove(id)
        try? controller.unload(context)
        problems[id] = nil
    }

    func removeData(_ id: String) async {
        if let context = contexts[id], let record = await controller.dataRecord(ofTypes: WKWebExtensionController.allExtensionDataTypes, for: context) {
            await controller.removeData(ofTypes: WKWebExtensionController.allExtensionDataTypes, from: [record])
        }
        unload(id)
    }

    /// The person's grants and denials, as WebKit holds them: replaced whole.
    func applyGrants(_ record: BrowserExtensionRecord) {
        guard let context = contexts[record.id] else { return }
        setGrants(record, on: context)
        owner.actionsChanged.send()
    }

    private func setGrants(_ record: BrowserExtensionRecord, on context: WKWebExtensionContext) {
        var granted: [WKWebExtension.MatchPattern: Date] = [:]
        for grant in record.grants where grant.isLive(at: Date()) {
            guard let pattern = try? WKWebExtension.MatchPattern(string: grant.pattern) else { continue }
            granted[pattern] = grant.until ?? .distantFuture
        }
        var denied: [WKWebExtension.MatchPattern: Date] = [:]
        for site in record.denied {
            guard let pattern = try? WKWebExtension.MatchPattern(string: "*://\(site)/*") else { continue }
            denied[pattern] = .distantFuture
        }
        context.grantedPermissionMatchPatterns = granted
        context.deniedPermissionMatchPatterns = denied
    }

    var commandLines: [String: [String]] {
        contexts.mapValues { context in
            context.commands.filter { $0.id != "_execute_action" }.map { command in
                let key = command.activationKey.map { BrowserExtensionHost.keyText(key: $0, flags: command.modifierFlags) }
                return key.map { "\($0) — \(command.title)" } ?? command.title
            }
        }
    }

    static func keyText(key: String, flags: NSEvent.ModifierFlags) -> String {
        var text = ""
        if flags.contains(.control) { text += "⌃" }
        if flags.contains(.option) { text += "⌥" }
        if flags.contains(.shift) { text += "⇧" }
        if flags.contains(.command) { text += "⌘" }
        return text + key.uppercased()
    }

    // MARK: Windows and tabs

    private func window(for workspace: BrowserWorkspace, isPrivate: Bool) -> ExtensionWindow {
        let key = ExtensionWindow.key(workspace, isPrivate)
        if let window = windows[key] { return window }
        let window = ExtensionWindow(workspace: workspace, isPrivate: isPrivate, host: self)
        windows[key] = window
        controller.didOpenWindow(window)
        return window
    }

    func pageOpened(_ page: BrowserSession, in workspace: BrowserWorkspace) {
        // Only a page made with the controller is a tab: one made before
        // it (or a Private Page without it) runs nothing.
        guard page.webView.configuration.webExtensionController === controller else { return }
        let isPrivate = BrowserExtensions.isPrivate(page.webView.configuration.websiteDataStore)
        let window = window(for: workspace, isPrivate: isPrivate)
        let tab = ExtensionTab(page: page, window: window)
        tabs[ObjectIdentifier(page)] = tab
        controller.didOpenTab(tab)
        tabObservers[ObjectIdentifier(page)] = page.$url.combineLatest(page.$title, page.$isLoading).dropFirst()
            .receive(on: DispatchQueue.main)
            .sink { [weak self, weak tab] _, _, loading in
                guard let self, let tab else { return }
                self.controller.didChangeTabProperties([.URL, .title, .loading], for: tab)
                if !loading { self.owner.actionsChanged.send() }
            }
        if workspace.active === page { activeChanged(in: workspace) }
    }

    func pageClosed(_ page: BrowserSession, in workspace: BrowserWorkspace) {
        guard let tab = tabs.removeValue(forKey: ObjectIdentifier(page)) else { return }
        tabObservers[ObjectIdentifier(page)] = nil
        let window = tab.window
        let empty = window.map { window in !tabs.values.contains { $0.window === window } } ?? false
        controller.didCloseTab(tab, windowIsClosing: empty)
        if empty, let window {
            windows[ExtensionWindow.key(workspace, window.isPrivate)] = nil
            controller.didCloseWindow(window)
            if focused === window { focused = nil }
        }
    }

    private var lastActive: [ObjectIdentifier: ExtensionTab] = [:]

    func activeChanged(in workspace: BrowserWorkspace) {
        guard let page = workspace.active, let tab = tabs[ObjectIdentifier(page)] else { return }
        let key = ObjectIdentifier(workspace)
        guard lastActive[key] !== tab else { return }
        let previous = lastActive[key]
        lastActive[key] = tab
        controller.didActivateTab(tab, previousActiveTab: previous)
    }

    func focus(_ workspace: BrowserWorkspace) {
        guard let window = windows[ExtensionWindow.key(workspace, false)] ?? windows[ExtensionWindow.key(workspace, true)] else { return }
        focused = window
        controller.didFocusWindow(window)
    }

    func diagnostics(_ id: String) -> String {
        guard let context = contexts[id] else { return "not loaded: \(problems[id] ?? "-")" }
        return "loaded \(context.isLoaded), errors \(context.errors.map(\.localizedDescription)), problem \(problems[id] ?? "-")"
    }

    func tab(for page: BrowserSession) -> ExtensionTab? { tabs[ObjectIdentifier(page)] }

    // MARK: Actions and commands

    func actions(for page: BrowserSession?) -> [BrowserExtensions.Action] {
        let tab = page.flatMap { tabs[ObjectIdentifier($0)] }
        return owner.entries.compactMap { entry -> BrowserExtensions.Action? in
            guard entry.running, let context = contexts[entry.id], let action = context.action(for: tab) else { return nil }
            var needs = false
            if let url = page?.url, let manifest = entry.manifest {
                needs = BrowserExtensionSites.access(entry.record, requested: manifest.sites, url: url) == .ask
            }
            return BrowserExtensions.Action(
                id: entry.id, label: action.label, badge: action.badgeText, enabled: action.isEnabled,
                icon: action.icon(for: CGSize(width: 16, height: 16)), needsAccess: needs, hasPopup: action.presentsPopup)
        }
    }

    func performAction(_ id: String, page: BrowserSession, anchor: NSView?) {
        guard let context = contexts[id], let tab = tabs[ObjectIdentifier(page)] else {
            return owner.trace("action \(id): no \(contexts[id] == nil ? "context" : "tab")")
        }
        owner.trace("action \(id): performed, popup \(context.action(for: tab)?.presentsPopup == true)")
        pendingAnchor = anchor
        context.performAction(for: tab)
    }

    private weak var pendingAnchor: NSView?

    func performCommand(for event: NSEvent) -> Bool {
        for context in contexts.values where context.command(for: event) != nil {
            return context.performCommand(for: event)
        }
        return false
    }

    func openOptions(_ id: String) {
        guard let context = contexts[id], let url = context.optionsPageURL, let workspace = owner.focusedWorkspace ?? anyWorkspace else { return }
        workspace.newPage(url, configuration: context.webViewConfiguration)
    }

    private var anyWorkspace: BrowserWorkspace? { windows.values.compactMap(\.workspace).first }

    // MARK: The delegate

    func webExtensionController(_ controller: WKWebExtensionController, openWindowsFor extensionContext: WKWebExtensionContext)
        -> [any WKWebExtensionWindow]
    {
        let all = Array(windows.values).filter { !$0.isPrivate || extensionContext.hasAccessToPrivateData }
        guard let focused, let index = all.firstIndex(where: { $0 === focused }) else { return all }
        var ordered = all
        ordered.insert(ordered.remove(at: index), at: 0)
        return ordered
    }

    func webExtensionController(_ controller: WKWebExtensionController, focusedWindowFor extensionContext: WKWebExtensionContext)
        -> (any WKWebExtensionWindow)?
    {
        guard let focused, !focused.isPrivate || extensionContext.hasAccessToPrivateData else { return nil }
        return focused
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, openNewTabUsing configuration: WKWebExtension.TabConfiguration,
        for extensionContext: WKWebExtensionContext, completionHandler: @escaping ((any WKWebExtensionTab)?, (any Error)?) -> Void
    ) {
        let target = (configuration.window as? ExtensionWindow)?.workspace ?? owner.focusedWorkspace ?? anyWorkspace
        guard let workspace = target else { return completionHandler(nil, BrowserExtensionHostError.noBrowser) }
        let page = workspace.newPage(configuration.url, select: configuration.shouldBeActive)
        completionHandler(tabs[ObjectIdentifier(page)], nil)
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, openNewWindowUsing configuration: WKWebExtension.WindowConfiguration,
        for extensionContext: WKWebExtensionContext, completionHandler: @escaping ((any WKWebExtensionWindow)?, (any Error)?) -> Void
    ) {
        // A browser is a terminal tab's: its "new window" is new pages in
        // the one showing.
        guard let workspace = owner.focusedWorkspace ?? anyWorkspace else { return completionHandler(nil, BrowserExtensionHostError.noBrowser) }
        var first: BrowserSession?
        for url in configuration.tabURLs {
            let page = workspace.newPage(url, select: first == nil)
            first = first ?? page
        }
        completionHandler(windows[ExtensionWindow.key(workspace, false)], nil)
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, openOptionsPageFor extensionContext: WKWebExtensionContext,
        completionHandler: @escaping ((any Error)?) -> Void
    ) {
        if let id = contexts.first(where: { $0.value === extensionContext })?.key { openOptions(id) }
        completionHandler(nil)
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, promptForPermissions permissions: Set<WKWebExtension.Permission>,
        in tab: (any WKWebExtensionTab)?, for extensionContext: WKWebExtensionContext,
        completionHandler: @escaping (Set<WKWebExtension.Permission>, Date?) -> Void
    ) {
        guard let id = id(of: extensionContext), let record = owner.store.record(id) else { return completionHandler([], nil) }
        let asked = permissions.filter { $0 != .nativeMessaging }
        guard !asked.isEmpty else { return completionHandler([], nil) }
        Task { @MainActor in
            let choice = await owner.asker(.permissions(extension: id, name: record.name, permissions: asked.map(\.rawValue).sorted()))
            guard choice != .deny, var now = owner.store.record(id) else { return completionHandler([], nil) }
            now.permissions = Array(Set(now.permissions).union(asked.map(\.rawValue))).sorted()
            owner.store.update(now)
            owner.refreshEntries()
            completionHandler(asked, nil)
        }
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, promptForPermissionToAccess urls: Set<URL>, in tab: (any WKWebExtensionTab)?,
        for extensionContext: WKWebExtensionContext, completionHandler: @escaping (Set<URL>, Date?) -> Void
    ) {
        Task { @MainActor in
            let granted = await askSites(Array(urls), context: extensionContext)
            completionHandler(Set(granted), nil)
        }
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, promptForPermissionMatchPatterns matchPatterns: Set<WKWebExtension.MatchPattern>,
        in tab: (any WKWebExtensionTab)?, for extensionContext: WKWebExtensionContext,
        completionHandler: @escaping (Set<WKWebExtension.MatchPattern>, Date?) -> Void
    ) {
        // Asked a site at a time, from what the page showing is: a pattern
        // for every site is only ever granted from the list.
        let url = (tab as? ExtensionTab)?.page?.url
        Task { @MainActor in
            guard let url, matchPatterns.contains(where: { $0.matches(url) }) else { return completionHandler([], nil) }
            let granted = await askSites([url], context: extensionContext)
            completionHandler(granted.isEmpty ? [] : Set(matchPatterns.filter { $0.matches(url) && !$0.matchesAllHosts }), nil)
        }
    }

    private func askSites(_ urls: [URL], context: WKWebExtensionContext) async -> [URL] {
        guard let id = id(of: context) else { return [] }
        var granted: [URL] = []
        for url in urls where BrowserExtensionSites.pattern(for: url) != nil {
            guard let record = owner.store.record(id) else { break }
            if let site = BrowserExtensionSites.site(of: url), record.denied.contains(site) { continue }
            let choice = await owner.asker(.site(extension: id, name: record.name, url: url))
            owner.answer(id, choice, for: url)
            if choice != .deny { granted.append(url) }
        }
        return granted
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, didUpdate action: WKWebExtension.Action, forExtensionContext context: WKWebExtensionContext
    ) {
        owner.actionsChanged.send()
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, presentActionPopup action: WKWebExtension.Action, for context: WKWebExtensionContext,
        completionHandler: @escaping ((any Error)?) -> Void
    ) {
        guard let popover = action.popupPopover, let id = id(of: context),
            let anchor = pendingAnchor ?? owner.anchor(for: id), anchor.window != nil
        else {
            owner.trace("popup: nothing to show it from")
            return completionHandler(BrowserExtensionHostError.noBrowser)
        }
        owner.trace("popup: shown")
        popover.behavior = .transient
        // The window's appearance — the theme's —, not the system's.
        popover.appearance = anchor.effectiveAppearance
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        owner.popoverShown(popover, page: action.popupWebView)
        completionHandler(nil)
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, sendMessage message: Any, toApplicationWithIdentifier applicationIdentifier: String?,
        for extensionContext: WKWebExtensionContext, replyHandler: @escaping (Any?, (any Error)?) -> Void
    ) {
        replyHandler(nil, BrowserExtensionHostError.nativeMessaging)
    }

    func webExtensionController(
        _ controller: WKWebExtensionController, connectUsing port: WKWebExtension.MessagePort, for extensionContext: WKWebExtensionContext,
        completionHandler: @escaping ((any Error)?) -> Void
    ) {
        completionHandler(BrowserExtensionHostError.nativeMessaging)
    }

    private func id(of context: WKWebExtensionContext) -> String? { contexts.first { $0.value === context }?.key }
}

enum BrowserExtensionHostError: LocalizedError {
    case noBrowser, nativeMessaging, refused

    var errorDescription: String? {
        switch self {
        case .noBrowser: "No browser is showing."
        case .nativeMessaging: "Overterm doesn't connect extensions to other apps (native messaging)."
        case .refused: "Not something an extension can do here."
        }
    }
}

/// A browser workspace, as an extension sees a window. A Private Page's
/// pages are a window of their own, private.
@MainActor
final class ExtensionWindow: NSObject, WKWebExtensionWindow {
    weak var workspace: BrowserWorkspace?
    let isPrivate: Bool
    private weak var host: BrowserExtensionHost?

    init(workspace: BrowserWorkspace, isPrivate: Bool, host: BrowserExtensionHost) {
        self.workspace = workspace
        self.isPrivate = isPrivate
        self.host = host
    }

    static func key(_ workspace: BrowserWorkspace, _ isPrivate: Bool) -> ObjectIdentifier {
        // Two keys a workspace: its own, and its Private Pages' (the
        // workspace's changed publisher is an object of its own).
        isPrivate ? ObjectIdentifier(workspace.changed) : ObjectIdentifier(workspace)
    }

    private var pages: [BrowserSession] {
        (workspace?.pages ?? []).filter { host?.tab(for: $0)?.window === self }
    }

    func tabs(for context: WKWebExtensionContext) -> [any WKWebExtensionTab] { pages.compactMap { host?.tab(for: $0) } }

    func activeTab(for context: WKWebExtensionContext) -> (any WKWebExtensionTab)? {
        guard let active = workspace?.active, pages.contains(where: { $0 === active }) else { return nil }
        return host?.tab(for: active)
    }

    func windowType(for context: WKWebExtensionContext) -> WKWebExtension.WindowType { .normal }
    func windowState(for context: WKWebExtensionContext) -> WKWebExtension.WindowState { .normal }
    func isPrivate(for context: WKWebExtensionContext) -> Bool { isPrivate }

    func frame(for context: WKWebExtensionContext) -> CGRect {
        pages.first { $0.webView.window != nil }?.webView.window?.frame ?? .null
    }

    func screenFrame(for context: WKWebExtensionContext) -> CGRect { NSScreen.main?.frame ?? .zero }

    func focus(for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) { completionHandler(nil) }

    func close(for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        // Its terminal tab's: closed by the person, never by an extension.
        completionHandler(BrowserExtensionHostError.refused)
    }
}

/// A page, as an extension sees a tab.
@MainActor
final class ExtensionTab: NSObject, WKWebExtensionTab {
    weak var page: BrowserSession?
    weak var window: ExtensionWindow?

    init(page: BrowserSession, window: ExtensionWindow) {
        self.page = page
        self.window = window
    }

    func window(for context: WKWebExtensionContext) -> (any WKWebExtensionWindow)? { window }

    func indexInWindow(for context: WKWebExtensionContext) -> Int {
        guard let page, let pages = window?.workspace?.pages else { return NSNotFound }
        return pages.firstIndex { $0 === page } ?? NSNotFound
    }

    func webView(for context: WKWebExtensionContext) -> WKWebView? { page?.webView }
    func title(for context: WKWebExtensionContext) -> String? { page?.title }
    func url(for context: WKWebExtensionContext) -> URL? { page?.webView.url ?? page?.url }
    func isLoadingComplete(for context: WKWebExtensionContext) -> Bool { !(page?.isLoading ?? false) }
    func isSelected(for context: WKWebExtensionContext) -> Bool { page != nil && window?.workspace?.active === page }
    func size(for context: WKWebExtensionContext) -> CGSize { page?.webView.frame.size ?? .zero }
    func shouldGrantPermissionsOnUserGesture(for context: WKWebExtensionContext) -> Bool { true }

    func activate(for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        if let page, let workspace = window?.workspace, let index = workspace.pages.firstIndex(where: { $0 === page }) {
            workspace.select(index)
        }
        completionHandler(nil)
    }

    func loadURL(_ url: URL, for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        page?.load(url)
        completionHandler(nil)
    }

    func reload(fromOrigin: Bool, for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        page?.reload()
        completionHandler(nil)
    }

    func goBack(for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        page?.goBack()
        completionHandler(nil)
    }

    func goForward(for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        page?.goForward()
        completionHandler(nil)
    }

    func close(for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
        if let page, let workspace = window?.workspace, let index = workspace.pages.firstIndex(where: { $0 === page }) {
            workspace.close(index)
        }
        completionHandler(nil)
    }
}
