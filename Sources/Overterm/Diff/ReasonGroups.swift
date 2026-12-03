import Foundation

/// The changes pane's By Reason (GIT-N3): what is not staged yet, hunk by
/// hunk, under the reason the agent gave for the edit that made it — so one
/// reason can be staged and committed alone, its message filled in.
///
/// A hunk goes to the newest edit whose lines it touches. An edit's lines
/// are where its patch put them then (`AgentEdit.hunks`, context
/// included), moved by the edits that came after it in the same file —
/// approximate: an edit by hand, or one the transcript keeps no patch for
/// (a subagent's), isn't counted. A file whose edits all lack a patch goes
/// whole to its newest; an untracked file too. What nothing claims is
/// listed apart, never guessed. Pure.
package enum ReasonGroups {
    /// One file's changes not staged: `git diff`'s header and hunks (index
    /// to file), or an untracked file, whole.
    package struct FileChanges: Equatable, Sendable {
        package let path: String
        package let header: String
        package let hunks: [String]
        package let untracked: Bool

        package init(path: String, header: String = "", hunks: [String] = [], untracked: Bool = false) {
            self.path = path
            self.header = header
            self.hunks = hunks
            self.untracked = untracked
        }
    }

    /// One hunk of a file, or an untracked file whole.
    package struct Item: Equatable, Sendable, Identifiable {
        package let path: String
        /// Which of its file's hunks; nil, the whole file.
        package let hunk: Int?
        /// The lines it covers in the file now.
        package let lines: ClosedRange<Int>?

        package var id: String { "\(path)#\(hunk.map(String.init) ?? "file")" }

        /// `Sources/a.swift:12–18`, or the path alone.
        package var label: String {
            guard let lines else { return path }
            return lines.count == 1 ? "\(path):\(lines.lowerBound)" : "\(path):\(lines.lowerBound)–\(lines.upperBound)"
        }
    }

    /// The hunks one reason made — or, `reason` nil, those none did.
    package struct Group: Equatable, Sendable, Identifiable {
        package let reason: AgentEdit.Reason?
        /// Its newest edit's.
        package let time: Date?
        package let items: [Item]

        /// The reason's words and agent: two edits of one agent saying the same are one group.
        package var id: String { reason.map { "reason:\($0.agent.rawValue):" + $0.text } ?? "unmatched" }
        package var fileCount: Int { Set(items.map(\.path)).count }
        /// What Commit Alone fills the message with.
        package var message: String { reason.map { ReasonGroups.message($0.text) } ?? "" }

        /// "2 changes in 1 file".
        package var summary: String {
            let changes = items.count == 1 ? "1 change" : "\(items.count) changes"
            return fileCount == 1 ? "\(changes) in 1 file" : "\(changes) in \(fileCount) files"
        }
    }

    // MARK: Reading the diff

    /// A whole checkout's `git diff` cut into its files, each found by its
    /// `diff --git a/<path> b/<path>` line among `paths` (a path git had to
    /// quote, a combined diff — a conflict's — is left out).
    package static func files(diff: String, paths: [String]) -> [FileChanges] {
        let known = Set(paths)
        var out: [FileChanges] = []
        for chunk in chunks(diff) {
            guard let firstLine = chunk.split(separator: "\n", maxSplits: 1).first, let path = path(of: String(firstLine), in: known) else { continue }
            let (header, hunks) = DiffPatch.split(chunk)
            guard !hunks.isEmpty, header.contains("\n+++ ") || header.contains("\n--- ") else { continue }
            out.append(FileChanges(path: path, header: header, hunks: hunks))
        }
        return out
    }

    /// The text from each `diff --git` line to the next. A hunk's own
    /// lines start with a space, + or -: none begins a chunk.
    private static func chunks(_ diff: String) -> [String] {
        var starts: [String.Index] = []
        if diff.hasPrefix("diff ") { starts.append(diff.startIndex) }
        var from = diff.startIndex
        while let found = diff.range(of: "\ndiff ", range: from..<diff.endIndex) {
            starts.append(diff.index(after: found.lowerBound))
            from = found.upperBound
        }
        return starts.indices.map { i in
            String(diff[starts[i]..<(i + 1 < starts.count ? starts[i + 1] : diff.endIndex)])
        }
    }

    /// The path a `diff --git a/<path> b/<path>` line names, if it is one of `known`.
    private static func path(of line: String, in known: Set<String>) -> String? {
        let prefix = "diff --git a/"
        guard line.hasPrefix(prefix) else { return nil }
        let rest = line.dropFirst(prefix.count)
        // "<path> b/<path>": the path is half of what is left, less " b/".
        let length = rest.count - 3
        guard length > 0, length % 2 == 0 else { return nil }
        let path = String(rest.prefix(length / 2))
        return known.contains(path) && rest.hasSuffix(" b/" + path) ? path : nil
    }

    /// The new side of a hunk's `@@ -a,b +c,d @@` line: the lines it covers
    /// in the file — a removal alone, the line before and after it.
    package static func newLines(ofHunk hunk: String) -> ClosedRange<Int>? {
        guard hunk.hasPrefix("@@ -"), let plus = hunk.range(of: " +") else { return nil }
        let field = hunk[plus.upperBound...].prefix { $0 != " " }
        let parts = field.split(separator: ",", omittingEmptySubsequences: false)
        guard let start = Int(parts.first ?? "") else { return nil }
        let count = parts.count > 1 ? Int(parts[1]) ?? 1 : 1
        if count == 0 { return max(start, 1)...(start + 1) }
        return start...(start + count - 1)
    }

    // MARK: Matching

    /// Each edit's lines as they are in the file now: its own patch's,
    /// moved by every later edit that added or took lines above them.
    /// `edits` of one file, any order; the answer by index into it.
    package static func currentLines(_ edits: [AgentEdit]) -> [[ClosedRange<Int>]] {
        let order = edits.indices.sorted { (edits[$0].time ?? .distantPast, $0) < (edits[$1].time ?? .distantPast, $1) }
        var lines: [[ClosedRange<Int>]] = Array(repeating: [], count: edits.count)
        for (position, index) in order.enumerated() {
            var ranges = edits[index].hunks.map { $0.newStart...($0.newStart + max($0.newLines, 1) - 1) }
            for later in order[(position + 1)...] {
                let hunks = edits[later].hunks
                ranges = ranges.map { range in
                    let shift = hunks.filter { $0.oldStart + max($0.oldLines, 1) - 1 < range.lowerBound }.reduce(0) { $0 + $1.newLines - $1.oldLines }
                    return (range.lowerBound + shift)...(range.upperBound + shift)
                }
            }
            lines[index] = ranges
        }
        return lines
    }

    /// The groups, newest reason first, what nothing claims last. `edits`
    /// by path, every edit (`ClaudeEdits.byFile(distinct: false)`).
    package static func groups(_ files: [FileChanges], edits: [String: [AgentEdit]]) -> [Group] {
        var claimed: [String: (reason: AgentEdit.Reason, time: Date?, items: [Item])] = [:]
        var unmatched: [Item] = []
        func add(_ item: Item, to edit: AgentEdit?) {
            guard let edit, let reason = edit.reason else { return unmatched.append(item) }
            let key = reason.agent.rawValue + ":" + reason.text
            var group = claimed[key] ?? (reason, edit.time, [])
            if let time = edit.time, time > (group.time ?? .distantPast) { group.time = time }
            group.items.append(item)
            claimed[key] = group
        }
        for file in files {
            let fileEdits = (edits[file.path] ?? []).filter { $0.reason != nil }
            let newest = fileEdits.indices.max { (fileEdits[$0].time ?? .distantPast, $0) < (fileEdits[$1].time ?? .distantPast, $1) }
            if file.untracked {
                add(Item(path: file.path, hunk: nil, lines: nil), to: newest.map { fileEdits[$0] })
                continue
            }
            // No patch for any of them: the newest says why for the whole file.
            let patchless = !fileEdits.isEmpty && fileEdits.allSatisfy(\.hunks.isEmpty)
            let lines = currentLines(fileEdits)
            for (index, hunk) in file.hunks.enumerated() {
                let range = newLines(ofHunk: hunk)
                let item = Item(path: file.path, hunk: index, lines: range)
                if patchless {
                    add(item, to: newest.map { fileEdits[$0] })
                    continue
                }
                let touching = fileEdits.indices.filter { edit in
                    guard let range else { return false }
                    return lines[edit].contains { $0.overlaps(range) }
                }
                let pick = touching.max { (fileEdits[$0].time ?? .distantPast, $0) < (fileEdits[$1].time ?? .distantPast, $1) }
                add(item, to: pick.map { fileEdits[$0] })
            }
        }
        var groups = claimed.values.map { Group(reason: $0.reason, time: $0.time, items: $0.items) }
        groups.sort { ($0.time ?? .distantPast, $0.id) > ($1.time ?? .distantPast, $1.id) }
        if !unmatched.isEmpty { groups.append(Group(reason: nil, time: nil, items: unmatched)) }
        return groups
    }

    // MARK: Staging

    /// What staging a group applies: one patch — each file's header, then
    /// its chosen hunks in order (each `@@` still counted against the
    /// index, which `git apply` follows) — and the untracked files to add.
    package static func patch(for group: Group, in files: [FileChanges]) -> (patch: String, untracked: [String]) {
        var patch = ""
        var untracked: [String] = []
        for file in files {
            let chosen = group.items.filter { $0.path == file.path }
            guard !chosen.isEmpty else { continue }
            if file.untracked {
                untracked.append(file.path)
                continue
            }
            let hunks = chosen.compactMap(\.hunk).sorted().filter { file.hunks.indices.contains($0) }.map { file.hunks[$0] }
            guard !hunks.isEmpty else { continue }
            var text = file.header + hunks.joined()
            if !text.hasSuffix("\n") { text += "\n" }
            patch += text
        }
        return (patch, untracked)
    }

    // MARK: The message

    /// Openings Claude's narration starts with that a commit message doesn't.
    private static let openings = ["Now let me ", "Now I'll ", "Now I will ", "Let me ", "I'll ", "I will ", "Now ", "Next, ", "OK, ", "Okay, "]
    /// A subject is cut, at a word, past this.
    package static let subjectLength = 72

    /// A commit subject from a reason: its first sentence, the narration's
    /// opening dropped, a plain first word capitalised, cut at a word past 72 characters.
    package static func message(_ reason: String) -> String {
        var text = reason.split(whereSeparator: \.isNewline).first.map(String.init)?.trimmingCharacters(in: .whitespaces) ?? ""
        for opening in openings where text.hasPrefix(opening) {
            text = String(text.dropFirst(opening.count))
            break
        }
        if let end = text.range(of: ". ") ?? text.range(of: ": ") { text = String(text[..<end.lowerBound]) }
        while let last = text.last, ".:;,".contains(last) { text.removeLast() }
        if text.count > subjectLength {
            let cut = text.prefix(subjectLength)
            text = cut.lastIndex(of: " ").map { String(cut[..<$0]) } ?? String(cut)
        }
        // A plain word capitalised; a name (`a.txt`, `fooBar`) kept as it is.
        let first = text.prefix { $0 != " " }
        guard first.allSatisfy({ $0.isLetter && $0.isLowercase }) else { return text }
        return text.prefix(1).uppercased() + text.dropFirst()
    }
}
