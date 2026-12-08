import Foundation

/// One file Big Files found, with its size on disk.
package struct DiskFile: Hashable, Sendable {
    package var name: String
    package var size: Int64
    /// What it was at the scan: compared at Move to Trash's button, so a
    /// file put in its place since is never the one that goes.
    package var identity: DiskIdentity?

    package init(name: String, size: Int64, identity: DiskIdentity? = nil) {
        self.name = name
        self.size = size
        self.identity = identity
    }
}

/// A file or folder's device and inode, from `lstat`: what it is, as
/// opposed to the path it is at.
package struct DiskIdentity: Hashable, Sendable {
    package var device: Int64
    package var inode: UInt64

    package init(device: Int64, inode: UInt64) {
        self.device = device
        self.inode = inode
    }

    /// `lstat` of `path` — a link is itself, never what it points at.
    package static func read(_ path: String) -> DiskIdentity? {
        var info = stat()
        guard lstat(path, &info) == 0 else { return nil }
        return DiskIdentity(device: Int64(info.st_dev), inode: UInt64(info.st_ino))
    }
}

/// What every thread that walks the disk sets first (design 3.4): a
/// dataless file or folder — iCloud Drive's, a File Provider's — is not
/// downloaded by being listed. Its access fails instead (`EDEADLK`) and
/// it counts as not on this disk. The thread's own policy is put back
/// after: a GCD thread goes on to run other work.
package enum DiskWalkThread {
    package static func withoutMaterialising<T>(_ body: () throws -> T) rethrows -> T {
        let before = getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD)
        setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, IOPOL_MATERIALIZE_DATALESS_FILES_OFF)
        defer { if before >= 0 { setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, before) } }
        return try body()
    }

    /// This thread materialises nothing now.
    package static var isOff: Bool {
        getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD) == IOPOL_MATERIALIZE_DATALESS_FILES_OFF
    }
}

/// A folder of a Big Files scan, with the size of everything under it
/// (Signalbox's `DirNode`). A class: a Move to Trash takes the item's size
/// off every folder above it in place.
///
/// Only folders worth showing are kept: each keeps its largest files and
/// its subfolders of at least `DiskScanner.keepMinimum`, and folds the rest
/// into one "smaller items" figure — a home holds millions of files, and a
/// node each would cost a gigabyte.
package final class DiskFolder: @unchecked Sendable {
    package let name: String
    /// Set on the root only; every other folder's comes from its parent.
    private let rootPath: String?
    package private(set) weak var parent: DiskFolder?
    package var size: Int64 = 0
    package var fileCount = 0
    /// Subfolders, largest first.
    package var children: [DiskFolder] = []
    /// Its largest files, largest first.
    package var files: [DiskFile] = []
    /// What is too small to list, as one row.
    package var otherBytes: Int64 = 0
    package var otherCount = 0
    /// It couldn't be listed (privacy protection, mostly).
    package var unreadable = false
    /// Folders under it left unread: past the depth bound, or the scan
    /// stopped at its time or entry bound before it.
    package var unread = false
    /// Folders under it that couldn't be listed: its size is at least.
    package var unreadableBelow = 0
    /// On another volume than the scan's folder: not descended.
    package var otherVolume = false
    /// What it was at the scan (`lstat`).
    package var identity: DiskIdentity?
    fileprivate var pending = 0
    fileprivate var settled = false
    fileprivate let depth: Int

    package init(path: String) {
        rootPath = path
        name = (path as NSString).lastPathComponent
        depth = 0
    }

    package init(name: String, parent: DiskFolder) {
        rootPath = nil
        self.name = name
        self.parent = parent
        depth = parent.depth + 1
    }

    package var path: String {
        if let rootPath { return rootPath }
        return ((parent?.path ?? "/") as NSString).appendingPathComponent(name)
    }

    /// The folder at `target`, when it is this one or lies under it.
    package func folder(at target: String) -> DiskFolder? {
        let mine = (path as NSString).pathComponents
        let theirs = ((target as NSString).standardizingPath as NSString).pathComponents
        guard theirs.count >= mine.count, Array(theirs.prefix(mine.count)) == mine else { return nil }
        var folder = self
        for component in theirs.dropFirst(mine.count) {
            guard let next = folder.children.first(where: { $0.name == component }) else { return nil }
            folder = next
        }
        return folder
    }

    /// An item gone from disk taken out, its size off every folder above
    /// it. False when the scan doesn't know it.
    @discardableResult
    package func remove(_ target: String, size: Int64) -> Bool {
        guard let parent = folder(at: (target as NSString).deletingLastPathComponent) else { return false }
        let name = (target as NSString).lastPathComponent
        var files = 1
        if let at = parent.children.firstIndex(where: { $0.name == name }) {
            files = parent.children[at].fileCount
            parent.children.remove(at: at)
        } else if let at = parent.files.firstIndex(where: { $0.name == name }) {
            parent.files.remove(at: at)
        } else {
            return false
        }
        var folder: DiskFolder? = parent
        while let each = folder {
            each.size = max(0, each.size - size)
            each.fileCount = max(0, each.fileCount - files)
            folder = each.parent
        }
        return true
    }
}

/// What a Big Files scan found.
package struct DiskScanResult: @unchecked Sendable {
    package let root: DiskFolder
    /// Folders that couldn't be listed.
    package let unreadable: Int
    /// The scan stopped at a bound: what it says is at least this much.
    package let partial: Bool
    package let date: Date
    /// The protected folders it passed over (design 3.5), by path: listing
    /// one is a question from macOS the person didn't ask for.
    package var passedOver: [String] = []
}

/// Walks a folder and ranks what is under it by size (Signalbox's Big
/// Files): the folders that add up, which the largest files alone miss.
/// Bounded by time, entries and depth; it never follows a link, never
/// descends into a folder on another device than its own (a row says so),
/// and passes over the folders macOS protects — Desktop, Documents,
/// Downloads, iCloud Drive, the apps' sandboxes and data — unless the scan
/// starts inside one. Every walking thread materialises nothing
/// (`DiskWalkThread`). Called on a GCD queue, never a Swift-concurrency
/// thread: it blocks for as long as it walks.
package enum DiskScanner {
    package static let filesPerFolder = 30
    /// Smaller than this is counted, never kept.
    package static let keepMinimum: Int64 = 1_048_576
    /// Folders listed at once: an SSD's metadata reads overlap well.
    package static let width = 8

    package struct Limits: Sendable {
        package var seconds: TimeInterval
        package var entries: Int
        package var depth: Int

        package init(seconds: TimeInterval = 180, entries: Int = 8_000_000, depth: Int = 48) {
            self.seconds = seconds
            self.entries = entries
            self.depth = depth
        }
    }

    /// Never descended into: other volumes and pseudo-filesystems.
    package static let excludedPaths: Set<String> = ["/Volumes", "/System/Volumes", "/dev", "/net", "/home", "/private/var/vm"]

    /// The folders of the home macOS protects (design 3.5): listing one
    /// is a question from macOS, or a silent refusal. Relative to the home.
    package static let protectedFolders = [
        "Desktop", "Documents", "Downloads", "Pictures", "Movies", "Music", ".Trash",
        "Library/Mobile Documents", "Library/CloudStorage", "Library/Containers", "Library/Group Containers",
        "Library/Mail", "Library/Messages", "Library/Safari", "Library/Calendars", "Library/Application Support/AddressBook",
        "Library/Application Support/CallHistoryDB", "Library/Application Support/com.apple.TCC", "Library/HomeKit", "Library/IdentityServices",
        "Library/Metadata/CoreSpotlight", "Library/Suggestions", "Library/Cookies", "Library/Reminders",
    ]

    /// The protected folders passed over, unless the scan starts inside
    /// one: what it was pointed at, the person chose.
    package static func skipped(home: String, root: String) -> Set<String> {
        let folders = protectedFolders.map { (home as NSString).appendingPathComponent($0) }
        return Set(folders.filter { folder in !(root == folder || root.hasPrefix(folder + "/")) })
    }

    /// The names a "not read" row says: "Desktop, Documents, iCloud Drive".
    package static func spoken(_ passedOver: [String], home: String) -> [String] {
        passedOver.map { path in
            let relative = DiskBytes.tilde(path, home: home)
            switch relative {
            case "~/Library/Mobile Documents": return "iCloud Drive"
            case "~/Library/CloudStorage": return "cloud folders"
            default: return relative.hasPrefix("~/") ? String(relative.dropFirst(2)) : relative
            }
        }
    }

    private static let keys: [URLResourceKey] = [.isDirectoryKey, .isSymbolicLinkKey, .totalFileAllocatedSizeKey, .fileAllocatedSizeKey]

    /// The folders waiting, and the totals the workers share. A stack, so
    /// what waits is one path's siblings, not a whole level of the tree;
    /// a folder finishes once everything under it is listed, so memory
    /// holds only the unfinished part and what is kept.
    private final class Work: @unchecked Sendable {
        let isCancelled: @Sendable () -> Bool
        let progress: @Sendable (Int, Int64) -> Void
        let deadline: Date
        let limits: Limits
        private let condition = NSCondition()
        private var stack: [DiskFolder] = []
        private var active = 0
        private var stopped = false
        private var files = 0
        private var bytes: Int64 = 0
        private var entries = 0
        private(set) var unreadable = 0
        private(set) var partial = false
        private(set) var passedOver: [String] = []
        let rootDevice: Int64?
        let identify: @Sendable (String) -> DiskIdentity?
        private var lastReport = Date.distantPast

        init(
            root: DiskFolder, limits: Limits, identify: @escaping @Sendable (String) -> DiskIdentity?, isCancelled: @escaping @Sendable () -> Bool,
            progress: @escaping @Sendable (Int, Int64) -> Void
        ) {
            stack = [root]
            self.identify = identify
            rootDevice = root.identity?.device
            self.limits = limits
            deadline = Date().addingTimeInterval(limits.seconds)
            self.isCancelled = isCancelled
            self.progress = progress
        }

        func next() -> DiskFolder? {
            condition.lock()
            defer { condition.unlock() }
            while stack.isEmpty || stopped {
                if stopped || active == 0 {
                    stopped = true
                    condition.broadcast()
                    return nil
                }
                condition.wait()
            }
            if isCancelled() || Date() >= deadline || entries >= limits.entries {
                if !isCancelled() { partial = true }
                stopped = true
                condition.broadcast()
                return nil
            }
            active += 1
            return stack.removeLast()
        }

        func listed(
            _ folder: DiskFolder, children: [DiskFolder], fileCount: Int, fileBytes: Int64, entries count: Int, unreadable folderUnreadable: Bool, deep: Bool,
            passedOver skippedHere: [String] = []
        ) {
            condition.lock()
            passedOver += skippedHere
            files += fileCount
            bytes += fileBytes
            entries += count
            if folderUnreadable { unreadable += 1 }
            if deep { partial = true }
            folder.pending = children.count
            if children.isEmpty { finish(folder) }
            stack.append(contentsOf: children)
            active -= 1
            let now = Date()
            let report = now.timeIntervalSince(lastReport) > 0.2
            if report { lastReport = now }
            let snapshot = (files, bytes)
            condition.broadcast()
            condition.unlock()
            if report { progress(snapshot.0, snapshot.1) }
        }

        /// `folder`, then each folder above it it was the last one holding
        /// up. Called with the lock held.
        private func finish(_ folder: DiskFolder) {
            var current: DiskFolder? = folder
            while let each = current {
                DiskScanner.settle(each)
                guard let parent = each.parent else { return }
                parent.pending -= 1
                guard parent.pending == 0 else { return }
                current = parent
            }
        }
    }

    /// Scans `root`; nil when cancelled. A scan stopped by a bound is
    /// whole as far as it went (`partial`). `progress` is called from a
    /// scanning thread with the files and bytes seen so far.
    /// `identify` is `lstat`'s device and inode; a test hands its own to
    /// put a folder on another device without mounting anything.
    package static func scan(
        root: String, home: String, limits: Limits = Limits(), identify: @escaping @Sendable (String) -> DiskIdentity? = DiskIdentity.read,
        isCancelled: @escaping @Sendable () -> Bool = { false }, progress: @escaping @Sendable (Int, Int64) -> Void = { _, _ in }
    ) -> DiskScanResult? {
        let start = (root as NSString).standardizingPath
        let rootFolder = DiskFolder(path: start)
        rootFolder.identity = identify(start)
        let skipped = Self.skipped(home: home, root: start)
        let work = Work(root: rootFolder, limits: limits, identify: identify, isCancelled: isCancelled, progress: progress)
        DispatchQueue.concurrentPerform(iterations: width) { _ in
            DiskWalkThread.withoutMaterialising {
                while let folder = work.next() {
                    autoreleasepool { list(folder, work, skipped: skipped) }
                }
            }
        }
        guard !isCancelled() else { return nil }
        // Stopped by a bound: what was left unlisted is settled as it is,
        // the deepest first, so every size above it adds up.
        if !rootFolder.settled { settleRest(rootFolder) }
        progress(rootFolder.fileCount, rootFolder.size)
        return DiskScanResult(root: rootFolder, unreadable: work.unreadable, partial: work.partial, date: Date(), passedOver: work.passedOver.sorted())
    }

    private static func list(_ folder: DiskFolder, _ work: Work, skipped: Set<String>) {
        let path = folder.path
        let entries: [URL]
        do {
            entries = try FileManager.default.contentsOfDirectory(at: URL(fileURLWithPath: path, isDirectory: true), includingPropertiesForKeys: keys, options: [])
        } catch {
            folder.unreadable = true
            work.listed(folder, children: [], fileCount: 0, fileBytes: 0, entries: 1, unreadable: true, deep: false)
            return
        }
        var children: [DiskFolder] = []
        var named: [DiskFile] = []
        var count = 0
        var bytes: Int64 = 0
        var deep = false
        var passedOver: [String] = []
        for entry in entries {
            guard let values = try? entry.resourceValues(forKeys: Set(keys)) else { continue }
            // A link is counted where it points, never here.
            if values.isSymbolicLink == true { continue }
            if values.isDirectory == true {
                // Named as the scan names it: the listing may say /private/var for /var.
                let child = (path as NSString).appendingPathComponent(entry.lastPathComponent)
                if excludedPaths.contains(child) { continue }
                if skipped.contains(child) {
                    passedOver.append(child)
                    continue
                }
                guard folder.depth + 1 <= work.limits.depth else {
                    deep = true
                    folder.unread = true
                    continue
                }
                let node = DiskFolder(name: entry.lastPathComponent, parent: folder)
                node.identity = work.identify(child)
                folder.children.append(node)
                if let device = node.identity?.device, let root = work.rootDevice, device != root {
                    // Another volume mounted here: a row, never walked.
                    node.otherVolume = true
                    node.settled = true
                    continue
                }
                children.append(node)
            } else {
                let size = Int64(values.totalFileAllocatedSize ?? values.fileAllocatedSize ?? 0)
                count += 1
                bytes += size
                if size >= keepMinimum {
                    let name = entry.lastPathComponent
                    named.append(DiskFile(name: name, size: size, identity: work.identify((path as NSString).appendingPathComponent(name))))
                } else {
                    folder.otherCount += 1
                    folder.otherBytes += size
                }
            }
        }
        named.sort { $0.size > $1.size }
        for file in named.dropFirst(filesPerFolder) {
            folder.otherCount += 1
            folder.otherBytes += file.size
        }
        folder.files = Array(named.prefix(filesPerFolder))
        folder.size = bytes
        folder.fileCount = count
        work.listed(folder, children: children, fileCount: count, fileBytes: bytes, entries: entries.count, unreadable: false, deep: deep, passedOver: passedOver)
    }

    /// A folder whose whole subtree is listed: its children added in, the
    /// small ones folded into "smaller items", the rest largest first.
    fileprivate static func settle(_ folder: DiskFolder) {
        guard !folder.settled else { return }
        folder.settled = true
        var kept: [DiskFolder] = []
        for child in folder.children {
            folder.size += child.size
            folder.fileCount += child.fileCount
            if child.unread { folder.unread = true }
            folder.unreadableBelow += child.unreadableBelow + (child.unreadable ? 1 : 0)
            if child.size >= keepMinimum || child.otherVolume || (child.unreadable && folder.parent == nil) {
                kept.append(child)
            } else {
                folder.otherCount += 1
                folder.otherBytes += child.size
            }
        }
        folder.children = kept.sorted { $0.size > $1.size }
    }

    /// After a stop: every folder not settled, children first. The depth
    /// bound keeps the recursion short.
    private static func settleRest(_ folder: DiskFolder) {
        guard !folder.settled else { return }
        for child in folder.children where !child.settled { settleRest(child) }
        if folder.pending > 0 || folder.size == 0 { folder.unread = true }
        settle(folder)
    }
}

// MARK: - What grew

/// Folder sizes from one scan, kept so the next one can say what changed:
/// sizes and paths relative to the scan's folder, nothing else.
package struct DiskSnapshot: Codable, Equatable, Sendable {
    package var date: Date
    /// By path relative to the scan's folder; "" is the folder itself.
    package var sizes: [String: Int64]

    /// Folders deeper than this aren't kept: their change shows at the
    /// folder above.
    package static let depth = 5

    package init(date: Date, sizes: [String: Int64]) {
        self.date = date
        self.sizes = sizes
    }

    package init(root: DiskFolder, date: Date = Date()) {
        var sizes: [String: Int64] = [:]
        func visit(_ folder: DiskFolder, _ relative: String, _ depth: Int) {
            sizes[relative] = folder.size
            guard depth < Self.depth else { return }
            for child in folder.children { visit(child, relative.isEmpty ? child.name : relative + "/" + child.name, depth + 1) }
        }
        visit(root, "", 0)
        self.init(date: date, sizes: sizes)
    }
}

/// A folder that grew or shrank between two scans.
package struct DiskChange: Identifiable, Equatable, Sendable {
    package var path: String
    package var size: Int64
    package var delta: Int64
    /// Not in the earlier scan at all.
    package var isNew: Bool
    package var id: String { path }
}

/// The scans kept for a folder, and the comparison. Pure but `load` and
/// `save`, which read and write `AppEnvironment.diskScansDirectory`.
package enum DiskHistory {
    /// Smaller moves are noise: caches and logs move this much daily.
    package static let threshold: Int64 = 100 * 1_048_576
    package static let keep = 8
    /// Compared with a scan at least this old when there is one, so two
    /// scans a minute apart still say what grew this week.
    package static let baselineAge: TimeInterval = 20 * 3600

    /// The file a folder's scans are kept in: named by a stable hash of
    /// its path (FNV-1a), never the path itself.
    package static func file(for root: String, in directory: URL) -> URL {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in (root as NSString).standardizingPath.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x100_0000_01b3
        }
        return directory.appendingPathComponent("bigfiles-\(String(hash, radix: 16)).json")
    }

    package static func load(for root: String, in directory: URL) -> [DiskSnapshot] {
        guard let data = try? Data(contentsOf: file(for: root, in: directory)) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return (try? decoder.decode([DiskSnapshot].self, from: data)) ?? []
    }

    package static func save(_ history: [DiskSnapshot], for root: String, in directory: URL) {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(Array(history.suffix(keep))) else { return }
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try? data.write(to: file(for: root, in: directory), options: .atomic)
    }

    /// The scan to compare with: the newest a day old or more, else the oldest.
    package static func baseline(in history: [DiskSnapshot], now: Date = Date()) -> DiskSnapshot? {
        history.last { now.timeIntervalSince($0.date) >= baselineAge } ?? history.first
    }

    /// Folders whose size moved by `threshold` or more, where it moved: a
    /// folder is left out when one child accounts for most of its change,
    /// so "Library +5 GB" doesn't crowd out "Library/Containers/Docker
    /// +4.8 GB". Largest growth first.
    package static func changes(root: DiskFolder, since baseline: DiskSnapshot) -> [DiskChange] {
        var out: [DiskChange] = []
        func delta(_ relative: String, _ folder: DiskFolder) -> Int64 { folder.size - (baseline.sizes[relative] ?? 0) }
        func visit(_ folder: DiskFolder, _ relative: String, _ depth: Int) {
            let mine = delta(relative, folder)
            let isNew = baseline.sizes[relative] == nil
            var explained = false
            if depth < DiskSnapshot.depth {
                for child in folder.children {
                    let childRelative = relative.isEmpty ? child.name : relative + "/" + child.name
                    let moved = delta(childRelative, child)
                    if abs(mine) >= threshold, moved.signum() == mine.signum(), abs(moved) * 5 >= abs(mine) * 4 { explained = true }
                    visit(child, childRelative, depth + 1)
                }
            }
            // A new folder inside a new folder is the same news twice.
            let parentNew = relative.contains("/") && baseline.sizes[(relative as NSString).deletingLastPathComponent] == nil
            if abs(mine) >= threshold, !explained, !(isNew && parentNew), !relative.isEmpty {
                out.append(DiskChange(path: relative, size: folder.size, delta: mine, isNew: isNew))
            }
        }
        visit(root, "", 0)
        return out.sorted { $0.delta > $1.delta }
    }
}
