import AppKit
import Combine
import CryptoKit
import WebKit

/// Web extensions in the browser's pages (Stage 10): the person's list,
/// what each may do, and the host WebKit runs them in. Everything here
/// that touches WebKit's extension classes is behind macOS 15.4
/// (`BrowserExtensionHost`); below that the list says why it is empty and
/// no page carries a controller.
///
/// An extension is the person's, never an agent's: nothing in the MCP
/// bridge lists, adds, turns on or grants one, and the list's file is
/// sealed in the keychain (`BrowserExtensionSeal`) so a record written
/// from outside is held off until the person turns it on here.
@MainActor
package final class BrowserExtensions: ObservableObject {
    package static let shared = BrowserExtensions()

    /// One row of Settings ▸ Browser ▸ Extensions.
    package struct Entry: Identifiable, Equatable {
        package var record: BrowserExtensionRecord
        package var manifest: BrowserExtensionManifest?
        /// Why it isn't running: its folder, its manifest, WebKit's errors.
        package var problem: String?
        /// Changed outside Overterm: off until turned on again here.
        package var held: Bool
        /// API permissions its manifest asks for that it wasn't turned on with.
        package var newPermissions: [String]
        /// Its keyboard commands, as "⌥⇧8 — Mark the page again".
        package var commands: [String]
        package var id: String { record.id }
        package var running: Bool { record.enabled && !held && problem == nil }
    }

    /// A question for the person: an extension wants a site, or an API
    /// permission it asked for at run time.
    package enum Question: Equatable {
        case site(extension: String, name: String, url: URL)
        case permissions(extension: String, name: String, permissions: [String])
    }

    @Published package private(set) var entries: [Entry] = []
    /// Something an extension's toolbar button shows changed: the bars redraw.
    package let actionsChanged = PassthroughSubject<Void, Never>()

    package let store: BrowserExtensionStore
    /// Who answers a question: a sheet for the person; a scenario's
    /// recorder in an isolated run.
    package var asker: (Question) async -> BrowserSiteChoice = { question in await BrowserExtensions.askPerson(question) }

    /// The host, made at the first page that needs it (macOS 15.4+).
    private var hostObject: AnyObject?
    /// Extensions added this session and not loaded yet: their first load
    /// waits out the controller's first seconds, so onInstalled fires.
    var justAdded: Set<String> = []
    /// The workspace the browser column of the key window shows: the
    /// extensions' focused window.
    package private(set) weak var focusedWorkspace: BrowserWorkspace?
    /// The toolbar bars, each showing one workspace.
    private var bars: [WeakBar] = []

    package init(store: BrowserExtensionStore? = nil) {
        self.store =
            store
            ?? BrowserExtensionStore(
                file: BrowserExtensionStore.defaultFile, seal: AppEnvironment.isIsolated ? MemoryExtensionSeal() : KeychainExtensionSeal())
        refreshEntries()
        // Turned off in Settings (or the browser itself): every extension
        // unloaded at once; turned on again, loaded.
        settingsWatch = Settings.shared.changes
            .filter { $0.contains("browser.extensions") || $0.contains("browser.enabled") }
            .sink { [weak self] _ in Task { @MainActor in await self?.settingChanged() } }
    }

    private var settingsWatch: AnyCancellable?

    private func settingChanged() async {
        let made = hostObject != nil
        if !isOn, made {
            await restartHost()
        } else if isOn, !made, !store.records.isEmpty {
            await restartHost()
        }
    }

    /// WebKit's extension host is public from macOS 15.4.
    package nonisolated static var isAvailable: Bool {
        if #available(macOS 15.4, *) { return true }
        return false
    }

    /// Whether pages run extensions at all: available, the browser and
    /// `browser.extensions` on.
    package var isOn: Bool { Self.isAvailable && Settings.shared.browserEnabled && Settings.shared.bool("browser.extensions") }

    // MARK: Pages

    /// Called while a page's configuration is made, before its web view:
    /// the controller goes on it when an extension is in the list (with
    /// none, no page carries one — a page could tell). A Private Page gets
    /// it only when an extension allowed there runs.
    package func attach(to configuration: WKWebViewConfiguration, isPrivate: Bool) {
        guard isOn, !store.records.isEmpty else { return }
        if isPrivate, !store.running.contains(where: \.inPrivatePages) { return }
        if #available(macOS 15.4, *) { configuration.webExtensionController = host?.controller }
    }

    /// Whether a page's store is a Private Page's: in memory, and neither
    /// the shared store nor a checkout's.
    package static func isPrivate(_ store: WKWebsiteDataStore) -> Bool {
        !store.isPersistent && store !== BrowserDataStores.shared && BrowserDataStores.checkout(of: store) == nil
    }

    /// An extension's own page (`webkit-extension:`), in a page whose
    /// configuration carries the controller: loaded there, not handed to the system.
    package static func isExtensionPage(_ url: URL, in webView: WKWebView) -> Bool {
        guard url.scheme?.lowercased() == "webkit-extension" else { return false }
        if #available(macOS 15.4, *) { return webView.configuration.webExtensionController != nil }
        return false
    }

    package func pageOpened(_ page: BrowserSession, in workspace: BrowserWorkspace) {
        if #available(macOS 15.4, *) { hostIfMade?.pageOpened(page, in: workspace) }
    }

    package func pageClosed(_ page: BrowserSession, in workspace: BrowserWorkspace) {
        if #available(macOS 15.4, *) { hostIfMade?.pageClosed(page, in: workspace) }
    }

    package func pageSelected(in workspace: BrowserWorkspace) {
        if #available(macOS 15.4, *) { hostIfMade?.activeChanged(in: workspace) }
        actionsChanged.send()
    }

    /// The browser column shows `workspace` (a window's, its key one's).
    package func shown(_ workspace: BrowserWorkspace?) {
        guard let workspace, workspace !== focusedWorkspace else { return }
        focusedWorkspace = workspace
        if #available(macOS 15.4, *) { hostIfMade?.focus(workspace) }
    }

    /// A key an extension's command is bound to, pressed in the browser.
    package func performCommand(for event: NSEvent) -> Bool {
        if #available(macOS 15.4, *) { return hostIfMade?.performCommand(for: event) ?? false }
        return false
    }

    // MARK: The toolbar

    /// One extension's button for the page showing.
    package struct Action: Equatable {
        package var id: String
        package var label: String
        package var badge: String
        package var enabled: Bool
        package var icon: NSImage?
        /// It asks for this page's site and nobody has answered.
        package var needsAccess: Bool
        package var hasPopup: Bool
    }

    package func actions(for page: BrowserSession?) -> [Action] {
        if #available(macOS 15.4, *) { return hostIfMade?.actions(for: page) ?? [] }
        return []
    }

    /// The button pressed: the site asked first when it needs one, then
    /// the extension's action — its popup from `anchor`, or its click.
    package func press(_ id: String, page: BrowserSession?, anchor: NSView?) async {
        guard let page, let record = store.record(id) else { return }
        if let url = page.url, let manifest = entries.first(where: { $0.id == id })?.manifest,
            BrowserExtensionSites.access(record, requested: manifest.sites, url: url) == .ask
        {
            let choice = await asker(.site(extension: id, name: record.name, url: url))
            answer(id, choice, for: url)
            // Refused: the press did nothing, as in Safari.
            if choice == .deny { return }
        }
        if #available(macOS 15.4, *) { host?.performAction(id, page: page, anchor: anchor) }
    }

    package func register(_ bar: BrowserExtensionBar) {
        bars.removeAll { $0.bar == nil || $0.bar === bar }
        bars.append(WeakBar(bar: bar))
    }

    /// Where an extension's popup shows: the button of the bar showing
    /// the focused workspace, else any bar's.
    package func anchor(for id: String) -> NSView? {
        let live = bars.compactMap(\.bar)
        let bar = live.first { $0.workspace === focusedWorkspace && $0.window != nil } ?? live.first { $0.window != nil }
        return bar?.button(for: id)
    }

    /// What the actions did, the last few: what a scenario says when one fails.
    package private(set) var traced: [String] = []
    func trace(_ line: String) {
        traced.append(line)
        if traced.count > 20 { traced.removeFirst() }
    }

    /// What WebKit says of an extension: its errors, whether its background runs.
    package func diagnostics(_ id: String) -> String {
        if #available(macOS 15.4, *), let host = hostIfMade { return host.diagnostics(id) }
        return "no host"
    }

    /// The popup a scenario reads: the last one shown.
    package private(set) var lastPopover: NSPopover?
    package private(set) weak var lastPopupPage: WKWebView?
    package func popoverShown(_ popover: NSPopover, page: WKWebView?) {
        lastPopover = popover
        lastPopupPage = page
    }

    // MARK: The list (Settings ▸ Browser ▸ Extensions)

    /// Adds the folder (or `.zip`) the person picked, and turns it on with
    /// what its manifest asks for when `turnOn` — the person's answer to
    /// the question the page asked. A `.zip` is opened into the support
    /// folder; a folder is loaded where it is, as Safari's are.
    @discardableResult
    package func add(_ picked: URL, turnOn: Bool) async -> Result<BrowserExtensionRecord, BrowserExtensionError> {
        guard Self.isAvailable else { return .failure(.unavailable) }
        let id = UUID().uuidString.lowercased()
        var folder = picked
        var archive: String?
        if picked.pathExtension.lowercased() == "zip" {
            let target = BrowserExtensionStore.folder.appendingPathComponent(id, isDirectory: true)
            switch await Self.unzip(picked, into: target) {
            case .failure(let error): return .failure(error)
            case .success(let opened): folder = opened
            }
            archive = picked.path
        }
        let manifest: BrowserExtensionManifest
        switch BrowserExtensionManifest.read(folder: folder) {
        case .failure(let error): return .failure(error)
        case .success(let read): manifest = read
        }
        if archive == nil, let same = store.records.first(where: { $0.path == folder.standardizedFileURL.path }) {
            return .failure(.alreadyAdded(same.name))
        }
        let record = BrowserExtensionRecord(
            id: id, path: folder.standardizedFileURL.path, archive: archive, name: manifest.name, enabled: turnOn,
            permissions: turnOn ? manifest.permissions : [])
        justAdded.insert(record.id)
        store.update(record)
        refreshEntries()
        if turnOn, #available(macOS 15.4, *) { await host?.load(record, fresh: true) }
        refreshEntries()
        actionsChanged.send()
        return .success(record)
    }

    /// On or off, as the person set it. On grants what its manifest asks
    /// for now (the list shows it) and ends a hold.
    package func setEnabled(_ id: String, _ on: Bool) async {
        guard var record = store.record(id) else { return }
        record.enabled = on
        if on, let manifest = BrowserExtensionManifest.read(folder: URL(fileURLWithPath: record.path)).success {
            record.permissions = manifest.permissions
        }
        if !on || store.held.contains(id) {
            // A held one's grants were never the person's: they start again.
            if store.held.contains(id) {
                record.grants = []
                record.denied = []
                record.inPrivatePages = false
            }
        }
        store.update(record)
        if #available(macOS 15.4, *) {
            host?.unload(id)
            if on { await host?.load(record, fresh: false) }
        }
        refreshEntries()
        actionsChanged.send()
    }

    package func setInPrivatePages(_ id: String, _ on: Bool) async {
        guard var record = store.record(id), !store.held.contains(id) else { return }
        record.inPrivatePages = on
        await reload(record)
    }

    /// The person's answer for a site (the toolbar's question, or the
    /// list's): kept, and given to WebKit at once.
    package func answer(_ id: String, _ choice: BrowserSiteChoice, for url: URL) {
        guard let record = store.record(id), !store.held.contains(id) else { return }
        let answered = BrowserExtensionSites.answering(BrowserExtensionSites.pruned(record), choice, for: url)
        store.update(answered)
        if #available(macOS 15.4, *) { hostIfMade?.applyGrants(answered) }
        refreshEntries()
        actionsChanged.send()
    }

    /// Every website, from the list only — never asked by a page.
    package func grantAllSites(_ id: String) {
        guard var record = store.record(id), !store.held.contains(id) else { return }
        record.grants.removeAll { $0.pattern == "<all_urls>" }
        record.grants.append(BrowserSiteGrant(pattern: "<all_urls>"))
        store.update(record)
        if #available(macOS 15.4, *) { hostIfMade?.applyGrants(record) }
        refreshEntries()
        actionsChanged.send()
    }

    /// A site's grant (or denial) taken back.
    package func revoke(_ id: String, pattern: String) {
        guard var record = store.record(id) else { return }
        record.grants.removeAll { $0.pattern == pattern }
        record.denied.removeAll { $0 == pattern }
        store.update(record)
        if #available(macOS 15.4, *) { hostIfMade?.applyGrants(record) }
        refreshEntries()
        actionsChanged.send()
    }

    /// Removed from the list: unloaded, its storage removed, a `.zip`'s
    /// opened copy deleted. The person's own folder is left alone.
    package func remove(_ id: String) async {
        guard let record = store.record(id) else { return }
        if #available(macOS 15.4, *) { await host?.removeData(id) }
        store.remove(id)
        if record.archive != nil {
            let copy = BrowserExtensionStore.folder.appendingPathComponent(id, isDirectory: true)
            if copy.standardizedFileURL.path == URL(fileURLWithPath: record.path).standardizedFileURL.path
                || URL(fileURLWithPath: record.path).standardizedFileURL.path.hasPrefix(copy.standardizedFileURL.path + "/")
            {
                try? FileManager.default.removeItem(at: copy)
            }
        }
        refreshEntries()
        actionsChanged.send()
    }

    /// Loaded again from its folder (after an edit to the extension).
    package func reloadFromDisk(_ id: String) async {
        guard let record = store.record(id) else { return }
        await reload(record)
    }

    /// Opens its options page in the browser showing.
    package func openOptions(_ id: String) {
        if #available(macOS 15.4, *) { hostIfMade?.openOptions(id) }
    }

    private func reload(_ record: BrowserExtensionRecord) async {
        store.update(record)
        if #available(macOS 15.4, *) {
            host?.unload(record.id)
            if record.enabled { await host?.load(record, fresh: false) }
        }
        refreshEntries()
        actionsChanged.send()
    }

    /// The host torn down and made again, as at launch: every extension in
    /// the list loaded from the store. Pages made before keep the old
    /// controller; new pages get the new one.
    package func restartHost() async {
        if #available(macOS 15.4, *) {
            (hostObject as? BrowserExtensionHost)?.tearDown()
            hostObject = nil
            _ = await startHost()
        }
        refreshEntries()
        actionsChanged.send()
    }

    package func refreshEntries() {
        var problems: [String: String] = [:]
        var commands: [String: [String]] = [:]
        if #available(macOS 15.4, *), let host = hostIfMade {
            problems = host.problems
            commands = host.commandLines
        }
        entries = store.records.map { record in
            let manifest = BrowserExtensionManifest.read(folder: URL(fileURLWithPath: record.path))
            let held = store.held.contains(record.id)
            let asked = manifest.success?.permissions ?? []
            return Entry(
                record: record, manifest: manifest.success, problem: manifest.failure?.errorDescription ?? problems[record.id], held: held,
                newPermissions: record.enabled ? asked.filter { !record.permissions.contains($0) } : [], commands: commands[record.id] ?? [])
        }
    }

    // MARK: The host

    @available(macOS 15.4, *)
    private var hostIfMade: BrowserExtensionHost? { hostObject as? BrowserExtensionHost }

    /// Made at first need; its extensions start loading at once.
    @available(macOS 15.4, *)
    private var host: BrowserExtensionHost? {
        if let made = hostIfMade { return made }
        guard isOn else { return nil }
        let made = BrowserExtensionHost(owner: self)
        hostObject = made
        Task { await made.loadAll() }
        return made
    }

    @available(macOS 15.4, *)
    private func startHost() async -> BrowserExtensionHost? {
        guard let made = host else { return nil }
        await made.loadAll()
        return made
    }

    /// The host's identifier: the same every launch for the user; an
    /// isolated run's its own.
    package nonisolated static func controllerIdentifier(namespace: String) -> UUID {
        var bytes = Array(SHA256.hash(data: Data("overterm.extensions\u{0}\(namespace)".utf8)).prefix(16))
        bytes[6] = (bytes[6] & 0x0F) | 0x50
        bytes[8] = (bytes[8] & 0x3F) | 0x80
        return UUID(
            uuid: (
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
            ))
    }

    // MARK: Asking

    /// The sheet a person answers: on the key window, else alone.
    private static func askPerson(_ question: Question) async -> BrowserSiteChoice {
        let alert = NSAlert()
        switch question {
        case .site(_, let name, let url):
            let site = url.host ?? url.absoluteString
            alert.messageText = "Allow “\(name)” on \(site)?"
            alert.informativeText =
                "It could read and change this site's pages, including what you see while signed in, in every browser of Overterm that shares this profile. You can take it back in Settings ▸ Browser ▸ Extensions."
            alert.addButton(withTitle: "Allow for One Day")
            alert.addButton(withTitle: "Always Allow on This Website")
            alert.addButton(withTitle: "Don't Allow")
        case .permissions(_, let name, let permissions):
            alert.messageText = "Allow “\(name)” to use \(permissions.joined(separator: ", "))?"
            alert.informativeText = "It asked while it ran. You can turn it off in Settings ▸ Browser ▸ Extensions."
            alert.addButton(withTitle: "Allow")
            alert.addButton(withTitle: "Don't Allow")
        }
        let response: NSApplication.ModalResponse
        if let window = NSApp.keyWindow ?? NSApp.mainWindow {
            response = await alert.beginSheetModal(for: window)
        } else {
            response = alert.runModal()
        }
        if case .permissions = question { return response == .alertFirstButtonReturn ? .always : .deny }
        switch response {
        case .alertFirstButtonReturn: return .oneDay
        case .alertSecondButtonReturn: return .always
        default: return .deny
        }
    }

    // MARK: A .zip

    /// `ditto -x -k` into `target`; the folder holding `manifest.json` —
    /// the top, or the one folder a zip often wraps it in.
    private static func unzip(_ zip: URL, into target: URL) async -> Result<URL, BrowserExtensionError> {
        try? FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
        let status: Int32 = await withCheckedContinuation { continuation in
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
            process.arguments = ["-x", "-k", zip.path, target.path]
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            process.terminationHandler = { continuation.resume(returning: $0.terminationStatus) }
            do { try process.run() } catch { continuation.resume(returning: -1) }
        }
        guard status == 0 else {
            try? FileManager.default.removeItem(at: target)
            return .failure(.unzip("ditto exited \(status)"))
        }
        if FileManager.default.fileExists(atPath: target.appendingPathComponent("manifest.json").path) { return .success(target) }
        let inside = (try? FileManager.default.contentsOfDirectory(at: target, includingPropertiesForKeys: [.isDirectoryKey])) ?? []
        let folders = inside.filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true && $0.lastPathComponent != "__MACOSX" }
        if folders.count == 1, FileManager.default.fileExists(atPath: folders[0].appendingPathComponent("manifest.json").path) {
            return .success(folders[0])
        }
        try? FileManager.default.removeItem(at: target)
        return .failure(.noManifest(zip.lastPathComponent))
    }

    private struct WeakBar {
        weak var bar: BrowserExtensionBar?
    }
}

extension Result {
    fileprivate var success: Success? { if case .success(let value) = self { value } else { nil } }
    fileprivate var failure: Failure? { if case .failure(let error) = self { error } else { nil } }
}

extension Settings {
    /// `browser.extensions`: web extensions run in the browser's pages.
    package var browserExtensions: Bool { browserEnabled && bool("browser.extensions") }
}
