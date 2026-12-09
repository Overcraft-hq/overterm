import Foundation

/// Walks a folder and ranks what is under it by size (Signalbox's Big
/// Files): the folders that add up, which the largest files alone miss.
/// The walk is `DiskWalk`'s — bounded by time, entries and depth, never a
/// link, never another device than its own (a row says so) — and it passes
/// over the folders macOS protects — Desktop, Documents, Downloads, iCloud
/// Drive, the apps' sandboxes and data — unless the scan starts inside
/// one. Called on a GCD queue, never a Swift-concurrency thread: it blocks
/// for as long as it walks.
package enum DiskScanner {
    package static let filesPerFolder = 30
    /// Smaller than this is counted, never kept.
    package static let keepMinimum: Int64 = 1_048_576

    package struct Limits: Sendable, Equatable {
        package var seconds: TimeInterval
        package var entries: Int
        package var depth: Int

        package init(seconds: TimeInterval = 180, entries: Int = 8_000_000, depth: Int = 48) {
            self.seconds = seconds
            self.entries = entries
            self.depth = depth
        }

        /// A checkout's or a cache's (design 7.2): 60 s and 2,000,000 entries.
        package static let checkout = Limits(seconds: 60, entries: 2_000_000, depth: 48)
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

    /// Scans `root`; nil when cancelled. A scan stopped by a bound is
    /// whole as far as it went (`partial`). `progress` is called from the
    /// walking thread with the files and bytes seen so far. `identify` is
    /// `lstat`'s device and inode; a test hands its own to put a folder on
    /// another device without mounting anything.
    package static func scan(
        root: String, home: String, limits: Limits = Limits(), identify: (@Sendable (String) -> DiskIdentity?)? = nil,
        isCancelled: @escaping @Sendable () -> Bool = { false }, progress: @escaping @Sendable (Int, Int64) -> Void = { _, _ in }
    ) -> DiskScanResult? {
        DiskWalk.scan(root: root, options: DiskWalk.Options(limits: limits, home: home, identify: identify), isCancelled: isCancelled, progress: progress)
    }

    /// A folder whose whole subtree is listed: its children added in, the
    /// small ones folded into "smaller items", the rest largest first.
    static func settle(_ folder: DiskFolder) {
        guard !folder.settled else { return }
        folder.settled = true
        var kept: [DiskFolder] = []
        for child in folder.children {
            folder.size += child.size
            folder.fileCount += child.fileCount
            folder.newest = max(folder.newest, child.newest)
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
}
