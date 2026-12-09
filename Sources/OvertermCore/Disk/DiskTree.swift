import Foundation

/// One file a scan kept by name (1 MB or more), with its size on disk.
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

/// A folder of a scan, with the size of everything under it (Signalbox's
/// `DirNode`). A class: a Move to Trash takes the item's size off every
/// folder above it in place.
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
    /// Size (design 6.2): allocated bytes, a hard link once, a clone in full.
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
    /// The newest modification among the files under it (seconds since
    /// 1970); 0 when none was seen.
    package var newest: Double = 0
    /// Of its Size, what removing it alone would not give back: names of
    /// a hard-linked file outside it, clones outside it (design 7.4).
    /// Set by `DiskSizes.annotate` once the scan is whole.
    package var unfreed: Int64 = 0
    /// Its class inside a checkout (design 6.4); nil: not ruled.
    package var diskClass: DiskClass?
    var pending = 0
    var settled = false
    let depth: Int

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

    /// Frees (design 6.2): what removing exactly this folder would give
    /// back, at least — its Size less what is still referenced from
    /// outside it.
    package var frees: Int64 { max(0, size - unfreed) }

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

    /// The kept folders from this one down towards `target`, as far as
    /// the tree keeps them: the folder that holds `target` last. Empty
    /// when `target` is not under this one.
    package func chain(to target: String) -> [DiskFolder] {
        let mine = (path as NSString).pathComponents
        let theirs = (target as NSString).pathComponents
        guard theirs.count >= mine.count, Array(theirs.prefix(mine.count)) == mine else { return [] }
        var chain = [self]
        var folder = self
        for component in theirs.dropFirst(mine.count) {
            guard let next = folder.children.first(where: { $0.name == component }) else { break }
            chain.append(next)
            folder = next
        }
        return chain
    }

    /// An item gone from disk taken out, its size off every folder above
    /// it. False when the scan doesn't know it.
    @discardableResult
    package func remove(_ target: String, size: Int64) -> Bool {
        guard let parent = folder(at: (target as NSString).deletingLastPathComponent) else { return false }
        let name = (target as NSString).lastPathComponent
        var files = 1
        var unfreed: Int64 = 0
        if let at = parent.children.firstIndex(where: { $0.name == name }) {
            files = parent.children[at].fileCount
            unfreed = parent.children[at].unfreed
            parent.children.remove(at: at)
        } else if let at = parent.files.firstIndex(where: { $0.name == name }) {
            parent.files.remove(at: at)
        } else {
            return false
        }
        var folder: DiskFolder? = parent
        while let each = folder {
            each.size = max(0, each.size - size)
            each.unfreed = max(0, each.unfreed - unfreed)
            each.fileCount = max(0, each.fileCount - files)
            folder = each.parent
        }
        return true
    }

    /// Every kept folder under it, this one first: depth first, bounded by
    /// the tree the scan kept.
    package func forEach(_ body: (DiskFolder) -> Void) {
        body(self)
        for child in children { child.forEach(body) }
    }
}

/// What a scan found.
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
    /// What is shared with something else — hard links, clones — that
    /// Frees is computed from (design 7.3). Empty for a tree without any.
    package var shared = DiskSharedTable()
    /// Bytes by the root's direct entries, every one of them however small
    /// (Tab Info's "By folder").
    package var top: [String: Int64] = [:]
    /// Files and folders the walk met that iCloud holds, not this disk
    /// (`EDEADLK` under the materialise-off policy): counted as 0.
    package var dataless = 0

    package init(
        root: DiskFolder, unreadable: Int, partial: Bool, date: Date, passedOver: [String] = [], shared: DiskSharedTable = DiskSharedTable(),
        top: [String: Int64] = [:], dataless: Int = 0
    ) {
        self.root = root
        self.unreadable = unreadable
        self.partial = partial
        self.date = date
        self.passedOver = passedOver
        self.shared = shared
        self.top = top
        self.dataless = dataless
    }

    /// Frees can be said: the scan is whole and its tables weren't cut.
    package var freesKnown: Bool { !partial && !shared.overflow }
}

/// Sizes as Finder says them, and paths with `~`. Pure.
package enum DiskBytes {
    /// Finder's words for a size: decimal units, its own rounding.
    package static func text(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: max(bytes, 0), countStyle: .file)
    }

    /// A change: "+1.2 GB", "−300 MB".
    package static func delta(_ bytes: Int64) -> String {
        (bytes < 0 ? "−" : "+") + text(bytes == .min ? .max : abs(bytes))
    }

    /// `path` with `home` said as `~`.
    package static func tilde(_ path: String, home: String) -> String {
        if path == home { return "~" }
        let prefix = home.hasSuffix("/") ? home : home + "/"
        return path.hasPrefix(prefix) ? "~/" + path.dropFirst(prefix.count) : path
    }

    /// "frees about 4.9 GB", said only where it differs from the size by
    /// more than 5% (design 6.3); nil when it doesn't or isn't known.
    package static func frees(_ frees: Int64?, of size: Int64) -> String? {
        guard let frees, size > 0, Double(size - frees) > Double(size) * 0.05 else { return nil }
        return "frees about " + text(frees)
    }
}
