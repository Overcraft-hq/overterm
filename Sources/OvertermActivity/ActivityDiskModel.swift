import AppKit
import Foundation

/// A row of the Disk section's list: a cache, an item of the folder Big
/// Files shows, or a folder that grew.
package enum DiskListRow: ResourceTableRow, Sendable {
    case cache(DiskCacheRow)
    case item(DiskItemRow)
    case change(DiskChange)

    package var id: String {
        switch self {
        case .cache(let row): "cache:" + row.id
        case .item(let row): row.id
        case .change(let row): "change:" + row.path
        }
    }

    package var height: CGFloat { 24 }

    package var accessibilityLabel: String {
        switch self {
        case .cache(let row): "\(row.entry.name), \(row.sizeText)"
        case .item(let row): "\(row.name), \(DiskBytes.text(row.size))"
        case .change(let row): "\(row.path), \(DiskBytes.delta(row.delta))"
        }
    }
}

/// An item of the folder Big Files shows: a folder, a file, or what is
/// too small to list.
package struct DiskItemRow: Equatable, Sendable {
    package enum Kind: Equatable, Sendable { case folder, file, smaller }

    package var id: String
    package var name: String
    package var path: String
    package var kind: Kind
    package var size: Int64
    /// Its share of the folder shown, 0…1.
    package var share: Double
    /// Its change since the scan compared with; nil when not known.
    package var delta: Int64?
    /// It couldn't be read, or what is under it wasn't all read.
    package var unreadable = false
    package var unread = false
}

/// What the Disk section asks of the window: each change asked first
/// (`WriteConfirmation`), done there.
package struct ActivityDiskActions {
    /// Move these to the Trash, asked with each path and what they hold
    /// together (nil: not all measured); `done`
    /// with the ones that went.
    package var trash: @MainActor (_ title: String, _ items: [String], _ total: Int64?, _ done: @escaping @MainActor ([String]) -> Void) -> Void = { _, _, _, _ in }
    /// A cache's own command, asked with the command, then run in a new
    /// tab exactly as shown; `ran` once it is typed in.
    package var run: @MainActor (_ entry: DiskCacheEntry, _ command: String, _ size: Int64?, _ ran: @escaping @MainActor () -> Void) -> Void = { _, _, _, _ in }
    /// Docker's Clean Up, on the Docker page.
    package var dockerCleanUp: @MainActor () -> Void = {}
    /// Docker's sizes wanted while Caches shows (the engine's `/system/df`).
    package var wantDocker: @MainActor (Bool) -> Void = { _ in }
    /// Docker is on in Settings.
    package var dockerEnabled: @MainActor () -> Bool = { false }
    package var reveal: @MainActor (String) -> Void = { path in NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
    /// A folder for Big Files, picked by the person.
    package var chooseFolder: @MainActor (_ then: @escaping @MainActor (String) -> Void) -> Void = { _ in }
    package var copy: @MainActor (String) -> Void = { text in
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    package init() {}
}

/// Activity ▸ Disk (Signalbox's disk manager, Overterm's way): what takes
/// space and what can go — the caches with their size and what cleans
/// them, and Big Files, a folder ranked by size, compared with an earlier
/// scan. It reads nothing while it isn't shown: the caches are measured
/// when it shows, Big Files scans when asked, and both stop when it hides.
/// Every walk is off the main thread and bounded. Nothing is cleaned or
/// moved but by a verb, asked first; files go to the Trash.
@MainActor
package final class ActivityDiskModel: ObservableObject {
    package enum Part: String, CaseIterable, Identifiable, Sendable {
        case caches, bigFiles

        package var id: String { rawValue }

        package var title: String {
            switch self {
            case .caches: "Caches"
            case .bigFiles: "Big Files"
            }
        }
    }

    @Published package var part: Part = .caches {
        didSet {
            guard part != oldValue else { return }
            AppEnvironment.defaults.set(part.rawValue, forKey: Self.partKey)
            selection = []
            said = nil
            updateReading()
        }
    }
    @Published package private(set) var caches: [DiskCacheRow] = []
    /// When the caches were last measured: again when shown after 10 min.
    package private(set) var measuredAt: Date?
    /// Big Files' scan going: files and bytes seen so far.
    @Published package private(set) var scanning: (files: Int, bytes: Int64)?
    @Published package private(set) var scanned: DiskScanResult?
    /// The folder Big Files shows, under the scan's.
    @Published package private(set) var folder: String?
    /// What grew or shrank since the scan compared with; nil without one.
    @Published package private(set) var changes: [DiskChange]?
    @Published package private(set) var baseline: DiskSnapshot?
    @Published package var showsChanges = false {
        didSet { if showsChanges != oldValue { selection = [] } }
    }
    /// The folder Big Files scans: the home until another is picked.
    @Published package private(set) var root: String
    @Published package var selection: Set<String> = []
    @Published package var sort: ResourceSort? = ResourceSort(column: "size", ascending: false)
    /// What a verb or a scan said last, under the list.
    @Published package private(set) var said: String?
    /// The tree changed in place (a Move to Trash): the rows again.
    @Published package private(set) var revision = 0

    package var actions = ActivityDiskActions()
    /// It shows: the page's Disk section, on screen.
    package var visible = false {
        didSet { if visible != oldValue { updateReading() } }
    }

    private var measuring = DiskCancel()
    private var scanCancel = DiskCancel()
    private var wantsDocker = false
    /// Docker's sizes as the engine said them last, by row id.
    private var dockerSizes: [String: Int64]?

    package nonisolated static let partKey = "activity.disk.part"
    /// A measurement older than this is made again when Caches shows.
    package nonisolated static let stale: TimeInterval = 600
    /// Each cache's walk: at most this long.
    package nonisolated static let measureSeconds: TimeInterval = 30
    /// Caches measured at once: disk-bound, more is slower.
    package nonisolated static let measureWidth = 4

    package init() {
        root = AppEnvironment.diskHome.path
        if let raw = AppEnvironment.defaults.string(forKey: Self.partKey), let saved = Part(rawValue: raw) { part = saved }
    }

    private var home: String { AppEnvironment.diskHome.path }

    /// Shown: Caches measured (again when stale), Docker's sizes wanted.
    /// Hidden: every walk and scan stopped, Docker let go.
    private func updateReading() {
        let docker = visible && part == .caches && actions.dockerEnabled()
        if docker != wantsDocker {
            wantsDocker = docker
            actions.wantDocker(docker)
        }
        guard visible else {
            measuring.cancel()
            if scanning != nil { stopScan() }
            return
        }
        if part == .caches, measuredAt.map({ Date().timeIntervalSince($0) > Self.stale }) ?? true { measure() }
    }

    // MARK: Caches

    /// Every cache listed, then each measured as its walk ends — four at a time.
    package func measure() {
        measuring.cancel()
        let cancel = DiskCancel()
        measuring = cancel
        measuredAt = Date()
        let home = AppEnvironment.diskHome
        let docker = actions.dockerEnabled()
        let model = self
        Task.detached(priority: .userInitiated) {
            let entries = DiskCaches.catalog(home: home, docker: docker)
            await model.listed(entries, cancel: cancel)
            await withTaskGroup(of: Void.self) { group in
                var running = 0
                for entry in entries where entry.clean != .docker {
                    if cancel.isCancelled { break }
                    if running >= Self.measureWidth {
                        await group.next()
                        running -= 1
                    }
                    group.addTask {
                        let row = Self.measured(entry, cancel: cancel)
                        await model.took(row, cancel: cancel)
                    }
                    running += 1
                }
            }
        }
    }

    /// One cache's row, measured: unreadable when its folder can't be listed.
    package nonisolated static func measured(_ entry: DiskCacheEntry, cancel: DiskCancel? = nil) -> DiskCacheRow {
        let fileManager = FileManager.default
        for path in entry.paths {
            var isFolder: ObjCBool = false
            if fileManager.fileExists(atPath: path, isDirectory: &isFolder), isFolder.boolValue, (try? fileManager.contentsOfDirectory(atPath: path)) == nil {
                return DiskCacheRow(entry: entry, state: .unreadable("not readable: macOS's privacy protection"))
            }
        }
        guard !entry.paths.isEmpty else { return DiskCacheRow(entry: entry, bytes: 0, state: .measured) }
        let size = DiskSizer.measure(entry.paths, deadline: Date().addingTimeInterval(measureSeconds), isCancelled: { cancel?.isCancelled ?? false })
        return DiskCacheRow(entry: entry, bytes: size?.bytes ?? 0, partial: size?.partial ?? false, state: .measured)
    }

    private func listed(_ entries: [DiskCacheEntry], cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        caches = entries.map { entry in
            if entry.clean == .docker { return dockerRow(entry) }
            // What was measured stays until its new size comes.
            if let old = caches.first(where: { $0.id == entry.id }), old.state == .measured { return DiskCacheRow(entry: entry, bytes: old.bytes, partial: old.partial, state: .measuring) }
            return DiskCacheRow(entry: entry)
        }
    }

    private func took(_ row: DiskCacheRow, cancel: DiskCancel) {
        guard !cancel.isCancelled, let at = caches.firstIndex(where: { $0.id == row.id }) else { return }
        caches[at] = row
    }

    private func dockerRow(_ entry: DiskCacheEntry) -> DiskCacheRow {
        guard let dockerSizes else { return DiskCacheRow(entry: entry, state: .unreadable("the engine hasn't answered")) }
        return DiskCacheRow(entry: entry, bytes: dockerSizes[entry.id] ?? 0, state: .measured)
    }

    /// The engine's sizes, as Docker's model has them: nil while it
    /// doesn't answer.
    package func setDocker(_ sizes: [String: Int64]?) {
        dockerSizes = sizes
        caches = caches.map { $0.entry.clean == .docker ? dockerRow($0.entry) : $0 }
    }

    /// What the caches' Clean would free, all of them.
    package var reclaimable: Int64 { caches.compactMap(\.reclaimable).reduce(0, +) }

    /// The largest the low-disk banner names, largest first.
    package var suggestions: [DiskCacheRow] {
        caches.filter { $0.reclaimable != nil }.sorted { ($0.bytes ?? 0) > ($1.bytes ?? 0) }.prefix(3).map { $0 }
    }

    /// A cache's Clean, asked first: its command in a new tab, its folders
    /// to the Trash, Docker's on its page.
    package func clean(_ id: String) {
        guard let row = caches.first(where: { $0.id == id }) else { return }
        switch row.entry.clean {
        case .command(let command):
            actions.run(
                row.entry, command, row.bytes,
                { [weak self] in
                    guard let self, let at = self.caches.firstIndex(where: { $0.id == id }) else { return }
                    self.caches[at].state = .ranInTab
                    self.said = "\(row.entry.name): cleaning in a new tab — Measure Again once it is done."
                })
        case .trash(let paths):
            actions.trash(
                "Move “\(row.entry.name)” to the Trash?", paths, row.partial ? nil : row.bytes,
                { [weak self] moved in
                    guard let self else { return }
                    self.said = "\(row.entry.name): \(moved.count) item\(moved.count == 1 ? "" : "s") moved to the Trash."
                    self.remeasure(id)
                })
        case .docker:
            actions.dockerCleanUp()
        case .none:
            break
        }
    }

    /// One cache measured again.
    package func remeasure(_ id: String) {
        guard let at = caches.firstIndex(where: { $0.id == id }) else { return }
        let home = AppEnvironment.diskHome
        let docker = actions.dockerEnabled()
        let old = caches[at].entry
        caches[at].state = .measuring
        let cancel = measuring
        let model = self
        Task.detached(priority: .userInitiated) {
            // Listed again: a cleaned folder's paths are others now.
            let entry = DiskCaches.catalog(home: home, docker: docker).first { $0.id == id } ?? old
            let row = Self.measured(entry, cancel: cancel)
            await model.took(row, cancel: cancel)
        }
    }

    // MARK: Big Files

    /// Big Files' folder scanned, bounded; compared with an earlier scan
    /// of it, and kept for the next one — sizes and paths only.
    package func scan() {
        scanCancel.cancel()
        let cancel = DiskCancel()
        scanCancel = cancel
        scanning = (0, 0)
        said = nil
        let root = root
        let home = home
        let directory = AppEnvironment.diskScansDirectory
        let model = self
        Task.detached(priority: .userInitiated) {
            let progress: @Sendable (Int, Int64) -> Void = { files, bytes in
                Task { @MainActor in
                    guard !cancel.isCancelled, model.scanning != nil else { return }
                    model.scanning = (files, bytes)
                }
            }
            guard let result = DiskScanner.scan(root: root, home: home, isCancelled: { cancel.isCancelled }, progress: progress) else { return }
            var history = DiskHistory.load(for: root, in: directory)
            let baseline = DiskHistory.baseline(in: history, now: result.date)
            let changes = baseline.map { DiskHistory.changes(root: result.root, since: $0) }
            // A scan stopped short is not kept: it would read as shrinking.
            if !result.partial {
                history.append(DiskSnapshot(root: result.root, date: result.date))
                DiskHistory.save(history, for: root, in: directory)
            }
            await model.scanned(result, baseline: baseline, changes: changes, cancel: cancel)
        }
    }

    private func scanned(_ result: DiskScanResult, baseline: DiskSnapshot?, changes: [DiskChange]?, cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        scanning = nil
        scanned = result
        folder = result.root.path
        self.baseline = baseline
        self.changes = changes
        selection = []
        var words = "Scanned \(DiskBytes.text(result.root.size)) in \(result.root.fileCount.formatted(.number.locale(Locale(identifier: "en_US")))) files"
        if result.partial { words += " — stopped at its bound: at least this much" }
        if result.unreadable > 0 { words += " · \(result.unreadable) folder\(result.unreadable == 1 ? "" : "s") not readable" }
        said = words + "."
    }

    package func stopScan() {
        scanCancel.cancel()
        scanning = nil
    }

    /// Another folder for Big Files, picked by the person, then scanned.
    package func chooseFolder() {
        actions.chooseFolder({ [weak self] path in
            guard let self else { return }
            self.root = (path as NSString).standardizingPath
            self.scanned = nil
            self.folder = nil
            self.changes = nil
            self.baseline = nil
            self.scan()
        })
    }

    /// The folder shown, as the scan has it.
    package var shownFolder: DiskFolder? {
        guard let scanned, let folder else { return nil }
        return scanned.root.folder(at: folder) ?? scanned.root
    }

    /// Into a folder of the list.
    package func open(_ path: String) {
        guard let scanned, scanned.root.folder(at: path) != nil else { return }
        folder = path
        showsChanges = false
        selection = []
    }

    /// Up a folder, never above the scan's.
    @discardableResult
    package func up() -> Bool {
        guard let scanned, let shown = shownFolder, shown !== scanned.root, let parent = shown.parent else { return false }
        let from = shown.path
        folder = parent.path
        selection = ["item:" + from]
        return true
    }

    /// The folders from the scan's down to the one shown: the crumbs.
    package var crumbs: [(name: String, path: String)] {
        var out: [(name: String, path: String)] = []
        var at = shownFolder
        while let folder = at {
            out.insert((folder.parent == nil ? DiskBytes.tilde(folder.path, home: home) : folder.name, folder.path), at: 0)
            at = folder.parent
        }
        return out
    }

    /// A path relative to the scan's folder, as a snapshot keys it.
    private func relative(_ path: String) -> String? {
        guard let root = scanned?.root.path else { return nil }
        if path == root { return "" }
        return path.hasPrefix(root + "/") ? String(path.dropFirst(root.count + 1)) : nil
    }

    // MARK: Rows

    /// The rows shown: the part's, filtered by name and sorted.
    package func rows(filter: String) -> [DiskListRow] {
        let words = filter.trimmingCharacters(in: .whitespaces).lowercased()
        func matches(_ text: String) -> Bool { words.isEmpty || text.lowercased().contains(words) }
        switch part {
        case .caches:
            let shown = caches.filter { matches($0.entry.name) || matches($0.entry.clean.said(home: home)) }
            return Self.sorted(shown, by: sort, name: { $0.entry.name }, size: { $0.bytes ?? -1 }).map(DiskListRow.cache)
        case .bigFiles where showsChanges:
            let shown = (changes ?? []).filter { matches($0.path) }
            return Self.sorted(shown, by: sort, name: { $0.path }, size: { $0.size }, change: { $0.delta }).map(DiskListRow.change)
        case .bigFiles:
            let shown = items().filter { $0.kind == .smaller || matches($0.name) }
            let smaller = shown.filter { $0.kind == .smaller }
            return (Self.sorted(shown.filter { $0.kind != .smaller }, by: sort, name: { $0.name }, size: { $0.size }, change: { $0.delta ?? 0 }) + smaller).map(DiskListRow.item)
        }
    }

    /// The folder shown's items: its folders, its files, the rest as one.
    private func items() -> [DiskItemRow] {
        guard let shown = shownFolder else { return [] }
        let total = max(shown.size, 1)
        var rows: [DiskItemRow] = []
        for child in shown.children {
            let delta = baseline.flatMap { baseline in relative(child.path).map { child.size - (baseline.sizes[$0] ?? 0) } }
            rows.append(
                DiskItemRow(
                    id: "item:" + child.path, name: child.name, path: child.path, kind: .folder, size: child.size, share: Double(child.size) / Double(total), delta: delta,
                    unreadable: child.unreadable, unread: child.unread))
        }
        for file in shown.files {
            let path = (shown.path as NSString).appendingPathComponent(file.name)
            rows.append(DiskItemRow(id: "item:" + path, name: file.name, path: path, kind: .file, size: file.size, share: Double(file.size) / Double(total), delta: nil))
        }
        if shown.otherCount > 0 {
            rows.append(
                DiskItemRow(
                    id: "smaller:" + shown.path, name: "\(shown.otherCount.formatted(.number.locale(Locale(identifier: "en_US")))) smaller items", path: shown.path, kind: .smaller,
                    size: shown.otherBytes, share: Double(shown.otherBytes) / Double(total), delta: nil))
        }
        return rows
    }

    /// `items` in `sort`'s order: by name, else by size or change, largest first by default. Pure.
    package nonisolated static func sorted<Item>(
        _ items: [Item], by sort: ResourceSort?, name: (Item) -> String, size: (Item) -> Int64, change: ((Item) -> Int64)? = nil
    ) -> [Item] {
        let sort = sort ?? ResourceSort(column: "size", ascending: false)
        switch sort.column {
        case "name", "path": return sort.sorted(items) { name($0).lowercased() }
        case "change" where change != nil: return sort.sorted(items) { change?($0) }
        default: return sort.sorted(items) { size($0) }
        }
    }

    /// The columns of the part shown.
    package var columns: [ResourceColumn] {
        switch part {
        case .caches:
            [
                ResourceColumn(id: "name", title: "Cache", width: 220, minWidth: 120),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70),
                ResourceColumn(id: "clean", title: "What Clean Does", width: 320, minWidth: 120, sortable: false, help: "Exactly what runs, or what goes to the Trash — asked first"),
                ResourceColumn(id: "note", title: "Note", width: 280, minWidth: 80, sortable: false),
            ]
        case .bigFiles where showsChanges:
            [
                ResourceColumn(id: "path", title: "Folder", width: 420, minWidth: 160),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70),
                ResourceColumn(id: "change", title: "Change", width: 120, minWidth: 70),
            ]
        case .bigFiles:
            [
                ResourceColumn(id: "name", title: "Name", width: 360, minWidth: 140),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70),
                ResourceColumn(id: "share", title: "Of Folder", width: 120, minWidth: 60, sortable: false),
                ResourceColumn(id: "change", title: "Change", width: 110, minWidth: 70, help: "Since the scan compared with"),
            ]
        }
    }

    /// The empty list's one sentence.
    package var emptySentence: String {
        switch part {
        case .caches: return caches.isEmpty ? "No cache Overterm knows is on this Mac." : "Nothing matches."
        case .bigFiles where showsChanges:
            guard changes != nil else { return "No earlier scan of this folder to compare with: the next scan will say what grew." }
            return "Nothing grew or shrank by 100 MB or more since \(baseline.map { Self.day($0.date) } ?? "the last scan")."
        case .bigFiles:
            if scanning != nil { return "Scanning…" }
            return scanned == nil ? "Scan \(DiskBytes.tilde(root, home: home)) to rank what takes space." : "Nothing here."
        }
    }

    package nonisolated static func day(_ date: Date) -> String {
        date.formatted(.dateTime.locale(Locale(identifier: "en_US")).month(.abbreviated).day().hour().minute())
    }

    // MARK: Verbs and keys

    private func row(_ id: String) -> DiskListRow? { rows(filter: "").first { $0.id == id } }

    /// The verbs of `ids`' rows: one list, the right-click menu's and ⌘K's.
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        guard ids.count == 1, let id = ids.first, let row = row(id) else { return [] }
        switch row {
        case .cache(let cache): return cacheVerbs(cache)
        case .item(let item): return itemVerbs(item)
        case .change(let change):
            guard let root = scanned?.root.path else { return [] }
            let path = (root as NSString).appendingPathComponent(change.path)
            return [
                ResourceVerb(title: "Show in Big Files", symbol: "folder", place: .button, key: ActivityKey.showDetail.key, group: 0, perform: { [weak self] in self?.open(path) }),
                ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", key: ActivityKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.reveal(path) }),
                ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }),
            ]
        }
    }

    private func cacheVerbs(_ cache: DiskCacheRow) -> [ResourceVerb] {
        let id = cache.id
        var verbs: [ResourceVerb] = []
        let unavailable: String? =
            switch (cache.entry.clean, cache.state) {
            case (.none(let why), _): "Nothing to do here: \(why)"
            case (_, .measuring): "Still measuring"
            case (.docker, .unreadable): "Docker's engine hasn't answered"
            case (_, .unreadable(let why)): why
            default: nil
            }
        let title =
            switch cache.entry.clean {
            case .docker: "Clean Up on the Docker Page…"
            case .trash: "Move to Trash…"
            default: "Clean…"
            }
        verbs.append(ResourceVerb(title: title, symbol: "trash", place: .remove, key: ActivityKey.stop.key, unavailable: unavailable, group: 0, perform: { [weak self] in self?.clean(id) }))
        if let path = cache.entry.paths.first {
            verbs.append(
                ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: ActivityKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.reveal(path) }))
        }
        if case .command(let command) = cache.entry.clean {
            verbs.append(ResourceVerb(title: "Copy Command", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(command) }))
        }
        if cache.entry.clean != .docker {
            verbs.append(
                ResourceVerb(
                    title: "Measure Again", symbol: "arrow.clockwise", unavailable: cache.state == .measuring ? "Still measuring" : nil, group: 1, perform: { [weak self] in self?.remeasure(id) }))
        }
        return verbs
    }

    private func itemVerbs(_ item: DiskItemRow) -> [ResourceVerb] {
        guard item.kind != .smaller else { return [] }
        let path = item.path
        var verbs: [ResourceVerb] = []
        if item.kind == .folder {
            verbs.append(ResourceVerb(title: "Open", symbol: "folder", place: .button, key: ActivityKey.showDetail.key, group: 0, perform: { [weak self] in self?.open(path) }))
        }
        verbs.append(ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: ActivityKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.reveal(path) }))
        verbs.append(ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }))
        verbs.append(ResourceVerb(title: "Move to Trash…", symbol: "trash", place: .remove, key: ActivityKey.stop.key, group: 2, perform: { [weak self] in self?.trash(item) }))
        return verbs
    }

    /// A Big Files item to the Trash, asked with its path and size; the
    /// scan follows without scanning again.
    package func trash(_ item: DiskItemRow) {
        let size = item.size
        actions.trash(
            "Move “\(item.name)” to the Trash?", [item.path], item.unread ? nil : size,
            { [weak self] moved in
                guard let self, let scanned = self.scanned else { return }
                for path in moved { scanned.root.remove(path, size: size) }
                self.selection = []
                self.revision += 1
                if !moved.isEmpty { self.said = "“\(item.name)” moved to the Trash — \(DiskBytes.text(size))." }
            })
    }

    /// A key while the list has the keyboard: done, or why not (nil: it
    /// isn't the Disk section's, the list takes it).
    package func press(_ key: ActivityKey) -> Result<Void, Refusal> {
        switch key {
        case .showDetail:
            guard let verb = verb(key.key) else { return .failure(Refusal(why: Self.openWhat)) }
            return perform(verb)
        case .closeDetail:
            return up() ? .success(()) : .failure(Refusal(why: nil))
        case .reveal, .stop:
            guard let verb = verb(key.key) else { return .failure(Refusal(why: selection.isEmpty ? ActivityPageModel.nothingSelected : Self.notForThisRow)) }
            return perform(verb)
        default:
            return .failure(Refusal(why: Self.notInDisk(key)))
        }
    }

    /// Why a key does nothing; nil: it isn't taken.
    package struct Refusal: Error {
        package var why: String?
    }

    private func verb(_ key: String) -> ResourceVerb? {
        verbs(for: selection).first { $0.key == key }
    }

    private func perform(_ verb: ResourceVerb) -> Result<Void, Refusal> {
        if let why = verb.unavailable { return .failure(Refusal(why: why)) }
        verb.perform()
        return .success(())
    }

    package nonisolated static let openWhat = "↩ opens a folder: select one in Big Files"
    package nonisolated static let notForThisRow = "Not for this row"

    package nonisolated static func notInDisk(_ key: ActivityKey) -> String {
        "\(key.key) is for processes: Disk takes ↩, Esc, r and k (⌫)"
    }

    /// ⌘C: the selected rows, a line each — names, sizes, paths.
    package func lines(for ids: Set<String>) -> [String] {
        rows(filter: "").filter { ids.contains($0.id) }.map { row in
            switch row {
            case .cache(let cache): "\(cache.entry.name)\t\(cache.sizeText)\t\(cache.entry.clean.said(home: home))"
            case .item(let item): "\(item.path)\t\(DiskBytes.text(item.size))"
            case .change(let change): "\(change.path)\t\(DiskBytes.delta(change.delta))"
            }
        }
    }

    /// ⌘K's verbs of the selection.
    package func selectedVerbs() -> ResourceSelection? {
        guard let id = selection.first, let row = row(id) else { return nil }
        let verbs = verbs(for: [id])
        guard !verbs.isEmpty else { return nil }
        let subject =
            switch row {
            case .cache(let cache): cache.entry.name
            case .item(let item): item.name
            case .change(let change): change.path
            }
        return ResourceSelection(subject: subject, verbs: verbs)
    }
}

/// A walk's stop flag, read from its threads.
package final class DiskCancel: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false

    package init() {}

    package var isCancelled: Bool { lock.withLock { cancelled } }

    package func cancel() { lock.withLock { cancelled = true } }
}
