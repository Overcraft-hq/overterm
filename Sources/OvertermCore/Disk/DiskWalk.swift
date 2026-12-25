import Foundation

/// A size from the walk, without its tree: a cache's, Tab Info's agents'.
package struct DiskTotal: Equatable, Sendable {
    package var bytes: Int64
    package var files: Int
    /// The walk stopped at a bound: at least this much.
    package var partial: Bool
    /// Folders it couldn't list (macOS's privacy protection, mostly):
    /// at least this much too.
    package var unreadable = 0
    /// What removing every path walked would free: `bytes` but a file
    /// with names outside them (a hard link a project's `node_modules`
    /// holds — pnpm's store) — its blocks stay while any name does.
    package var frees: Int64

    package init(bytes: Int64, files: Int, partial: Bool, unreadable: Int = 0, frees: Int64? = nil) {
        self.bytes = bytes
        self.files = files
        self.partial = partial
        self.unreadable = unreadable
        self.frees = frees ?? bytes
    }
}

/// The one walk under every reader of sizes (design 7.2) — Big Files'
/// `DiskScanner`, the caches' `DiskSizer`, Tab Info's `DiskUsage`: `fts`,
/// physical (a link is an entry, never followed), one volume by device (a
/// folder on another is a row, not descended), the materialise-off policy
/// on its thread, bounded by time, entries and depth and checked with the
/// cancellation every 4,096 entries. Per file: `st_blocks` × 512 as its
/// size, a file of several names counted at its first name only; a folder's
/// clones found by one `getattrlistbulk` of its flags, and only those asked
/// their private size, clone id and clone count (3.13: the flag is set on
/// every clone, and asking every file would double the walk). Errors are
/// counted by kind, never swallowed. Blocking: called on a GCD queue,
/// never a Swift-concurrency thread.
package enum DiskWalk {
    package struct Options: Sendable {
        package var limits = DiskScanner.Limits()
        /// The home whose protected folders are passed over; nil: none.
        package var home: String?
        /// A test's own `lstat`, to put a folder on another device.
        package var identify: (@Sendable (String) -> DiskIdentity?)?
        /// Ask the file system which files are clones (Frees needs it).
        package var clones = true

        package init(limits: DiskScanner.Limits = DiskScanner.Limits(), home: String? = nil, identify: (@Sendable (String) -> DiskIdentity?)? = nil, clones: Bool = true) {
            self.limits = limits
            self.home = home
            self.identify = identify
            self.clones = clones
        }
    }

    /// `root` walked into a tree; nil when cancelled.
    package static func scan(
        root: String, options: Options = Options(), isCancelled: @escaping () -> Bool = { false }, progress: @escaping (Int, Int64) -> Void = { _, _ in }
    ) -> DiskScanResult? {
        DiskWalkThread.withoutMaterialising { walk(root: root, options: options, isCancelled: isCancelled, progress: progress) }
    }

    /// The size of `paths` together, a hard link once across them, and
    /// what removing them frees — a file only once all its names were
    /// seen under them (`DiskTotal.frees`); nil when none of them is there.
    package static func total(_ paths: [String], deadline: Date, maxEntries: Int = 2_000_000, isCancelled: @escaping () -> Bool = { false }) -> DiskTotal? {
        DiskWalkThread.withoutMaterialising {
            var total = DiskTotal(bytes: 0, files: 0, partial: false)
            var found = false
            var seen: [DiskSharedTable.InodeKey: LinkSeen] = [:]
            for path in paths {
                var info = stat()
                guard lstat(path, &info) == 0 else { continue }
                found = true
                if info.st_mode & S_IFMT != S_IFDIR {
                    total.bytes += Int64(info.st_blocks) * 512
                    total.files += 1
                    continue
                }
                let seconds = max(0, deadline.timeIntervalSinceNow)
                let limits = DiskScanner.Limits(seconds: seconds, entries: max(1, maxEntries - total.files), depth: 4_096)
                guard let result = walk(root: path, options: Options(limits: limits, clones: false), isCancelled: isCancelled, progress: { _, _ in }, seen: &seen)
                else { return nil }
                total.bytes += result.root.size
                total.files += result.root.fileCount
                total.unreadable += result.unreadable
                if result.partial {
                    total.partial = true
                    break
                }
            }
            // A file with a name the walk didn't meet stays on disk.
            let held = seen.values.reduce(Int64(0)) { $0 + ($1.names < $1.count ? $1.bytes : 0) }
            total.frees = max(0, total.bytes - held)
            return found ? total : nil
        }
    }

    private static func walk(root: String, options: Options, isCancelled: () -> Bool, progress: (Int, Int64) -> Void) -> DiskScanResult? {
        var seen: [DiskSharedTable.InodeKey: LinkSeen] = [:]
        return walk(root: root, options: options, isCancelled: isCancelled, progress: progress, seen: &seen)
    }

    private static func walk(
        root: String, options: Options, isCancelled: () -> Bool, progress: (Int, Int64) -> Void, seen: inout [DiskSharedTable.InodeKey: LinkSeen]
    ) -> DiskScanResult? {
        let start = (root as NSString).standardizingPath
        let rootFolder = DiskFolder(path: start)
        let skipped = options.home.map { DiskScanner.skipped(home: $0, root: start) } ?? []
        let limits = options.limits
        let deadline = Date().addingTimeInterval(limits.seconds)
        var shared = DiskSharedTable()
        var top: [String: Int64] = [:]
        var passedOver: [String] = []
        var unreadable = 0
        var dataless = 0
        var partial = false
        var entries = 0
        var bytes: Int64 = 0
        var files = 0
        var lastReport = Date.distantPast
        var rootDevice: Int64?

        // A folder being walked: its node, its clones by name, what it holds.
        struct Open {
            var folder: DiskFolder
            var clones: Set<String>
            var named: [DiskFile] = []
        }
        var stack: [Open] = []

        let path = strdup(start)
        defer { free(path) }
        var paths: [UnsafeMutablePointer<CChar>?] = [path, nil]
        guard let fts = fts_open(&paths, FTS_PHYSICAL | FTS_NOCHDIR | FTS_COMFOLLOW, nil) else { return nil }
        defer { fts_close(fts) }

        func close(_ open: Open) {
            let folder = open.folder
            var named = open.named
            named.sort { $0.size > $1.size }
            for file in named.dropFirst(DiskScanner.filesPerFolder) {
                folder.otherCount += 1
                folder.otherBytes += file.size
            }
            folder.files = Array(named.prefix(DiskScanner.filesPerFolder))
            DiskScanner.settle(folder)
            // The root's direct entries, folded or not, for "By folder".
            if folder.depth == 1 { top[folder.name, default: 0] += folder.size }
        }

        while let entry = fts_read(fts) {
            let info = Int32(entry.pointee.fts_info)
            let level = Int(entry.pointee.fts_level)
            entries += 1
            // Checked at the first entry too: a bound of no time is partial at once.
            if entries % 4_096 == 1 {
                if isCancelled() { return nil }
                if Date() >= deadline { partial = true }
                let now = Date()
                if now.timeIntervalSince(lastReport) > 0.2 {
                    lastReport = now
                    progress(files, bytes)
                }
            }
            if entries >= limits.entries { partial = true }
            if partial { break }
            switch info {
            case FTS_D:
                let current = String(cString: entry.pointee.fts_path)
                let status = entry.pointee.fts_statp.pointee
                let identity = options.identify?(current) ?? DiskIdentity(device: Int64(status.st_dev), inode: UInt64(status.st_ino))
                if level == 0 {
                    rootFolder.identity = identity
                    rootDevice = identity.device
                    stack.append(Open(folder: rootFolder, clones: options.clones ? cloneNames(in: current) : []))
                    continue
                }
                guard let parent = stack.last?.folder else {
                    fts_set(fts, entry, FTS_SKIP)
                    continue
                }
                if DiskScanner.excludedPaths.contains(current) {
                    fts_set(fts, entry, FTS_SKIP)
                    continue
                }
                if skipped.contains(current) {
                    passedOver.append(current)
                    fts_set(fts, entry, FTS_SKIP)
                    continue
                }
                if level > limits.depth {
                    parent.unread = true
                    partial = true
                    fts_set(fts, entry, FTS_SKIP)
                    continue
                }
                let node = DiskFolder(name: (current as NSString).lastPathComponent, parent: parent)
                node.identity = identity
                parent.children.append(node)
                if let rootDevice, identity.device != rootDevice {
                    // Another volume mounted here: a row, never walked.
                    node.otherVolume = true
                    node.settled = true
                    fts_set(fts, entry, FTS_SKIP)
                    continue
                }
                stack.append(Open(folder: node, clones: options.clones ? cloneNames(in: current) : []))
            case FTS_DP:
                guard stack.count == level + 1, let open = stack.popLast() else { continue }
                close(open)
            case FTS_DNR:
                // Listed in preorder, then refused: the same node, unreadable.
                if entry.pointee.fts_errno == EDEADLK { dataless += 1 } else { unreadable += 1 }
                if stack.count == level + 1, let open = stack.popLast() {
                    open.folder.unreadable = true
                    close(open)
                } else if let parent = stack.last?.folder {
                    let node = DiskFolder(name: (String(cString: entry.pointee.fts_path) as NSString).lastPathComponent, parent: parent)
                    node.unreadable = true
                    node.settled = true
                    parent.children.append(node)
                } else if level == 0 {
                    rootFolder.unreadable = true
                }
            case FTS_F, FTS_DEFAULT:
                guard let open = stack.last else { continue }
                let status = entry.pointee.fts_statp.pointee
                var size = Int64(status.st_blocks) * 512
                files += 1
                open.folder.fileCount += 1
                open.folder.newest = max(open.folder.newest, Double(status.st_mtimespec.tv_sec))
                if status.st_nlink > 1, status.st_mode & S_IFMT == S_IFREG {
                    let key = DiskSharedTable.InodeKey(device: Int64(status.st_dev), inode: UInt64(status.st_ino))
                    seen[key, default: LinkSeen(names: 0, count: Int(status.st_nlink), bytes: size)].names += 1
                    let first = seen[key]?.names == 1
                    shared.link(key, bytes: size, count: Int(status.st_nlink), folder: open.folder.path)
                    if !first { size = 0 }
                } else if !open.clones.isEmpty, open.clones.contains(fileName(entry)) {
                    let current = String(cString: entry.pointee.fts_path)
                    if let facts = cloneFacts(current), facts.count > 0 {
                        shared.clone(
                            facts.id, count: facts.count,
                            member: DiskSharedTable.Clone(folder: open.folder.path, bytes: size, privateBytes: min(size, facts.privateBytes), whole: facts.whole))
                    }
                }
                bytes += size
                open.folder.size += size
                if level == 1 {
                    top[fileName(entry), default: 0] += size
                }
                if size >= DiskScanner.keepMinimum {
                    var named = stack[stack.count - 1].named
                    named.append(DiskFile(name: fileName(entry), size: size, identity: DiskIdentity(device: Int64(status.st_dev), inode: UInt64(status.st_ino))))
                    stack[stack.count - 1].named = named
                } else {
                    open.folder.otherCount += 1
                    open.folder.otherBytes += size
                }
            case FTS_NS:
                if entry.pointee.fts_errno == EDEADLK { dataless += 1 } else { unreadable += 1 }
            case FTS_ERR:
                unreadable += 1
            default:
                // Links (never followed), cycles, dot entries.
                continue
            }
        }
        // Stopped by a bound: what was left open settled as it is, the
        // deepest first, so every size above it adds up.
        while let open = stack.popLast() {
            if partial { open.folder.unread = true }
            close(open)
        }
        guard !isCancelled() else { return nil }
        progress(rootFolder.fileCount, rootFolder.size)
        let result = DiskScanResult(
            root: rootFolder, unreadable: unreadable, partial: partial, date: Date(), passedOver: passedOver.sorted(), shared: shared, top: top, dataless: dataless)
        if !shared.isEmpty { DiskSizes.annotate(rootFolder, with: shared) }
        return result
    }

    /// A file of several names met by the walk: how many of its names,
    /// how many it has, and its bytes.
    struct LinkSeen {
        var names: Int
        var count: Int
        var bytes: Int64
    }

    private static func fileName(_ entry: UnsafeMutablePointer<FTSENT>) -> String {
        String(cString: entry.pointee.fts_path).split(separator: "/", omittingEmptySubsequences: true).last.map(String.init) ?? ""
    }

    /// The names in `folder` that may share blocks with another file
    /// (`EF_MAY_SHARE_BLOCKS`), in one `getattrlistbulk` of the folder:
    /// usually none.
    package static func cloneNames(in folder: String) -> Set<String> {
        let descriptor = open(folder, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
        guard descriptor >= 0 else { return [] }
        defer { Darwin.close(descriptor) }
        var list = attrlist()
        list.bitmapcount = u_short(ATTR_BIT_MAP_COUNT)
        list.commonattr = attrgroup_t(ATTR_CMN_RETURNED_ATTRS) | attrgroup_t(ATTR_CMN_NAME) | attrgroup_t(ATTR_CMN_OBJTYPE)
        list.forkattr = attrgroup_t(ATTR_CMNEXT_EXT_FLAGS)
        let capacity = 128 * 1_024
        let buffer = UnsafeMutableRawPointer.allocate(byteCount: capacity, alignment: 8)
        defer { buffer.deallocate() }
        var names = Set<String>()
        while true {
            let count = getattrlistbulk(descriptor, &list, buffer, capacity, UInt64(FSOPT_ATTR_CMN_EXTENDED))
            guard count > 0 else { break }
            var cursor = buffer
            for _ in 0..<count {
                let length = Int(cursor.loadUnaligned(as: UInt32.self))
                var field = cursor + 4
                let returned = field.loadUnaligned(as: attribute_set_t.self)
                field += MemoryLayout<attribute_set_t>.size
                var name = ""
                if returned.commonattr & attrgroup_t(ATTR_CMN_NAME) != 0 {
                    let reference = field.loadUnaligned(as: attrreference_t.self)
                    name = String(cString: (field + Int(reference.attr_dataoffset)).assumingMemoryBound(to: CChar.self))
                    field += MemoryLayout<attrreference_t>.size
                }
                var type: UInt32 = 0
                if returned.commonattr & attrgroup_t(ATTR_CMN_OBJTYPE) != 0 {
                    type = field.loadUnaligned(as: UInt32.self)
                    field += 4
                }
                if returned.forkattr & attrgroup_t(ATTR_CMNEXT_EXT_FLAGS) != 0, type == UInt32(VREG.rawValue) {
                    let flags = field.loadUnaligned(as: UInt64.self)
                    if flags & UInt64(EF_MAY_SHARE_BLOCKS) != 0 { names.insert(name) }
                }
                cursor += length
            }
        }
        return names
    }

    /// A clone's private size, clone id, clone count and whether it shares
    /// all its blocks; nil when the file system doesn't say.
    package static func cloneFacts(_ path: String) -> (privateBytes: Int64, id: UInt64, count: Int, whole: Bool)? {
        var list = attrlist()
        list.bitmapcount = u_short(ATTR_BIT_MAP_COUNT)
        list.commonattr = attrgroup_t(ATTR_CMN_RETURNED_ATTRS)
        list.forkattr = attrgroup_t(ATTR_CMNEXT_PRIVATESIZE | ATTR_CMNEXT_CLONEID | ATTR_CMNEXT_EXT_FLAGS | ATTR_CMNEXT_CLONE_REFCNT)
        var buffer = [UInt8](repeating: 0, count: 128)
        let read = buffer.withUnsafeMutableBytes { raw in
            getattrlist(path, &list, raw.baseAddress, raw.count, UInt32(FSOPT_ATTR_CMN_EXTENDED | FSOPT_NOFOLLOW))
        }
        guard read == 0 else { return nil }
        return buffer.withUnsafeBytes { raw -> (Int64, UInt64, Int, Bool)? in
            var field = raw.baseAddress! + 4
            let returned = field.loadUnaligned(as: attribute_set_t.self)
            field += MemoryLayout<attribute_set_t>.size
            var privateBytes: Int64 = 0
            var id: UInt64 = 0
            var flags: UInt64 = 0
            var count: UInt32 = 0
            if returned.forkattr & attrgroup_t(ATTR_CMNEXT_PRIVATESIZE) != 0 {
                privateBytes = field.loadUnaligned(as: Int64.self)
                field += 8
            }
            if returned.forkattr & attrgroup_t(ATTR_CMNEXT_CLONEID) != 0 {
                id = field.loadUnaligned(as: UInt64.self)
                field += 8
            }
            if returned.forkattr & attrgroup_t(ATTR_CMNEXT_EXT_FLAGS) != 0 {
                flags = field.loadUnaligned(as: UInt64.self)
                field += 8
            }
            if returned.forkattr & attrgroup_t(ATTR_CMNEXT_CLONE_REFCNT) != 0 {
                count = field.loadUnaligned(as: UInt32.self)
            } else {
                return nil
            }
            return (privateBytes, id, Int(count), flags & UInt64(EF_SHARES_ALL_BLOCKS) != 0)
        }
    }
}
