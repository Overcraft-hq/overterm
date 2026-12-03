import Foundation

/// The composer's Draft (GIT-N4): a commit message written here, from what
/// the app already knows — why the agent made each change it is about to commit
/// (`DiffModel.reasons`, the cards' strips) and how this repository writes
/// its subjects (the last commits': `area: what changed` or not, the case,
/// a full stop). Nothing leaves the machine and no agent is asked: the
/// draft is a start, edited before Commit. Pure.
package enum CommitDraftWriter {
    /// A commit of the repository's recent history: its subject and the
    /// files it touched.
    package struct RecentCommit: Equatable, Sendable {
        package let subject: String
        package let files: [String]

        package init(subject: String, files: [String]) {
            self.subject = subject
            self.files = files
        }
    }

    /// How the repository writes its subjects, by what most of the last
    /// ones do.
    package struct Style: Equatable, Sendable {
        /// `area: what changed`.
        package var areaPrefixed = false
        /// The words after the area (or the subject) start in lower case.
        package var lowercase = false
        /// A full stop at the end.
        package var period = false

        package init(areaPrefixed: Bool = false, lowercase: Bool = false, period: Bool = false) {
            self.areaPrefixed = areaPrefixed
            self.lowercase = lowercase
            self.period = period
        }
    }

    /// The last commits read, merges left out: enough to see a habit, few
    /// enough to read on a press.
    package static let recentCount = 30
    /// Files a commit is counted by at most: one that touched thousands
    /// says nothing about where an area lives.
    package static let filesPerCommit = 50
    /// Commits seen before a habit is one.
    package static let minimumForStyle = 3

    /// NUL-separated (`-z`): the file names as git has them, never quoted,
    /// so they compare byte for byte with the changed files' paths.
    package static var logArguments: [String] {
        ["log", "-n", "\(recentCount)", "--no-merges", "--no-show-signature", "-z", "--format=%x1e%s", "--name-only"]
    }

    /// `logArguments`' output: a record separator, the subject, a NUL, a
    /// newline, then the files, each ended by a NUL.
    package static func parseLog(_ text: String) -> [RecentCommit] {
        text.split(separator: "\u{1E}").compactMap { record in
            var parts = record.split(separator: "\u{0}", omittingEmptySubsequences: false).map(String.init)
            guard !parts.isEmpty else { return nil }
            let subject = parts.removeFirst().trimmingCharacters(in: .whitespacesAndNewlines)
            guard !subject.isEmpty else { return nil }
            if let first = parts.first, first.hasPrefix("\n") { parts[0] = String(first.dropFirst()) }
            return RecentCommit(subject: subject, files: Array(parts.filter { !$0.isEmpty }.prefix(filesPerCommit)))
        }
    }

    /// A subject's area, `terminal` of `terminal: what changed`: a short
    /// word (paths and dots allowed), then ": " and the text.
    package static func area(of subject: String) -> String? {
        guard let colon = subject.range(of: ": ") else { return nil }
        let area = subject[..<colon.lowerBound]
        guard (1...30).contains(area.count), let first = area.first, first.isLetter || first.isNumber,
            area.allSatisfy({ $0.isLetter || $0.isNumber || "_-./".contains($0) }),
            !subject[colon.upperBound...].trimmingCharacters(in: .whitespaces).isEmpty
        else { return nil }
        return String(area)
    }

    package static func style(of subjects: [String]) -> Style {
        guard subjects.count >= minimumForStyle else { return Style() }
        let prefixed = subjects.filter { area(of: $0) != nil }.count * 5 >= subjects.count * 3
        let texts = subjects.map { subject -> String in
            guard prefixed, let area = area(of: subject) else { return subject }
            return String(subject.dropFirst(area.count + 2))
        }
        let starts = texts.compactMap { $0.first }.filter(\.isLetter)
        let lower = starts.filter(\.isLowercase).count * 2 > starts.count
        let period = texts.filter { $0.hasSuffix(".") }.count * 2 > texts.count
        return Style(areaPrefixed: prefixed, lowercase: lower, period: period)
    }

    /// The area the recent commits gave the files most like these: for each
    /// file, the areas of the commits whose files share the most folders
    /// with it (the same file counts most) get its vote; most votes win, the
    /// newest a tie. Else the files' common folder's name; else none.
    package static func area(for paths: [String], recent: [RecentCommit]) -> String? {
        var votes: [String: (count: Int, newest: Int)] = [:]
        for path in paths {
            var best = 0
            var areas: [(area: String, order: Int)] = []
            for (order, commit) in recent.enumerated() {
                guard let area = area(of: commit.subject) else { continue }
                let score = commit.files.map { shared(path, $0) }.max() ?? 0
                guard score > 0, score >= best else { continue }
                if score > best { areas = [] }
                best = score
                areas.append((area, order))
            }
            for area in Set(areas.map(\.area)) {
                let order = areas.first { $0.area == area }?.order ?? 0
                let old = votes[area]
                votes[area] = ((old?.count ?? 0) + 1, min(old?.newest ?? order, order))
            }
        }
        if let best = votes.max(by: { $0.value.count != $1.value.count ? $0.value.count < $1.value.count : $0.value.newest > $1.value.newest }) {
            return best.key
        }
        let folders = paths.map { Array($0.split(separator: "/").dropLast()) }
        guard var common = folders.first else { return nil }
        for folder in folders.dropFirst() {
            common = Array(zip(common, folder).prefix { $0 == $1 }.map(\.0))
        }
        return common.last.map { $0.lowercased() }
    }

    /// Folders two paths share from the top, and one more for the same file.
    private static func shared(_ a: String, _ b: String) -> Int {
        if a == b { return a.split(separator: "/").count + 1 }
        let left = a.split(separator: "/").dropLast()
        let right = b.split(separator: "/").dropLast()
        return zip(left, right).prefix { $0 == $1 }.count
    }

    /// The draft for these files: the reason most of them were changed for
    /// as the subject, in the repository's style; the other reasons below
    /// it, a line each with its files. No reason at all: "update" and the
    /// files.
    package static func draft(files paths: [String], reasons: [String: [AgentEdit]], recent: [RecentCommit]) -> String {
        guard !paths.isEmpty else { return "" }
        let style = style(of: recent.map(\.subject))
        // Each file's newest reason, as a subject, with the files it covers.
        var groups: [(message: String, files: [String], newest: Date)] = []
        for path in paths {
            guard let edit = reasons[path]?.first, let text = edit.reason?.text else { continue }
            let message = ReasonGroups.message(text)
            guard !message.isEmpty else { continue }
            let time = edit.time ?? .distantPast
            if let index = groups.firstIndex(where: { $0.message == message }) {
                groups[index].files.append(path)
                groups[index].newest = max(groups[index].newest, time)
            } else {
                groups.append((message, [path], time))
            }
        }
        groups.sort { $0.files.count != $1.files.count ? $0.files.count > $1.files.count : $0.newest > $1.newest }

        let what = groups.first?.message ?? update(paths)
        var prefix = ""
        if style.areaPrefixed, let area = area(for: paths, recent: recent) { prefix = area + ": " }
        var subject = cased(what, lowercase: style.lowercase)
        let room = ReasonGroups.subjectLength - prefix.count - (style.period ? 1 : 0)
        if subject.count > room {
            let cut = subject.prefix(max(room, 1))
            subject = cut.lastIndex(of: " ").map { String(cut[..<$0]) } ?? String(cut)
        }
        while let last = subject.last, ".:;,".contains(last) { subject.removeLast() }
        subject = prefix + subject + (style.period ? "." : "")

        let rest = groups.dropFirst().map { "- \(cased($0.message, lowercase: style.lowercase)) (\(listed($0.files)))" }
        return rest.isEmpty ? subject : subject + "\n\n" + rest.joined(separator: "\n")
    }

    /// No reason to go by: what is changed, named.
    private static func update(_ paths: [String]) -> String {
        "Update " + listed(paths)
    }

    /// Up to two file names, else how many.
    private static func listed(_ paths: [String]) -> String {
        let names = paths.map { ($0 as NSString).lastPathComponent }
        switch names.count {
        case 1: return names[0]
        case 2: return "\(names[0]) and \(names[1])"
        default: return "\(names.count) files"
        }
    }

    /// The first word lowered or raised to the repository's habit — a plain
    /// word only: a name (`README`, `fooBar`, `a.txt`) is kept as it is.
    package static func cased(_ text: String, lowercase: Bool) -> String {
        let first = text.prefix { $0 != " " }
        guard let head = first.first, first.allSatisfy(\.isLetter), first.dropFirst().allSatisfy(\.isLowercase) else { return text }
        let changed = lowercase ? head.lowercased() : head.uppercased()
        return changed + text.dropFirst()
    }
}
