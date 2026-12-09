import Foundation

/// What Disk's agents' tools answer (docs/design/disk/analysis.md, 8.2–8.5),
/// pure: plain text, bounded, every path relative to the pane's checkout and
/// the checkout by its folder's name — never an absolute path, never the
/// home's name —, every string through `Secrets` before it leaves. Sizes,
/// counts, classes and ages; no file's content, none is read.
package enum DiskAgentText {
    /// An answer's most characters: a few kilobytes.
    package static let limit = 8_000
    /// Folders listed by default, and at most.
    package static let defaultFolders = 20
    package static let maxFolders = 100

    /// The answers' last line: nothing an agent asked removed anything.
    package static let readOnly = "Nothing here was removed. Ask the person to free space: Disk (View ▸ Disk) offers it."

    /// A folder inside the checkout, as `disk_checkout` lists it.
    package struct Folder: Equatable, Sendable {
        /// Relative to the checkout: "web/.next".
        package var relative: String
        package var diskClass: DiskClass
        package var bytes: Int64
        /// What removing it frees; nil: not known.
        package var frees: Int64?

        package init(relative: String, diskClass: DiskClass, bytes: Int64, frees: Int64? = nil) {
            self.relative = relative
            self.diskClass = diskClass
            self.bytes = bytes
            self.frees = frees
        }
    }

    /// The pane's checkout as a reading has it.
    package struct Checkout: Equatable, Sendable {
        /// The checkout's folder's name.
        package var name: String
        package var size: Int64
        package var frees: Int64?
        package var partial: Bool
        /// Source and git (State said with it), and Other — each a total.
        package var source: Int64
        package var other: Int64
        /// Build output, Dependencies, Cache and Other's folders, any order.
        package var folders: [Folder]
        /// How old the reading is, in seconds; nil: just read.
        package var age: TimeInterval?

        package init(
            name: String, size: Int64, frees: Int64?, partial: Bool, source: Int64 = 0, other: Int64 = 0, folders: [Folder] = [], age: TimeInterval? = nil
        ) {
            self.name = name
            self.size = size
            self.frees = frees
            self.partial = partial
            self.source = source
            self.other = other
            self.folders = folders
            self.age = age
        }
    }

    /// A worktree of the pane's repository, as `disk_worktrees` lists it.
    package struct Worktree: Equatable, Sendable {
        /// Its branch, else its folder's name.
        package var name: String
        package var isMain: Bool
        /// The calling pane's own.
        package var isYours: Bool
        package var size: Int64?
        package var frees: Int64?
        package var partial: Bool
        package var used: Date?
        /// Why it counts as merged; nil: not merged.
        package var merged: String?
        package var tabOpen: Bool
        /// An agent made it ("Claude"), as its path or task says.
        package var agent: String?

        package init(
            name: String, isMain: Bool, isYours: Bool = false, size: Int64? = nil, frees: Int64? = nil, partial: Bool = false, used: Date? = nil,
            merged: String? = nil, tabOpen: Bool = false, agent: String? = nil
        ) {
            self.name = name
            self.isMain = isMain
            self.isYours = isYours
            self.size = size
            self.frees = frees
            self.partial = partial
            self.used = used
            self.merged = merged
            self.tabOpen = tabOpen
            self.agent = agent
        }
    }

    // MARK: disk_free

    /// The volume of the pane's checkout: available, total, purgeable,
    /// whether it is under the low-space line, and the tab's disk note.
    package static func free(volume: String?, space: DiskSpace?, thresholdGB: Double, tabNote: String?) -> String {
        guard let space else {
            return scrub("The volume your checkout is on couldn't be read just now: ask again in a moment.\n" + readOnly)
        }
        var line = (volume.map { $0 + ": " } ?? "") + "\(bytes(space.free)) available of \(bytes(space.total))"
        if let purgeable = space.purgeable { line += " (about \(bytes(purgeable)) of it purgeable)" }
        line += "."
        let threshold = "\(Int(thresholdGB.rounded())) GB"
        switch DiskLevel.of(free: space.free, thresholdGB: thresholdGB) {
        case .ok: line += " Above the low-space line (\(threshold))."
        case .low: line += " Under the low-space line (\(threshold))."
        case .critical: line += " Under half the low-space line (\(threshold)): builds and installs may fail with \"No space left on device\"."
        }
        var lines = [line]
        lines.append("This tab: " + (tabNote ?? "no command here has failed for want of space."))
        lines.append("disk_checkout says what in your checkout a build or an install brings back. " + readOnly)
        return scrub(lines.joined(separator: "\n"))
    }

    // MARK: disk_checkout

    /// The checkout by class, its folders largest first with what brings
    /// each back; `scope` (relative) narrows to the folders inside it;
    /// `limit` folders at most. `measuring`: a read is still going.
    package static func checkout(_ checkout: Checkout?, name: String, scope: String? = nil, limit: Int = defaultFolders, measuring: Bool = false) -> String {
        guard let checkout else {
            return scrub(
                "\(name) is still being measured — it has many files, or the disk is slow: ask again in a moment. Until then, folders a build or an install makes are the usual place to look.\n"
                    + readOnly)
        }
        let limit = min(max(limit, 1), maxFolders)
        let at = checkout.partial ? "≥ " : ""
        var lines: [String] = []
        var head = "\(checkout.name): \(at)\(bytes(checkout.size))"
        if checkout.partial {
            head += " — the read stopped at its bound: at least this much, and what removing it frees isn't known."
        } else if let frees = checkout.frees {
            head += ", removing it all frees about \(bytes(frees))."
        } else {
            head += "; what removing it all frees isn't known (other checkouts inside it, or too many shared files)."
        }
        if let age = checkout.age, age >= 5 { head += " Read \(Int(age)) s ago." }
        if measuring { head += " Being measured again now." }
        lines.append(head)
        let scope = scope.map(clean).flatMap { $0.isEmpty ? nil : $0 }
        var folders = checkout.folders
        if let scope {
            folders = folders.filter { $0.relative == scope || $0.relative.hasPrefix(scope + "/") }
            lines.append("Only what is inside \(scope)/:")
        }
        var listed = 0
        for diskClass in [DiskClass.build, .dependencies, .cache, .notRecognised] {
            let mine = folders.filter { $0.diskClass == diskClass }.sorted { $0.bytes > $1.bytes }
            guard !mine.isEmpty else { continue }
            let room = max(0, limit - listed)
            guard room > 0 else { break }
            let shown = mine.prefix(room)
            listed += shown.count
            let said = shown.map { folder -> String in
                var words = "\(folder.relative)/ \(bytes(folder.bytes))"
                if let frees = folder.frees, folder.bytes > 0, Double(folder.bytes - frees) > Double(folder.bytes) * 0.05 {
                    words += " — frees about \(bytes(frees)), the rest is shared with files outside it (a package store, clones)"
                }
                return words
            }
            var line = title(diskClass) + ": " + said.joined(separator: "; ")
            if mine.count > shown.count { line += "; and \(mine.count - shown.count) more" }
            lines.append(line)
        }
        if scope == nil {
            if checkout.source > 0 { lines.append("Source and git: \(bytes(checkout.source))") }
            if checkout.other > 0, !folders.contains(where: { $0.diskClass == .notRecognised }) {
                lines.append("Other, not recognised: \(bytes(checkout.other))")
            }
        } else if listed == 0 {
            lines.append("No build output, dependencies or caches Overterm recognises there.")
        }
        lines.append(readOnly)
        return scrub(lines.joined(separator: "\n"))
    }

    /// A class's words, with what brings it back.
    package static func title(_ diskClass: DiskClass) -> String {
        switch diskClass {
        case .build: "Build output (a build makes it again)"
        case .dependencies: "Dependencies (an install downloads them again, needs the network)"
        case .cache: "Cache (the tool makes it again as it needs it)"
        case .notRecognised: "Other, not recognised (nothing says it comes back)"
        case .state: "State (kept nowhere else)"
        case .source: "Source and git"
        }
    }

    /// A relative path as an agent may give it: no leading `./` or `/`,
    /// no trailing `/`. Nil: it leaves the checkout (`..`, `~`).
    package static func relative(_ path: String) -> String? {
        let cleaned = clean(path)
        let parts = cleaned.split(separator: "/", omittingEmptySubsequences: true)
        guard !parts.contains(".."), !cleaned.hasPrefix("~") else { return nil }
        return parts.filter { $0 != "." }.joined(separator: "/")
    }

    private static func clean(_ path: String) -> String {
        var path = path.trimmingCharacters(in: .whitespacesAndNewlines)
        while path.hasPrefix("./") { path.removeFirst(2) }
        while path.hasPrefix("/") { path.removeFirst() }
        while path.hasSuffix("/") { path.removeLast() }
        return path == "." ? "" : path
    }

    // MARK: disk_worktrees

    /// The repository's worktrees by name: Size, Frees, last used, merged,
    /// whether a tab is open — no folder of another checkout named.
    package static func worktrees(repository: String, _ rows: [Worktree], now: Date = Date()) -> String {
        guard !rows.isEmpty else {
            return scrub("Your checkout isn't one Overterm knows as a repository's worktree: no worktrees to list.\n" + readOnly)
        }
        var lines = ["Worktrees of \(repository) (\(rows.count)):"]
        for row in rows {
            var words = row.name
            var marks: [String] = []
            if row.isMain { marks.append("main checkout") }
            if row.isYours { marks.append("yours") }
            if let agent = row.agent { marks.append("made by \(agent)") }
            if !marks.isEmpty { words += " (" + marks.joined(separator: ", ") + ")" }
            if let size = row.size {
                words += ": " + (row.partial ? "≥ " : "") + bytes(size)
                if let frees = row.frees, !row.partial { words += ", frees about \(bytes(frees))" }
            } else {
                words += ": not measured yet"
            }
            if let used = row.used { words += ", used " + ago(used, now: now) }
            if let merged = row.merged { words += ", merged (\(merged))" }
            words += row.tabOpen ? ", a tab is open in it" : ", no tab open"
            lines.append(words)
        }
        lines.append(
            "The repository's .git is counted once, with the main checkout. Removing a worktree is the person's: Remove Worktree… in Overterm, asked. "
                + readOnly)
        return scrub(lines.joined(separator: "\n"))
    }

    /// "today", "3 d ago".
    package static func ago(_ date: Date, now: Date = Date()) -> String {
        let days = Int(max(0, now.timeIntervalSince(date)) / 86_400)
        return days == 0 ? "today" : days == 1 ? "yesterday" : "\(days) d ago"
    }

    // MARK: Out

    /// A size in the same words every time, whatever the Mac's locale —
    /// an agent reads "14.2 GB", never "14,2 GB": decimal units, one
    /// decimal from MB up, ".0" dropped.
    package static func bytes(_ count: Int64) -> String {
        let count = max(count, 0)
        if count < 1_000 { return "\(count) bytes" }
        if count < 1_000_000 { return "\(Int((Double(count) / 1_000).rounded())) KB" }
        let units: [(Double, String)] = [(1e12, "TB"), (1e9, "GB"), (1e6, "MB")]
        let (scale, unit) = units.first { Double(count) >= $0.0 * 0.9995 } ?? (1e6, "MB")
        var number = String(format: "%.1f", Double(count) / scale)
        if number.hasSuffix(".0") { number.removeLast(2) }
        return number + " " + unit
    }

    /// What leaves for an agent: credentials and token shapes masked,
    /// capped at `limit`.
    package static func scrub(_ text: String) -> String {
        var text = Secrets.maskTokens(in: Secrets.scrubCredentials(text)).text
        if text.count > limit { text = String(text.prefix(limit)) + "\n… cut at \(limit) characters." }
        return text
    }
}

/// A command that failed for want of space (design 6.9, stage 4), pure:
/// a pane's command ended with a failure **and** its volume is under 1 GB
/// or its last lines on screen say so. The screen is read only on that
/// signal — a failed command's end.
package enum DiskFailure {
    /// Under this much available, any failure is taken as the disk's.
    package static let availableLine: Int64 = 1_000_000_000
    /// How many of the screen's last lines are looked at.
    package static let lines = 40

    /// What a tool says when the disk is full.
    package static func says(_ screen: String) -> Bool {
        // The last lines written: a screen's blank rows below them left out.
        var rows = screen.split(separator: "\n", omittingEmptySubsequences: false)
        let blank = CharacterSet.whitespacesAndNewlines.union(.controlCharacters)
        while let last = rows.last, last.unicodeScalars.allSatisfy(blank.contains) { rows.removeLast() }
        let tail = rows.suffix(lines).joined(separator: "\n").lowercased()
        return tail.contains("no space left on device") || tail.contains("enospc") || tail.contains("errno 28")
    }

    /// Whether a command that ended with `exit` failed for want of space:
    /// `screen` asked only when the figure alone doesn't say so.
    package static func caused(exit: Int?, available: Int64?, screen: () -> String?) -> Bool {
        guard let exit, exit != 0 else { return false }
        if let available, available < availableLine { return true }
        return screen().map(says) ?? false
    }

    /// The pane header's label: "disk full — 180 MB".
    package static func label(available: Int64?) -> String {
        "disk full" + (available.map { " — " + DiskAgentText.bytes($0) } ?? "")
    }

    /// The tab's note: "disk full — 180 MB available".
    package static func note(available: Int64?) -> String {
        "disk full" + (available.map { " — " + DiskAgentText.bytes($0) + " available" } ?? "")
    }
}

/// One notification a crossing (design 6.9): a volume going under the
/// line is told once, and again only after it has been above it. Pure.
package struct DiskLowCrossings: Equatable, Sendable {
    /// Volumes under the line, told.
    package private(set) var under: Set<String> = []

    package init() {}

    /// `volume` now at `level`: true when it just went under the line.
    package mutating func update(_ volume: String, level: DiskLevel) -> Bool {
        if level == .ok {
            under.remove(volume)
            return false
        }
        return under.insert(volume).inserted
    }
}
