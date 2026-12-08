import AppKit

/// Activity ▸ Disk's changes, as the window does them — each asked first
/// on the shared sheet (`WriteConfirmation`), saying exactly what runs or
/// what goes and how much: a cache's own command in a new tab, files to
/// the Trash (never `rm`), Docker's Clean Up through the Docker page and
/// its engine's guards. Nothing here runs on its own.
extension TerminalWindowController {
    package func wireActivityDisk() {
        let disk = activityPage.disk
        var actions = ActivityDiskActions()
        actions.trash = { [weak self] title, paths, total, done in self?.diskTrash(title, paths, total: total, done: done) }
        actions.run = { [weak self] entry, command, size, ran in self?.diskRun(entry, command, size: size, ran: ran) }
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

    /// `paths` to the Trash, asked with each one and what they hold.
    package func diskTrash(_ title: String, _ paths: [String], total: Int64?, done: @escaping @MainActor ([String]) -> Void) {
        guard let window, !paths.isEmpty else { return }
        let asked = WriteConfirmation(
            title: title, scope: "This Mac · " + Self.diskScope(paths), detail: Self.diskTrashDetail(paths, total: total), button: "Move to Trash", destroys: true)
        asked.present(on: window) { [weak self] _ in
            var moved: [String] = []
            var failed: [String] = []
            for path in paths {
                do {
                    try FileManager.default.trashItem(at: URL(fileURLWithPath: path), resultingItemURL: nil)
                    moved.append(path)
                } catch {
                    failed.append("\(DiskBytes.tilde(path, home: AppEnvironment.diskHome.path)): \(error.localizedDescription)")
                }
            }
            done(moved)
            guard !failed.isEmpty, let window = self?.window else { return }
            let alert = NSAlert()
            alert.messageText = "Not everything went to the Trash"
            alert.informativeText = failed.prefix(10).joined(separator: "\n")
            alert.beginSheetModal(for: window, completionHandler: nil)
        }
    }

    /// The folder the paths are in, with `~`.
    package nonisolated static func diskScope(_ paths: [String]) -> String {
        let folders = Set(paths.map { ($0 as NSString).deletingLastPathComponent })
        guard folders.count == 1, let folder = folders.first else { return "\(paths.count) places" }
        return "In " + DiskBytes.tilde(folder, home: AppEnvironment.diskHome.path)
    }

    /// The question's words: every path (twenty, then counted), and what
    /// they hold together. Pure.
    package nonisolated static func diskTrashDetail(_ paths: [String], total: Int64?) -> String {
        let home = AppEnvironment.diskHome.path
        var lines = paths.prefix(20).map { DiskBytes.tilde($0, home: home) }
        if paths.count > 20 { lines.append("…and \(paths.count - 20) more") }
        let size = total.map { "\(paths.count == 1 ? "It holds" : "Together they hold") \(DiskBytes.text($0)) on disk." } ?? "Its size wasn't all read."
        return lines.joined(separator: "\n") + "\n\n" + size
            + " They go to the Trash, where Finder can put them back until it is emptied — nothing is deleted here."
    }

    /// A cache's own command: asked with exactly what runs, then run in a
    /// new tab in the home folder, where its output shows.
    package func diskRun(_ entry: DiskCacheEntry, _ command: String, size: Int64?, ran: @escaping @MainActor () -> Void) {
        guard let window else { return }
        let asked = WriteConfirmation(
            title: "Clean “\(entry.name)”?", scope: "This Mac · ~", detail: Self.diskRunDetail(entry, command, size: size), button: "Run in a New Tab", destroys: true)
        asked.present(on: window) { [weak self] _ in
            self?.activityTerminal(ActivityTerminalRequest(directory: AppEnvironment.diskHome.path, command: command, run: true))
            ran()
        }
    }

    /// The question's words: the command as it runs, what it frees, what
    /// it costs. Pure.
    package nonisolated static func diskRunDetail(_ entry: DiskCacheEntry, _ command: String, size: Int64?) -> String {
        var words = "Runs in a new tab in your home folder, exactly:\n\n\(command)\n\n"
        words += size.map { "It frees up to \(DiskBytes.text($0)) — what the tool itself removes." } ?? "What the tool itself removes."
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
