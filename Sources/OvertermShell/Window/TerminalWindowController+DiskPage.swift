import AppKit
import SwiftUI

/// The Disk page (⌥⌘V; docs/design/disk/analysis.md, 6.5, 7.9), as the
/// window wires it — a page over the body like Activity's, read only while
/// it is the page on screen in a window that shows — and its changes, each
/// asked first on the shared sheet (`WriteConfirmation`), saying exactly
/// what is typed or what goes and how much: a cache's own command typed
/// into a new tab and left for Return (D-7), files to the Trash through
/// `DiskReclaim` (the never-list read again, identity compared, gated;
/// never `rm`), Docker's Clean Up through the Docker page and its engine's
/// guards, a worktree through the window's own Remove Worktree…. Nothing
/// here runs on its own.
extension TerminalWindowController {
    package func diskWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.disk)
        // Made the first time it opens.
        page.makeView = { [weak self] in
            guard let self, let theme = self.theme else { return nil }
            return NSHostingView(
                rootView: DiskPageView(
                    page: self.diskPage, theme: theme,
                    copy: { lines in
                        guard !lines.isEmpty else { return }
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(lines.joined(separator: "\n"), forType: .string)
                    },
                    focusList: { [weak self] in self?.focusPageList(.disk) }))
        }
        // The emitted value: `showingOverlay` isn't set yet.
        page.visibilityChanged = { [weak self] visible in self?.diskPage.visible = visible }
        page.closed = { [weak self] in self?.diskPage.close() }
        page.hasList = true
        page.press = { [weak self] characters in self?.diskPage.press(characters) ?? false }
        page.optionPress = { [weak self] characters in self?.diskPage.pressOption(characters) ?? false }
        page.selectedVerbs = { [weak self] in self?.diskPage.selectedVerbs() }
        page.paletteItems = { [weak self] in
            guard Settings.shared.diskEnabled else { return [] }
            return DiskPageModel.Section.allCases.map { section in
                PaletteItem(
                    id: "a.disk.\(section.rawValue)", group: .action, title: "Disk: \(section.title)", subtitle: Self.diskPaletteSubtitle(section), symbol: section.symbol,
                    command: section == .checkouts ? "disk.page" : nil
                ) { [weak self] _, _ in self?.showDiskPage(section) }
            }
        }
        page.occlusionChanged = { [weak self] in self?.updateActivityWindowVisible() }
        page.windowClosing = { [weak self] in self?.diskPage.close() }
        return page
    }

    /// The page declared and its actions wired; the Tab rung follows this
    /// window's selected tab.
    package func wireDiskPage() {
        declarePage(diskWorkspacePage())
        let disk = diskPage
        var actions = DiskPageActions()
        actions.trash = { [weak self] request, done in self?.diskTrash(request, done: done) }
        actions.delete = { [weak self] request, done in self?.diskDelete(request, done: done) }
        actions.live = { [weak self] paths, done in
            Task { @MainActor in done(await self?.diskLiveFacts(paths) ?? [:]) }
        }
        actions.type = { [weak self] entry, command, dryRun, frees, typed in self?.diskType(entry, command, dryRun: dryRun, frees: frees, typed: typed) }
        actions.checkouts = { [weak self] in self?.diskKnownCheckouts() ?? [] }
        actions.knownCheckouts = { done in Self.diskEveryCheckout(done) }
        actions.selectedCheckout = { [weak self] in self?.store.selected.flatMap { self?.diskCheckout(of: $0) } }
        actions.removeWorktree = { path in Self.diskRemoveWorktree(path) }
        actions.goToTab = { path in Self.diskGoToTab(in: path) }
        actions.showInFiles = { [weak self] path in self?.revealInFiles(URL(fileURLWithPath: path)) }
        actions.dockerCleanUp = { [weak self] in self?.diskDockerCleanUp() }
        actions.cleanSelected = { [weak self] plan, trash, typed, moved in self?.diskCleanSelected(plan, trash: trash, typed: typed, moved: moved) }
        actions.dockerEnabled = { Settings.shared.dockerEnabled }
        actions.wantDocker = { wanted in
            // The engine's `/system/df`, while Tools shows.
            if wanted {
                DockerModel.shared.want(.volumes)
            } else {
                DockerModel.shared.unwant(.volumes)
            }
        }
        actions.chooseFolder = { [weak self] then in self?.diskChooseFolder(then) }
        actions.beep = { NSSound.beep() }
        if AppEnvironment.isIsolated || AppEnvironment.isUnitTest {
            // Storage Settings and Disk Utility: recorded, never opened.
            actions.openExternal = { url in Self.diskOpened.append(url) }
        }
        disk.actions = actions
        // The emitted value: `diskUsage` isn't set yet.
        DockerModel.shared.$diskUsage
            .sink { [weak disk] usage in disk?.setDocker(Self.diskDockerSizes(usage)) }
            .store(in: &cancellables)
        // The Tab rung follows the selection: the emitted id.
        store.$selectedID
            .dropFirst()
            .sink { [weak self] id in
                guard let self, let tab = self.store.tabs.first(where: { $0.id == id }) else { return }
                self.diskPage.selectedCheckoutChanged(self.diskCheckout(of: tab))
            }
            .store(in: &cancellables)
        disk.$focusList
            .dropFirst()
            .sink { [weak self] _ in self?.focusPageList(.disk) }
            .store(in: &cancellables)
        DiskSpaceGuard.shared.start()
    }

    package nonisolated static func diskPaletteSubtitle(_ section: DiskPageModel.Section) -> String {
        switch section {
        case .checkouts: "Every checkout, by what removing it would free"
        case .tools: "The tools' caches and what cleans them"
        case .folders: "A folder ranked by size"
        case .volume: "The disk's figures, and where each comes from"
        case .agents: "The agents' transcripts and the worktrees they made"
        case .grew: "What grew since an earlier checkpoint, by checkout and class"
        }
    }

    /// What Storage Settings and Disk Utility opened in an isolated run.
    @MainActor package static var diskOpened: [URL] = []

    /// ⌥⌘V: the Disk page, or its settings with Disk off.
    @objc package func toggleDiskPage(_ sender: Any?) {
        guard Settings.shared.diskEnabled else { return openSettings(.disk, focus: "disk.enabled") }
        togglePage(.disk)
    }

    /// The page, shown (a link's, the rail's), on `section`.
    package func showDiskPage(_ section: DiskPageModel.Section? = nil) {
        guard Settings.shared.diskEnabled else { return openSettings(.disk, focus: "disk.enabled") }
        if let section { diskPage.section = section }
        if store.showingOverlay != .disk { togglePage(.disk) }
    }

    /// Show in Disk (6.12): Tab Info's, Activity's `4` and meters, the
    /// rail's low-disk dot — the page at the link's place.
    package func showInDisk(_ link: DiskLink) {
        guard Settings.shared.diskEnabled else { return openSettings(.disk, focus: "disk.enabled") }
        infoPopover?.close()
        showDiskPage()
        diskPage.show(link)
    }

    /// A `disk.` setting changed: off closes the page and stops its reading.
    package func diskSettingsChanged() {
        if !Settings.shared.diskEnabled { closeOverlay(.disk) }
        DiskSpaceGuard.shared.read()
    }

    /// Every checkout every window knows (Checkouts, 6.5): each window's
    /// tabs' checkouts and its repository's worktrees, with what the
    /// window says of them — tabs, tab groups, merged, the agent, what
    /// runs; a tab's checkout no window lists has its repository's
    /// worktrees asked of git, off the main thread, without the window's
    /// removal. `done` once.
    package static func diskEveryCheckout(_ done: @escaping @MainActor ([DiskKnownCheckout]) -> Void) {
        var known: [String: DiskKnownCheckout] = [:]
        var order: [String] = []
        var unlisted: [String] = []
        func add(_ checkout: DiskKnownCheckout) {
            if known[checkout.path] == nil { order.append(checkout.path) }
            known[checkout.path] = checkout
        }
        let controllers = ((NSApp as NSApplication?)?.windows ?? []).compactMap { $0.windowController as? TerminalWindowController }
        for controller in controllers {
            let worktrees = controller.worktrees
            guard let main = worktrees.main else { continue }
            let repository = FileTreeModel.realPath(main.path)
            for worktree in worktrees.worktrees where !worktree.isBare && !worktree.isPrunable {
                let path = FileTreeModel.realPath(worktree.path)
                var checkout = known[path] ?? DiskKnownCheckout(path: path, repository: repository, branch: worktree.branch, isMain: worktree.isMain)
                checkout.removable = !worktree.isMain
                checkout.merged = worktree.branch.flatMap { worktrees.merged[$0] }.map { "\($0)" }
                checkout.agent = checkout.agent ?? DiskKnownCheckout.agent(byPath: path)
                add(checkout)
            }
        }
        for controller in controllers {
            for tab in controller.store.liveTabs {
                guard let path = controller.diskCheckout(of: tab) else { continue }
                var checkout = known[path] ?? DiskKnownCheckout(path: path, repository: path, branch: nil, isMain: true)
                if known[path] == nil { unlisted.append(path) }
                checkout.tabs.append(tab.title)
                if let group = controller.store.group(of: tab)?.name, !checkout.tabGroups.contains(group) { checkout.tabGroups.append(group) }
                if let agent = tab.agent { checkout.agent = agent.name }
                if tab.activity.isWorking { checkout.running = true }
                add(checkout)
            }
        }
        guard !unlisted.isEmpty else { return done(order.compactMap { known[$0] }) }
        Task { @MainActor in
            for top in unlisted.prefix(16) {
                guard let listing = try? await Git.run(["worktree", "list", "--porcelain"], in: URL(fileURLWithPath: top), timeout: 5, outputLimit: 200_000) else {
                    continue
                }
                let listed = Worktree.parse(porcelain: listing).filter { !$0.isBare && !$0.isPrunable }
                let repository = listed.first(where: \.isMain).map { FileTreeModel.realPath($0.path) } ?? top
                for worktree in listed {
                    let path = FileTreeModel.realPath(worktree.path)
                    var checkout = known[path] ?? DiskKnownCheckout(path: path, repository: repository, branch: worktree.branch, isMain: worktree.isMain)
                    checkout.repository = repository
                    checkout.branch = checkout.branch ?? worktree.branch
                    checkout.isMain = worktree.isMain
                    checkout.agent = checkout.agent ?? DiskKnownCheckout.agent(byPath: path)
                    add(checkout)
                }
            }
            done(order.compactMap { known[$0] })
        }
    }

    /// Remove Worktree… for a Checkouts row: the window that lists it does
    /// its own removal — asked there, its tabs refused, never `--force`
    /// from here.
    package static func diskRemoveWorktree(_ path: String) {
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController,
                let worktree = controller.worktrees.worktrees.first(where: { !$0.isMain && DiskCensus.standard(FileTreeModel.realPath($0.path)) == DiskCensus.standard(path) })
            else { continue }
            window.makeKeyAndOrderFront(nil)
            controller.removeWorktree(worktree)
            return
        }
        NSSound.beep()
    }

    /// Go to Tab: the first tab in `path`, whichever window holds it.
    package static func diskGoToTab(in path: String) -> Bool {
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController,
                let tab = controller.store.tabs.first(where: { controller.diskCheckout(of: $0).map(DiskCensus.standard) == DiskCensus.standard(path) })
            else { continue }
            if controller.store.showingOverlay != nil { controller.hideOverlay(focus: false) }
            controller.reveal(tabID: tab.id)
            return true
        }
        return false
    }

    /// Docker's four rows from the engine's `/system/df`; nil when it
    /// hasn't answered. Pure.
    package nonisolated static func diskDockerSizes(_ usage: DockerDiskUsage?) -> [String: Int64]? {
        guard let usage else { return nil }
        let images = Int64(usage.LayersSize ?? (usage.Images ?? []).reduce(0) { $0 + max($1.Size, 0) })
        let build = Int64((usage.BuildCache ?? []).reduce(0) { $0 + max($1.Size, 0) })
        let containers = Int64((usage.Containers ?? []).reduce(0) { $0 + max($1.SizeRw ?? 0, 0) })
        let volumes = Int64((usage.Volumes ?? []).reduce(0) { $0 + max($1.UsageData?.Size ?? 0, 0) })
        return DiskCaches.dockerSizes(images: images, buildCache: build, containers: containers, volumes: volumes)
    }

    /// A tab's checkout, when its folder is in one: the repository's top
    /// (or the agent's, the attached one's), real path.
    package func diskCheckout(of tab: Tab) -> String? {
        if let source = tab.checkoutSource { return FileTreeModel.realPath(source.root) }
        guard let folder = tab.workingDirectory else { return nil }
        let root = FileTreeModel.treeRoot(for: folder)
        guard FileManager.default.fileExists(atPath: root.appendingPathComponent(".git").path) else { return nil }
        return FileTreeModel.realPath(root)
    }

    /// Every checkout this window knows: its tabs' and the worktrees of
    /// the repository shown — what Move to Trash never takes whole, and
    /// where a scan's history may be kept (D-14).
    package func diskKnownCheckouts() -> [String] {
        var known = store.tabs.compactMap(diskCheckout(of:))
        known += worktrees.worktrees.filter { !$0.isBare }.map { FileTreeModel.realPath($0.path) }
        var seen = Set<String>()
        return known.filter { seen.insert($0).inserted }
    }

    /// A Move to Trash: the never-list read now — refused rows said, not
    /// asked —, the rest asked with each path, what it is and what it
    /// holds (the name typed where D-8 asks); then `DiskReclaim` on Disk's
    /// queue, which reads every row again and compares its identity.
    package func diskTrash(_ request: DiskTrashRequest, done: @escaping @MainActor ([String]) -> Void) {
        guard let window else { return }
        // A checkout's folders: the review (stage 3).
        if !request.review.isEmpty { return diskReview(request, done: done) }
        if let why = request.stillRefused?() { return diskSay("Not moved to the Trash", [why]) }
        let standing = diskTrashStanding(request)
        var refused = standing.refused.map { "\(DiskBytes.tilde($0.path, home: request.context.home)): \($0.why)" }
        let items = standing.items
        guard !items.isEmpty else { return diskSay("Not moved to the Trash", refused) }
        Task { @MainActor [weak self] in
            // What runs in it, mounts it or writes there, read before the
            // question as at the press (6.8, checks 3–5).
            guard let self else { return }
            let live = await self.diskTrashLive(items)
            refused += live.refused.map { "\(DiskBytes.tilde($0.path, home: request.context.home)): \($0.why)" }
            guard !live.items.isEmpty else { return self.diskSay("Not moved to the Trash", refused) }
            self.diskAsk(request, items: live.items, refused: refused, on: window, done: done)
        }
    }

    /// The never-list, read now for each item: what may be asked about,
    /// and what is refused with why.
    func diskTrashStanding(_ request: DiskTrashRequest) -> (items: [DiskReclaimItem], refused: [(path: String, why: String)]) {
        var items: [DiskReclaimItem] = []
        var refused: [(path: String, why: String)] = []
        for item in request.items {
            let facts = DiskPathFacts.read(item.path)
            if let why = DiskReclaimCheck.refusal(item, facts: facts, context: request.context) {
                refused.append((item.path, why))
                continue
            }
            // A cache's folder: what it is now is what the button may move.
            items.append(item.identity == nil ? DiskReclaimItem(path: item.path, identity: facts.identity, unreadWhole: item.unreadWhole) : item)
        }
        return (items, refused)
    }

    /// What runs in each folder, mounts it or writes there (6.8, checks
    /// 3–5), and a scan too old: what may be asked about, the rest refused.
    func diskTrashLive(_ items: [DiskReclaimItem]) async -> (items: [DiskReclaimItem], refused: [(path: String, why: String)]) {
        guard !items.isEmpty else { return ([], []) }
        let live = await diskLiveFacts(items.map(\.path), checkouts: [:])
        var asking: [DiskReclaimItem] = []
        var refused: [(path: String, why: String)] = []
        for item in items {
            if let scanned = item.scanned, Date().timeIntervalSince(scanned) > DiskReclaimCheck.stale {
                refused.append((item.path, "The scan that listed it is older than 10 minutes: Measure Again."))
            } else if let why = DiskReclaimCheck.liveRefusal(item, live: live[item.path]) {
                refused.append((item.path, why))
            } else {
                asking.append(item)
            }
        }
        return (asking, refused)
    }

    /// Clean Selected: one question for every selected row — the commands
    /// typed into one new tab, the folders to the Trash (what may not go
    /// read first, left out and said), Docker's and the rest only said —;
    /// at the button the line typed and left for Return (D-7), then each
    /// folder read again and moved (`diskRunEach`), as a single row's.
    package func diskCleanSelected(
        _ plan: DiskCleanPlan, trash: DiskTrashRequest?, typed: @escaping @MainActor () -> Void, moved: @escaping @MainActor ([String]) -> Void
    ) {
        guard let window else { return }
        let home = AppEnvironment.diskHome.path
        Task { @MainActor [weak self] in
            guard let self else { return }
            var items: [DiskReclaimItem] = []
            var refused: [String: String] = [:]
            if let trash {
                if let why = trash.stillRefused?() {
                    for item in trash.items { refused[item.path] = why }
                } else {
                    let standing = self.diskTrashStanding(trash)
                    let live = await self.diskTrashLive(standing.items)
                    items = live.items
                    for one in standing.refused + live.refused { refused[one.path] = one.why }
                }
            }
            let asked = plan.excluding(refused)
            let leftOut = refused.keys.sorted().map { "\(DiskBytes.tilde($0, home: home)): \(refused[$0] ?? "")" }
            guard asked.acts else { return self.diskSay("Nothing cleaned", leftOut) }
            let toMove = items
            let question = WriteConfirmation(
                title: asked.title, scope: "This Mac · ~", detail: asked.detail(home: home, leftOut: leftOut), button: asked.button, destroys: true)
            question.present(on: window) { [weak self] _ in
                guard let self else { return }
                if let line = asked.line {
                    self.activityTerminal(ActivityTerminalRequest(directory: home, command: line, run: false))
                    typed()
                }
                guard let trash, !toMove.isEmpty else { return }
                if let why = trash.stillRefused?() { return self.diskSay("Not moved to the Trash", [why]) }
                Task { @MainActor in
                    let outcome = await self.diskRunEach(toMove, context: trash.context, checkouts: [:])
                    moved(outcome.moved)
                    guard !outcome.skipped.isEmpty else { return }
                    self.diskSay("Not everything went to the Trash", outcome.skipped.map { "\(DiskBytes.tilde($0.path, home: home)): \($0.why)" })
                }
            }
        }
    }

    private func diskAsk(
        _ request: DiskTrashRequest, items: [DiskReclaimItem], refused: [String], on window: NSWindow, done: @escaping @MainActor ([String]) -> Void
    ) {
        let paths = items.map(\.path)
        let asked = WriteConfirmation(
            title: request.title, scope: "This Mac · " + Self.diskScope(paths),
            detail: Self.diskTrashDetail(paths, total: request.total, what: request.what, refused: refused), button: "Move to Trash", typedName: request.typedName,
            destroys: true)
        let context = request.context
        let stillRefused = request.stillRefused
        asked.present(on: window) { [weak self] _ in
            if let why = stillRefused?() { return self?.diskSay("Not moved to the Trash", [why]) ?? () }
            Task { @MainActor in
                // What runs in each, mounts it or writes there, read just
                // before it moves (6.8, checks 3–5): a row outside a
                // checkout too.
                guard let self else { return }
                let outcome = await self.diskRunEach(items, context: context, checkouts: [:])
                done(outcome.moved)
                guard !outcome.skipped.isEmpty else { return }
                self.diskSay("Not everything went to the Trash", outcome.skipped.map { "\(DiskBytes.tilde($0.path, home: context.home)): \($0.why)" })
            }
        }
    }

    private func diskSay(_ title: String, _ lines: [String]) {
        guard let window, !lines.isEmpty else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = lines.prefix(10).joined(separator: "\n")
        alert.beginSheetModal(for: window, completionHandler: nil)
    }

    /// The folder the paths are in, with `~`.
    package nonisolated static func diskScope(_ paths: [String]) -> String {
        let folders = Set(paths.map { ($0 as NSString).deletingLastPathComponent })
        guard folders.count == 1, let folder = folders.first else { return "\(paths.count) places" }
        return "In " + DiskBytes.tilde(folder, home: AppEnvironment.diskHome.path)
    }

    /// The question's words: every path (twenty, then counted), what it
    /// is, what they hold together and when the space comes back; what
    /// the never-list left out. Pure.
    package nonisolated static func diskTrashDetail(_ paths: [String], total: Int64?, what: String = "", refused: [String] = []) -> String {
        let home = AppEnvironment.diskHome.path
        var lines = paths.prefix(20).map { DiskBytes.tilde($0, home: home) }
        if paths.count > 20 { lines.append("…and \(paths.count - 20) more") }
        var words = lines.joined(separator: "\n") + "\n\n"
        if !what.isEmpty { words += (what.hasSuffix(".") ? what : what + ".") + " " }
        words += total.map { "\(paths.count == 1 ? "It holds" : "Together they hold") \(DiskBytes.text($0)) on disk." } ?? "Its size wasn't all read."
        words += " They go to the Trash — the space comes back once it is emptied, and they can be dragged back out until then. Nothing is deleted here."
        if !refused.isEmpty { words += "\n\nLeft out:\n" + refused.prefix(10).joined(separator: "\n") }
        return words
    }

    /// A cache's own command (or its dry run): asked with exactly what is
    /// typed, then typed into a new tab in the home folder and left there
    /// for the person's Return (D-7) — Overterm never presses it.
    package func diskType(_ entry: DiskCacheEntry, _ command: String, dryRun: Bool, frees: String?, typed: @escaping @MainActor () -> Void) {
        guard let window else { return }
        let asked = WriteConfirmation(
            title: dryRun ? "Dry run “\(entry.name)”?" : "Clean “\(entry.name)”?", scope: "This Mac · ~",
            detail: Self.diskTypeDetail(entry, command, dryRun: dryRun, frees: frees), button: "Type in a New Tab", destroys: !dryRun)
        asked.present(on: window) { [weak self] _ in
            self?.activityTerminal(ActivityTerminalRequest(directory: AppEnvironment.diskHome.path, command: command, run: false))
            typed()
        }
    }

    /// The question's words: the command as typed, that it waits for
    /// Return, what it frees ("up to" where the tool keeps part), what it
    /// costs. Pure.
    package nonisolated static func diskTypeDetail(_ entry: DiskCacheEntry, _ command: String, dryRun: Bool, frees: String?) -> String {
        var words = "Typed into a new tab in your home folder, not run — press Return there to run it:\n\n\(command)\n\n"
        if dryRun {
            words += "This is the tool's dry run: it lists what would go and removes nothing. Clean again types the command itself."
            return words
        }
        words += frees.map { "It frees \($0) — what the tool itself removes." } ?? "What the tool itself removes."
        if !entry.note.isEmpty { words += " Then: \(entry.note)." }
        return words
    }

    /// Docker's caches: the Docker page's own Clean Up — what nothing
    /// uses, listed before it goes, the engine named; refused on a
    /// read-only engine, its name typed on production.
    package func diskDockerCleanUp() {
        guard Settings.shared.dockerEnabled else { return NSSound.beep() }
        dockerPage.prepareCleanUp()
        if store.showingOverlay != .docker { showOverlay(.docker) }
        if !dockerPage.refusedReadOnly("Clean Up") { dockerPage.cleaning = true }
    }

    /// Folders' folder, picked by the person.
    package func diskChooseFolder(_ then: @escaping @MainActor (String) -> Void) {
        guard let window else { return }
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Scan"
        panel.message = "A folder to rank by size on disk"
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated { then(url.path) }
        }
    }
}
