import AppKit
import Combine
import GhosttyKit

/// Where a pick from the history goes: the terminal pane that had the
/// keyboard when Overterm was in front — through its own paste, bracketed
/// and asked about as any paste is — or the app that was in front.
package enum ClipboardPasteTarget {
    case terminal(TerminalView)
    /// Overterm itself, but no terminal pane: its editor, a field — the
    /// window that had the keyboard, pasted into through the responder
    /// chain, never a posted key.
    case overterm(NSWindow?)
    case app(NSRunningApplication?)
}

/// How a pick is pasted. The app's: the pane's own paste, or a paste key
/// posted to the app in front (Accessibility granted). An isolated run's
/// records what it would post and posts nothing (CLAUDE.md: never a
/// synthetic key in a test).
@MainActor
package struct ClipboardPaster {
    package var terminal: @MainActor (TerminalView) -> Void
    package var app: @MainActor (NSRunningApplication?) -> Void
    package var overterm: @MainActor (NSWindow?) -> Void = { ClipboardPaster.pasteIntoOverterm($0) }

    package init(terminal: @escaping @MainActor (TerminalView) -> Void, app: @escaping @MainActor (NSRunningApplication?) -> Void) {
        self.terminal = terminal
        self.app = app
    }

    /// The pane's own paste: what ⌘V does in it, with its paste protection.
    package static func pasteInto(_ pane: TerminalView) {
        pane.window?.makeKeyAndOrderFront(nil)
        pane.window?.makeFirstResponder(pane)
        pane.paste(nil)
    }

    /// Overterm's own window: its key view's Paste, as Edit ▸ Paste sends it.
    package static func pasteIntoOverterm(_ window: NSWindow?) {
        window?.makeKeyAndOrderFront(nil)
        NSApp.sendAction(#selector(NSText.paste(_:)), to: nil, from: nil)
    }

    package static let system = ClipboardPaster(
        terminal: { pasteInto($0) },
        app: { app in
            app?.activate()
            postPasteKey(after: 0.1)
        })

    /// The paste key, posted once the app in front has the keyboard again.
    /// Made outside the main actor: the queue calls it.
    nonisolated private static func postPasteKey(after delay: Double) {
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
            let source = CGEventSource(stateID: .combinedSessionState)
            let key = CGKeyCode(9)  // kVK_ANSI_V
            let down = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: true)
            down?.flags = .maskCommand
            let up = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false)
            up?.flags = .maskCommand
            down?.post(tap: .cghidEventTap)
            up?.post(tap: .cghidEventTap)
        }
    }
}

/// A question the history asks — delete what it kept — or a notice it
/// gives once — its key is taken. An isolated run keeps them here for the
/// scenario to read and answer; the app shows them.
package struct ClipboardQuestion: Identifiable {
    package let id = UUID()
    package let title: String
    package let detail: String
    package let answer: @MainActor () -> Void
}

/// Overterm's clipboard history (Settings ▸ Clipboard), Signalbox's in
/// Overterm: off by default; on, the clipboard's change count is read a
/// few times a second on the main thread — nothing else is — and a change
/// is read, judged (`ClipboardCapture`) and kept (`ClipboardStore`) on a
/// queue of its own. Its key opens the panel over whatever app is in
/// front (`ClipboardPanelController`). Off, nothing is watched, no key is
/// taken and nothing is kept. Agents get no tool for it; its file is
/// readable by anything running as the user, an agent's shell included.
///
/// What it touches is injected: the pasteboard (an isolated run's is its
/// own, `GhosttyRuntime.pasteboard`), the key (`RecordedHotKey` in an
/// isolated run or a test), Accessibility, the paste and the questions.
@MainActor
package final class ClipboardHistory: ObservableObject {
    package static let shared = ClipboardHistory()

    @Published package private(set) var items: [ClipItem] = []
    @Published package var query = "" {
        didSet { if query != oldValue { reload() } }
    }
    @Published package private(set) var active = false
    @Published package private(set) var options = ClipboardOptions()
    @Published package private(set) var hotKeyState: HotKeyResult = .off
    /// Why the last copy wasn't kept, or that a pick was only copied.
    @Published package var note: String?
    /// A pick fell back to a copy: pasting it needs Accessibility.
    @Published package var needsAccessibility = false
    @Published package private(set) var images: [Int64: Data] = [:]
    @Published package private(set) var storedCount = 0
    /// Its file is there, on or off: Delete History… has something to delete.
    @Published package private(set) var historyExists = false
    /// An isolated run's questions and notices, unanswered.
    @Published package private(set) var questions: [ClipboardQuestion] = []
    /// What an isolated run's paste into another app would have posted to:
    /// the app's bundle identifier, one a paste.
    package private(set) var recordedAppPastes: [String] = []

    package var hotKeys: HotKeyRegistering
    package var accessibility: AccessibilityAccess
    package var paster: ClipboardPaster
    package var pasteboard: @MainActor () -> NSPasteboard?
    /// The app in front when a copy is made.
    package var frontApp: @MainActor () -> NSRunningApplication? = { NSWorkspace.shared.frontmostApplication }
    /// The terminal pane with the keyboard in Overterm's key window, if any (the shell's).
    package var focusedTerminal: @MainActor () -> TerminalView? = { nil }
    package var ask: @MainActor (WriteConfirmation, @escaping @MainActor () -> Void) -> Void
    package var tell: @MainActor (_ title: String, _ detail: String) -> Void
    package var openSettings: @MainActor () -> Void = {}
    package var panel: @MainActor () -> ClipboardPanelController? = { nil }
    package let storeURL: URL
    /// Whether it reads the pasteboard on a timer (a unit test calls `poll` itself).
    package var polls = true
    package static let pollInterval: TimeInterval = 0.4

    private let queue = DispatchQueue(label: "io.github.overcraft-hq.overterm.clipboard", qos: .utility)
    private let storage = StoreBox()
    private var timer: Timer?
    private var lastChange = 0
    /// The change count after a pick was put back on the clipboard: not a new copy.
    private var ownChange: Int?
    private var reloadToken = 0
    private var lastTrim: Date?
    private var offeredSecretsThisLaunch = false
    private var watching: AnyCancellable?
    private var pendingImage: (id: Int64, target: ClipboardPasteTarget, done: @MainActor () -> Void)?
    package private(set) var snippets: SnippetStore?

    package init(storeURL: URL = AppEnvironment.clipboardHistoryFile, isolated: Bool = AppEnvironment.isIsolated) {
        self.storeURL = storeURL
        hotKeys = isolated ? RecordedHotKey() as HotKeyRegistering : CarbonHotKey()
        accessibility = isolated ? AccessibilityAccess(isTrusted: { false }, request: {}) : .system
        paster = .system
        pasteboard = { GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) }
        ask = Self.askOnWindow
        tell = Self.tellOnWindow
        if isolated {
            paster = ClipboardPaster(terminal: { ClipboardPaster.pasteInto($0) }, app: { [weak self] app in self?.recordedAppPastes.append(app?.bundleIdentifier ?? "") })
            ask = { [weak self] question, then in
                self?.questions.append(ClipboardQuestion(title: question.title, detail: question.detail, answer: then))
            }
            tell = { [weak self] title, detail in self?.questions.append(ClipboardQuestion(title: title, detail: detail, answer: {})) }
        }
    }

    /// Follows Settings ▸ Clipboard from now on (the app delegate's, once).
    package func start(settings: Settings = .shared) {
        apply(ClipboardOptions(settings: settings))
        // After the change: `@Published` emits before it is made.
        watching = settings.objectWillChange.receive(on: RunLoop.main).sink { [weak self, weak settings] _ in
            guard let self, let settings else { return }
            MainActor.assumeIsolated { self.apply(ClipboardOptions(settings: settings)) }
        }
        refreshCount()
    }

    /// The settings as they are now: started, stopped, the key taken again,
    /// the limits applied — and a question when something kept may go.
    package func apply(_ new: ClipboardOptions) {
        let old = options
        guard new != old || new.enabled != active else { return }
        options = new
        if new.enabled {
            let starting = !active
            if starting { begin() }
            if starting || new.hotKey != old.hotKey { registerHotKey() }
            if !starting, new.maxItems != old.maxItems || new.retentionDays != old.retentionDays { trim() }
            if !starting, old.recordSecrets, !new.recordSecrets { offerToDeleteSecrets() }
        } else if active {
            end()
            offerToDeleteHistory()
        }
    }

    // MARK: On and off

    private func begin() {
        active = true
        let url = storeURL
        onQueue({ box in
            if box.store == nil { box.store = ClipboardStore(url: url) }
            return 0
        }) { _ in }
        // What is on the clipboard already is not a copy made now.
        lastChange = pasteboard()?.changeCount ?? 0
        if polls {
            timer = Timer.scheduledTimer(withTimeInterval: Self.pollInterval, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.poll() }
            }
            timer?.tolerance = 0.1
        }
        trim()
        // Secrets kept while recordSecrets was on — before a relaunch, or
        // by a settings.json changed while Overterm wasn't running — are
        // offered for deletion, once a launch.
        if !options.recordSecrets, !offeredSecretsThisLaunch {
            offeredSecretsThisLaunch = true
            offerToDeleteSecrets()
        }
    }

    private func end() {
        active = false
        timer?.invalidate()
        timer = nil
        hotKeys.unregister()
        hotKeyState = .off
        panel()?.hide()
        items = []
        images = [:]
        note = nil
        needsAccessibility = false
        snippets = nil
        reloadToken &+= 1
        onQueue({ box in
            box.store = nil
            return 0
        }) { [weak self] _ in self?.refreshCount() }
    }

    private func registerHotKey() {
        guard let combo = options.hotKey else {
            hotKeys.unregister()
            hotKeyState = .unusable
            return
        }
        let result = hotKeys.register(combo) { [weak self] in self?.panel()?.toggle() }
        hotKeyState = result
        if case .taken = result { sayTakenOnce(combo) }
    }

    /// The key asked for again when it wasn't taken — the other app may
    /// have let it go: as Settings ▸ Clipboard shows, and its Try Again.
    package func retryHotKey() {
        guard active else { return }
        switch hotKeyState {
        case .taken, .unusable: registerHotKey()
        case .off, .registered: break
        }
    }

    /// The key another app holds, said once a key: Settings says it for as long as it lasts.
    private func sayTakenOnce(_ combo: KeyCombo) {
        let said = "clipboard.hotKeyTakenSaid"
        guard AppEnvironment.defaults.string(forKey: said) != combo.text else { return }
        AppEnvironment.defaults.set(combo.text, forKey: said)
        tell(
            Self.takenTitle(combo),
            "Clipboard history is on, but its key does nothing: another app already has it — Raycast, Alfred and Signalbox take it by default. Pick another key in Settings ▸ Clipboard, or free it in that app."
        )
    }

    package static func takenTitle(_ combo: KeyCombo) -> String { "\(combo.display) is taken by another app" }

    // MARK: Watching

    /// One look at the clipboard: its change count, and only when that
    /// moved, its contents read and judged on the queue.
    package func poll() {
        guard active, let board = pasteboard() else { return }
        if Self.trimDue(last: lastTrim, now: Date()) { trim() }
        let count = board.changeCount
        guard count != lastChange else { return }
        lastChange = count
        guard count != ownChange else { return }
        let front = frontApp()
        let options = self.options
        // Its types and text read here, at once (cheap): read on the queue,
        // a later copy could be read under this one's app and types.
        let read = ClipboardReader.read(board, app: front?.bundleIdentifier ?? "", appName: front?.localizedName ?? "", options: options)
        // Changed while it was read: not one copy. The next look reads the new one.
        guard board.changeCount == count else {
            lastChange = -1
            return
        }
        onQueue({ box in
            let copy = ClipboardReader.converted(read)
            return ClipboardReader.keep(ClipboardCapture.decide(copy, options: options), copy: copy, options: options, in: box.store)
        }) { [weak self] said in
            guard let self, self.active else { return }
            switch said {
            case .kept: self.note = nil
            case .skipped(let note): if let note { self.note = note }
            case .unchanged: break
            }
            self.reload()
        }
    }

    // MARK: Reading

    package func reload() {
        guard active else { return }
        reloadToken &+= 1
        let token = reloadToken
        let query = self.query
        onQueue({ box in box.store?.recent(limit: 200, query: query) ?? [] }) { [weak self] fresh in
            guard let self, token == self.reloadToken else { return }
            self.items = fresh
        }
    }

    /// How many items are kept — read from the file while the history is
    /// off too, so what was kept stays to be seen and deleted.
    package func refreshCount() {
        let url = storeURL
        onQueue({ box in
            if let store = box.store { return store.count() }
            guard FileManager.default.fileExists(atPath: url.path) else { return 0 }
            return ClipboardStore(url: url).count()
        }) { [weak self] count in
            self?.storedCount = count
            self?.historyExists = FileManager.default.fileExists(atPath: url.path)
        }
    }

    /// An image item's PNG: nil the first time, then published once read.
    package func image(for item: ClipItem) -> Data? {
        if let data = images[item.id] { return data }
        let id = item.id
        onQueue({ box in box.store?.imageData(id) }) { [weak self] data in
            guard let self, let data else { return }
            if self.images.count > 20 { self.images.removeAll() }
            self.images[id] = data
        }
        return nil
    }

    /// The panel's snippets: Overterm's own store, read while the history is on.
    package func snippetStore() -> SnippetStore {
        if let snippets { return snippets }
        let store = SnippetStore()
        snippets = store
        return store
    }

    // MARK: An item's verbs

    package func togglePin(_ item: ClipItem) { change { $0.setPinned(item.id, !item.pinned) } }

    package func delete(_ item: ClipItem) {
        images[item.id] = nil
        change { $0.delete(item.id) }
    }

    /// What isn't pinned, asked first.
    package func clearUnpinned() {
        ask(
            WriteConfirmation(
                title: "Clear the clipboard history?", detail: "Every item that isn't pinned is deleted. Pinned ones stay.", button: "Clear History",
                destroys: true), { [weak self] in self?.change { $0.clearUnpinned() } })
    }

    private func change(_ body: @escaping @Sendable (ClipboardStore) -> Void) {
        onQueue({ box in
            if let store = box.store { body(store) }
            return 0
        }) { [weak self] _ in
            self?.reload()
            self?.refreshCount()
        }
    }

    /// The limits applied now: when it starts, when they change, as the
    /// panel opens, and once a day at a look — an item past its days goes
    /// even when nothing new is copied.
    package func trim(now: Date = Date()) {
        lastTrim = now
        let options = self.options
        change { $0.enforceLimits(maxItems: options.maxItems, retentionDays: options.retentionDays, now: now) }
    }

    package static let trimEvery: TimeInterval = 86_400

    /// Whether a day has passed since the limits were last applied.
    package static func trimDue(last: Date?, now: Date) -> Bool {
        guard let last else { return true }
        return now.timeIntervalSince(last) >= trimEvery || now < last
    }

    // MARK: Questions

    /// Turned off: what was kept is offered for deletion (pinned items too).
    private func offerToDeleteHistory() {
        guard FileManager.default.fileExists(atPath: storeURL.path) else { return }
        ask(
            WriteConfirmation(
                title: "Delete the clipboard history?",
                detail:
                    "Overterm has stopped watching the clipboard. What it kept — pinned items too — stays in its file in Overterm's folder until you delete it, now or later with Delete History… in Settings ▸ Clipboard.",
                button: "Delete History", cancel: "Keep It", destroys: true), { [weak self] in self?.deleteHistory() })
    }

    /// Copies that look secret no longer kept: those kept are offered for deletion.
    private func offerToDeleteSecrets() {
        onQueue({ box in box.store?.count(secretOnly: true) ?? 0 }) { [weak self] count in
            guard let self, count > 0 else { return }
            self.ask(
                WriteConfirmation(
                    title: count == 1 ? "Delete the copy kept that looks like a password or a token?" : "Delete the \(count) copies kept that look like passwords or tokens?",
                    detail: "From now on such copies aren't kept. Those kept already — pinned ones too — stay in the history until deleted.",
                    button: "Delete Them", cancel: "Keep Them", destroys: true), { [weak self] in self?.change { _ = $0.deleteSecrets() } })
        }
    }

    /// The file and its journal gone; a fresh one is made if the history is on.
    package func deleteHistory() {
        let url = storeURL
        let reopen = active
        items = []
        images = [:]
        onQueue({ box in
            box.store = nil
            for suffix in ["", "-journal", "-wal", "-shm"] { try? FileManager.default.removeItem(atPath: url.path + suffix) }
            if reopen { box.store = ClipboardStore(url: url) }
            return 0
        }) { [weak self] _ in
            self?.reload()
            self?.refreshCount()
        }
    }

    /// An isolated run's question answered: `yes` runs what it offered.
    package func answer(_ question: ClipboardQuestion, yes: Bool) {
        questions.removeAll { $0.id == question.id }
        if yes { question.answer() }
    }

    private static func askOnWindow(_ question: WriteConfirmation, _ then: @escaping @MainActor () -> Void) {
        if let window = NSApp.keyWindow ?? NSApp.mainWindow ?? NSApp.windows.first(where: { $0.isVisible && !($0 is NSPanel) }) {
            question.present(on: window) { _ in then() }
        } else if question.alert().0.runModal() == .alertFirstButtonReturn {
            then()
        }
    }

    private static func tellOnWindow(_ title: String, _ detail: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.addButton(withTitle: "Open Settings")
        alert.addButton(withTitle: "OK")
        let open: @MainActor (NSApplication.ModalResponse) -> Void = { response in
            if response == .alertFirstButtonReturn { ClipboardHistory.shared.openSettings() }
        }
        if let window = NSApp.keyWindow ?? NSApp.mainWindow {
            alert.beginSheetModal(for: window) { response in MainActor.assumeIsolated { open(response) } }
        } else {
            open(alert.runModal())
        }
    }

    // MARK: Pasting

    /// Where the panel's pick goes, decided as it opens: Overterm's focused
    /// pane when Overterm is in front, else the app in front.
    package func pasteTarget() -> ClipboardPasteTarget {
        let front = NSWorkspace.shared.frontmostApplication
        guard front == nil || Self.isOverterm(front) else { return .app(front) }
        if let pane = focusedTerminal() { return .terminal(pane) }
        return .overterm(NSApp.keyWindow.flatMap { $0 is NSPanel ? nil : $0 } ?? NSApp.mainWindow)
    }

    /// Whether `app` is this Overterm. A process the system hasn't registered
    /// as an app says -1 for its own pid, so it is asked both ways.
    package static func isOverterm(_ app: NSRunningApplication?) -> Bool {
        guard let app else { return false }
        return app.processIdentifier == ProcessInfo.processInfo.processIdentifier || app.isEqual(NSRunningApplication.current)
    }

    /// An item put back on the clipboard (a secret one with the concealed
    /// marks), then pasted where `target` says — or only copied, said, when
    /// pasting into another app needs Accessibility. `done` closes the panel.
    package func paste(_ item: ClipItem, into target: ClipboardPasteTarget, done: @escaping @MainActor () -> Void) {
        guard item.kind == .image else { return paste(text: item.text, secret: item.secret, into: target, done: done) }
        if let data = images[item.id] { return pasteImage(data, into: target, done: done) }
        let id = item.id
        // Kept here, not in the queue's block: a pane and a closure aren't Sendable.
        pendingImage = (id, target, done)
        onQueue({ box in box.store?.imageData(id) }) { [weak self] data in self?.imageRead(id, data) }
    }

    /// An image read for a paste: pasted, unless another pick came since.
    private func imageRead(_ id: Int64, _ data: Data?) {
        guard let pending = pendingImage, pending.id == id else { return }
        pendingImage = nil
        guard let data else { return }
        images[id] = data
        pasteImage(data, into: pending.target, done: pending.done)
    }

    package func paste(text: String, secret: Bool = false, into target: ClipboardPasteTarget, done: @escaping @MainActor () -> Void) {
        guard let board = pasteboard() else { return }
        PasteboardMarks.write(text, secret: secret, to: board)
        hand(board, to: target, done: done)
    }

    /// Only onto the clipboard (the panel's Copy).
    package func copy(_ item: ClipItem) {
        guard let board = pasteboard() else { return }
        if item.kind == .image {
            guard let data = images[item.id], let image = NSImage(data: data) else { return }
            board.clearContents()
            board.writeObjects([image])
        } else {
            PasteboardMarks.write(item.text, secret: item.secret, to: board)
        }
        ownChange = board.changeCount
    }

    private func pasteImage(_ data: Data, into target: ClipboardPasteTarget, done: @escaping @MainActor () -> Void) {
        guard let board = pasteboard(), let image = NSImage(data: data) else { return }
        board.clearContents()
        board.writeObjects([image])
        hand(board, to: target, done: done)
    }

    private func hand(_ board: NSPasteboard, to target: ClipboardPasteTarget, done: @escaping @MainActor () -> Void) {
        ownChange = board.changeCount
        switch target {
        case .terminal(let pane):
            done()
            paster.terminal(pane)
        case .overterm(let window):
            done()
            paster.overterm(window)
        case .app(let app) where Self.isOverterm(app):
            // Never a key posted to Overterm itself.
            done()
            paster.overterm(NSApp?.mainWindow)
        case .app(let app):
            guard accessibility.isTrusted() else {
                // Signalbox's way: copied, said in the panel, which stays.
                needsAccessibility = true
                note = Self.copiedNote
                return
            }
            needsAccessibility = false
            note = nil
            done()
            paster.app(app)
        }
    }

    package static let copiedNote = "Copied to the clipboard — paste it where you were. Pasting it for you needs Accessibility."

    /// Enable…: the system's question, then its settings — only when asked.
    package func requestAccessibility() { accessibility.request() }

    /// After Enable…, the next look finds it granted.
    package func refreshAccessibility() {
        if needsAccessibility, accessibility.isTrusted() {
            needsAccessibility = false
            if note == Self.copiedNote { note = nil }
        }
    }

    // MARK: The queue

    /// `work` on the history's queue with its store, then `done` with its
    /// answer on the main actor. Built outside the main actor: a block for
    /// a queue must not be inferred to be the main actor's (CLAUDE.md).
    private func onQueue<T: Sendable>(_ work: @escaping @Sendable (StoreBox) -> T, then done: @escaping @MainActor @Sendable (T) -> Void) {
        queue.async(execute: Self.block(storage, work, done))
    }

    nonisolated private static func block<T: Sendable>(
        _ storage: StoreBox, _ work: @escaping @Sendable (StoreBox) -> T, _ done: @escaping @MainActor @Sendable (T) -> Void
    ) -> @Sendable () -> Void {
        {
            let value = work(storage)
            DispatchQueue.main.async { MainActor.assumeIsolated { done(value) } }
        }
    }
}

/// The store, touched only on the history's queue.
private final class StoreBox: @unchecked Sendable {
    var store: ClipboardStore?
}


/// A copy read and kept, on the history's queue.
package enum ClipboardReader {
    package enum Said: Sendable, Equatable {
        case kept
        case unchanged
        case skipped(String?)
    }

    /// The pasteboard's types, and its text or image's bytes only when they
    /// may be kept: an excluded app's copy and a marked one are never read.
    /// On the main thread, as the copy is made; a TIFF is made PNG later,
    /// on the queue (`converted`).
    package static func read(_ board: NSPasteboard, app: String, appName: String, options: ClipboardOptions) -> ClipboardSnapshot {
        var copy = ClipboardSnapshot(types: Set((board.types ?? []).map(\.rawValue)), app: app, appName: appName)
        if copy.types.contains(PasteboardMarks.overtermSecret) { return copy }
        if !app.isEmpty, options.excludedApps.contains(app) { return copy }
        if PasteboardMarks.isPrivate(copy.types), !options.recordSecrets { return copy }
        copy.text = board.string(forType: .string)
        if (copy.text ?? "").isEmpty {
            copy.text = nil
            if let png = board.data(forType: .png) {
                copy.image = png
            } else if let tiff = board.data(forType: .tiff) {
                copy.image = tiff
                copy.imageIsTIFF = true
            }
        }
        return copy
    }

    /// A TIFF's bytes as PNG — what the history keeps; off the main thread.
    nonisolated package static func converted(_ copy: ClipboardSnapshot) -> ClipboardSnapshot {
        guard copy.imageIsTIFF, let tiff = copy.image else { return copy }
        var png = copy
        png.image = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
        png.imageIsTIFF = false
        return png
    }

    nonisolated package static func keep(_ capture: ClipboardCapture, copy: ClipboardSnapshot, options: ClipboardOptions, in store: ClipboardStore?, now: Date = Date())
        -> Said
    {
        guard let store else { return .unchanged }
        switch capture {
        case .skip(let note):
            return .skipped(note)
        case .text(let text, let kind, let secret):
            // The same text copied twice in a row is one item.
            if store.lastText() == text { return .unchanged }
            store.insertText(text, kind: kind, app: copy.app, appName: copy.appName, secret: secret, at: now)
        case .image(let png, let secret):
            store.insertImage(png, summary: imageSummary(png), app: copy.app, appName: copy.appName, secret: secret, at: now)
        }
        store.enforceLimits(maxItems: options.maxItems, retentionDays: options.retentionDays, now: now)
        return .kept
    }

    /// "Image · 1440×900 · 312 KB".
    nonisolated package static func imageSummary(_ png: Data) -> String {
        let size = NSBitmapImageRep(data: png).map { "\($0.pixelsWide)×\($0.pixelsHigh) · " } ?? ""
        return "Image · \(size)\(ClipboardFormat.bytes(png.count))"
    }
}
