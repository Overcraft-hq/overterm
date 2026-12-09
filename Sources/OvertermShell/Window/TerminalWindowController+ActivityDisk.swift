import AppKit

/// Activity ▸ Disk's changes, as the window does them — each asked first
/// on the shared sheet (`WriteConfirmation`), saying exactly what is typed
/// or what goes and how much: a cache's own command typed into a new tab
/// and left for Return (D-7), files to the Trash through `DiskReclaim`
/// (the never-list read again, identity compared, gated; never `rm`),
/// Docker's Clean Up through the Docker page and its engine's guards.
/// Nothing here runs on its own.
extension TerminalWindowController {
    package func wireActivityDisk() {
        let disk = activityPage.disk
        var actions = ActivityDiskActions()
        actions.trash = { [weak self] request, done in self?.diskTrash(request, done: done) }
        actions.type = { [weak self] entry, command, dryRun, frees, typed in self?.diskType(entry, command, dryRun: dryRun, frees: frees, typed: typed) }
        actions.checkouts = { [weak self] in self?.diskKnownCheckouts() ?? [] }
        actions.selectedCheckout = { [weak self] in self?.store.selected.flatMap { self?.diskCheckout(of: $0) } }
        actions.dockerCleanUp = { [weak self] in self?.diskDockerCleanUp() }
        actions.dockerEnabled = { Settings.shared.dockerEnabled }
        actions.wantDocker = { wanted in
            // The engine's `/system/df`, while Caches shows.
            if wanted {
                DockerModel.shared.want(.volumes)
            } else {
                DockerModel.shared.unwant(.volumes)
            }
        }
        actions.chooseFolder = { [weak self] then in self?.diskChooseFolder(then) }
        disk.actions = actions
        // The emitted value: `diskUsage` isn't set yet.
        DockerModel.shared.$diskUsage
            .sink { [weak disk] usage in disk?.setDocker(Self.diskDockerSizes(usage)) }
            .store(in: &cancellables)
        DiskSpaceGuard.shared.start()
    }

    /// Tab Info's Show in Disk (design 6.3): Activity ▸ Disk ▸ Big Files at
    /// `path`, the census's reading of it shown when fresh. Disk becomes a
    /// page of its own only in stage 2 (D-1).
    package func showInDisk(_ path: String) {
        guard Settings.shared.activityEnabled else { return }
        showActivityPage(.disk)
        activityPage.disk.show(path)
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
        var items: [DiskReclaimItem] = []
        var refused: [String] = []
        for item in request.items {
            let facts = DiskPathFacts.read(item.path)
            if let why = DiskReclaimCheck.refusal(item, facts: facts, context: request.context) {
                refused.append("\(DiskBytes.tilde(item.path, home: request.context.home)): \(why)")
                continue
            }
            // A cache's folder: what it is now is what the button may move.
            items.append(item.identity == nil ? DiskReclaimItem(path: item.path, identity: facts.identity, unreadWhole: item.unreadWhole) : item)
        }
        guard !items.isEmpty else { return diskSay("Not moved to the Trash", refused) }
        let paths = items.map(\.path)
        let asked = WriteConfirmation(
            title: request.title, scope: "This Mac · " + Self.diskScope(paths),
            detail: Self.diskTrashDetail(paths, total: request.total, what: request.what, refused: refused), button: "Move to Trash", typedName: request.typedName,
            destroys: true)
        let context = request.context
        asked.present(on: window) { [weak self] _ in
            DiskQueues.walk.async { @Sendable in
                let outcome = DiskReclaim.run(items, context: context)
                Task { @MainActor in
                    done(outcome.moved)
                    guard !outcome.skipped.isEmpty else { return }
                    self?.diskSay("Not everything went to the Trash", outcome.skipped.map { "\(DiskBytes.tilde($0.path, home: context.home)): \($0.why)" })
                }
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

    /// Big Files' folder, picked by the person.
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
