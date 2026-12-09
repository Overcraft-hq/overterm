import Foundation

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

    /// A root's kept scans, none older than What Grew keeps its
    /// checkpoints (90 days, `DiskCheckpoints.keepDays`).
    package static func load(for root: String, in directory: URL, now: Date = Date()) -> [DiskSnapshot] {
        guard let data = try? Data(contentsOf: file(for: root, in: directory)) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return ((try? decoder.decode([DiskSnapshot].self, from: data)) ?? []).filter { now.timeIntervalSince($0.date) <= DiskCheckpoints.keepDays }
    }

    /// The kept scans' files swept (D-14, stage 5): every one with
    /// `disk.history` off, else those untouched for 90 days — a folder
    /// scanned once is not remembered for ever. Only this folder's
    /// `bigfiles-*.json`; returns how many went.
    @discardableResult
    package static func sweep(in directory: URL, all: Bool, now: Date = Date()) -> Int {
        let files = FileManager.default
        guard let names = try? files.contentsOfDirectory(atPath: directory.path) else { return 0 }
        var gone = 0
        for name in names where name.hasPrefix("bigfiles-") && name.hasSuffix(".json") {
            let url = directory.appendingPathComponent(name)
            let modified = (try? files.attributesOfItem(atPath: url.path)[.modificationDate] as? Date) ?? now
            guard all || now.timeIntervalSince(modified) > DiskCheckpoints.keepDays else { continue }
            if (try? files.removeItem(at: url)) != nil { gone += 1 }
        }
        return gone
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
