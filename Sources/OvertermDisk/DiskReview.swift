import Foundation

/// A row a Move to Trash of a checkout's folders reviews (design 6.8): the
/// folder as it was listed, the checkout it is in, the scan that listed it
/// — whose shared table Frees is counted from — and its file count.
package struct DiskReviewRow: Equatable, Sendable {
    package var item: DiskReclaimItem
    package var checkout: String?
    /// The root of the scan that listed it.
    package var scanRoot: String
    package var files: Int?
    /// Its own Frees at the scan, alone; nil: not known.
    package var frees: Int64?
    /// When the scan that listed it read it: older than 10 minutes at the
    /// question, it is left out — Measure Again (6.8, check 6).
    package var scanned: Date?

    package init(item: DiskReclaimItem, checkout: String?, scanRoot: String, files: Int? = nil, frees: Int64? = nil, scanned: Date? = nil) {
        self.scanned = scanned
        self.item = item
        self.checkout = checkout
        self.scanRoot = scanRoot
        self.files = files
        self.frees = frees
    }
}

/// The review sheet's words and figures (design 6.8, 7.4): every row with
/// its checkout, class, Size and Frees; the totals, Frees over the
/// **union** of the rows — never the sum of their Frees —; the Trash said
/// every time. Pure.
package enum DiskReview {
    /// The rows with every one under another row taken out: it goes with
    /// that one, and is counted once.
    package static func outermost(_ rows: [DiskReviewRow]) -> [DiskReviewRow] {
        let paths = rows.map { DiskReclaimCheck.standard($0.item.path) }
        var kept: [DiskReviewRow] = []
        var seen: Set<String> = []
        for (row, path) in zip(rows, paths) {
            guard seen.insert(path).inserted else { continue }
            if paths.contains(where: { $0 != path && DiskReclaimCheck.isInside(path, $0) }) { continue }
            kept.append(row)
        }
        return kept
    }

    /// Size of the rows together: each once.
    package static func size(_ rows: [DiskReviewRow]) -> Int64? {
        var total: Int64 = 0
        for row in outermost(rows) {
            guard let size = row.item.size, !row.item.unreadWhole else { return nil }
            total += size
        }
        return total
    }

    /// Frees of the rows' union (7.4): within each scan, `DiskSizes` over
    /// that scan's table and all its rows together; across scans the
    /// figures added — a file linked or cloned across two scans reads as
    /// shared outside each, the answer that promises less. Nil: a scan's
    /// table isn't whole (`tables` lacks it), or a size isn't known.
    package static func frees(_ rows: [DiskReviewRow], tables: [String: DiskSharedTable]) -> Int64? {
        let rows = outermost(rows)
        var total: Int64 = 0
        for (root, members) in Dictionary(grouping: rows, by: \.scanRoot) {
            guard let table = tables[root], !table.overflow else { return nil }
            var size: Int64 = 0
            for member in members {
                guard let bytes = member.item.size, !member.item.unreadWhole else { return nil }
                size += bytes
            }
            total += DiskSizes.of(members.map(\.item.path), size: size, in: table).frees
        }
        return total
    }

    /// "14 folders in 6 checkouts · 41 GB · frees about 38 GB once the
    /// Trash is emptied".
    package static func totals(_ rows: [DiskReviewRow], frees: Int64?) -> String {
        let rows = outermost(rows)
        let checkouts = Set(rows.compactMap(\.checkout)).count
        var words = "\(rows.count) folder\(rows.count == 1 ? "" : "s")"
        if checkouts > 0 { words += " in \(checkouts) checkout\(checkouts == 1 ? "" : "s")" }
        words += " · " + (size(rows).map(DiskBytes.text) ?? "size not all read")
        words += " · " + (frees.map { "frees about \(DiskBytes.text($0)) once the Trash is emptied" } ?? "what it frees isn't known — files in it are shared too widely to count")
        return words
    }

    /// What a class says of how it comes back.
    package static func comesBack(_ item: DiskReclaimItem) -> String {
        let how = item.comesBack ?? item.diskClass?.comesBack ?? DiskClass.notRecognised.comesBack
        switch item.diskClass {
        case .dependencies?: return "Dependencies — they come back by \(how)."
        case .build?: return "Build output — it comes back by \(how)."
        default: return "\(item.diskClass?.title ?? "Not recognised")."
        }
    }

    /// One folder's question (6.8): what it is and how it comes back, its
    /// Size and files, what it frees and why less, once the Trash is emptied.
    package static func single(_ row: DiskReviewRow, frees: Int64?) -> String {
        var words = comesBack(row.item) + " "
        let size = row.item.size.map(DiskBytes.text) ?? "Its size"
        if let frees, let bytes = row.item.size, bytes - frees > max(bytes / 20, 0) {
            words += "\(size) here; \(DiskBytes.text(bytes - frees)) of it is shared with files outside it, so this frees about \(DiskBytes.text(frees))"
        } else {
            words += size
            if let files = row.files { words += " in \(files.formatted(.number.locale(Locale(identifier: "en_US")))) files" }
            words += frees.map { "; frees about \(DiskBytes.text($0))" } ?? "; what it frees isn't known"
        }
        return words + " once the Trash is emptied."
    }

    /// The review's lines: a row each (twenty, then counted), the totals,
    /// the Trash, and what was left out since the rows were ticked.
    package static func detail(_ rows: [DiskReviewRow], frees: Int64?, home: String, refused: [String] = []) -> String {
        let rows = outermost(rows)
        var lines: [String]
        if rows.count == 1, let row = rows.first {
            lines = [DiskBytes.tilde(row.item.path, home: home), "", single(row, frees: frees)]
        } else {
            lines = rows.prefix(20).map { row in
                var line = DiskBytes.tilde(row.item.path, home: home) + " — " + (row.item.diskClass?.title ?? "Not recognised")
                if let checkout = row.checkout { line += " in “\((checkout as NSString).lastPathComponent)”" }
                line += " · " + (row.item.size.map(DiskBytes.text) ?? "size not known")
                line += " · " + (row.frees.map { "frees about " + DiskBytes.text($0) } ?? "frees not known")
                return line
            }
            if rows.count > 20 { lines.append("…and \(rows.count - 20) more") }
            lines += ["", totals(rows, frees: frees) + "."]
        }
        lines.append("")
        lines.append(
            rows.count == 1
                ? "It goes to the Trash — nothing is freed until it is emptied, and it can be dragged back out until then. Nothing is deleted here."
                : "They go to the Trash — nothing is freed until it is emptied, and they can be dragged back out until then. Nothing is deleted here.")
        if rows.contains(where: { $0.item.diskClass == .dependencies }) {
            lines.append("Dependencies come back only with the network.")
        }
        if !refused.isEmpty { lines += ["", "Left out:"] + refused.prefix(10) }
        return lines.joined(separator: "\n")
    }
}
