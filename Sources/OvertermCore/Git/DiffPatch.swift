import Foundation

/// A file's `git diff` cut into its header and its hunks, each kept exactly
/// as git wrote it — every byte, a `\r` before a newline, the `\ No newline
/// at end of file` marker — so that a hunk with the header in front of it is
/// a patch `git apply` takes: Stage, Unstage and Discard of one hunk in the
/// changes pane (GIT-G1). Pure.
package enum DiffPatch {
    /// The text before the first `@@` (`diff --git`, `index`, rename and
    /// mode lines, `---`/`+++`), then each hunk from its `@@` to the next.
    /// Nothing before a hunk — a binary file, a rename alone — no hunks.
    package static func split(_ diff: String) -> (header: String, hunks: [String]) {
        var header = ""
        var hunks: [String] = []
        var current: String?
        for line in lines(diff) {
            if line.hasPrefix("@@") {
                if let current { hunks.append(current) }
                current = line
            } else if current != nil {
                current! += line
            } else {
                header += line
            }
        }
        if let current { hunks.append(current) }
        return (header, hunks)
    }

    /// One hunk as a patch of its own: the file's header, then the hunk,
    /// ending in a newline as `git apply` wants.
    package static func patch(header: String, hunk: String) -> String {
        let text = header + hunk
        // By scalar: a CRLF line's "\r\n" is one Character, never "\n".
        return text.unicodeScalars.last == "\n" ? text : text + "\n"
    }

    /// Every hunk of `diff` as a patch of its own, in order.
    package static func patches(_ diff: String) -> [String] {
        let (header, hunks) = split(diff)
        guard header.contains("\n+++ ") || header.hasPrefix("+++ ") else { return [] }
        return hunks.map { patch(header: header, hunk: $0) }
    }

    /// Which way a picked-lines patch is applied: forward to the old side
    /// (Stage: the index takes an unstaged hunk's lines), or reversed from
    /// the new side (Unstage: a staged hunk's lines out of the index;
    /// Discard: an unstaged hunk's out of the file).
    package enum Direction: Sendable { case forward, reverse }

    /// Why picked lines make no patch, said as the pane says it.
    package struct SubsetError: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    /// A one-hunk patch (`patch(header:hunk:)`) cut down to the picked
    /// lines, as `git add -p`'s edit and lazygit do: `selected` are indices
    /// into the hunk's body (the lines after its `@@`, `\` markers
    /// counted); a context line or a marker picked means nothing.
    ///
    /// Forward, the old side is what the patch applies to: an unpicked
    /// `+` is left out, an unpicked `-` becomes context. Reversed, the new
    /// side is: an unpicked `-` is left out, an unpicked `+` becomes
    /// context. The side applied to keeps its lines and its `@@` range; the
    /// other is counted again. A line's `\ No newline at end of file`
    /// goes with it, and a `\r` stays in a line made context. A creation
    /// or a deletion that now leaves lines on the side it emptied is
    /// written as a change to the file (its mode line, `index` line and
    /// `/dev/null` replaced). Throws when nothing changed is picked, or
    /// when what is left would put lines after a last line with no newline
    /// — the newline itself is a change that wasn't picked. Pure.
    package static func subset(patch: String, selected: Set<Int>, direction: Direction) throws -> String {
        let (header, hunks) = split(patch)
        guard hunks.count == 1, header.contains("\n+++ ") || header.hasPrefix("+++ ") else {
            throw SubsetError(message: "Not a patch of one hunk.")
        }
        let hunkLines = lines(hunks[0])
        guard let at = hunkLines.first, let range = HunkRange(at) else { throw SubsetError(message: "The hunk's @@ line can't be read.") }
        let forward = direction == .forward
        var body: [String] = []
        // Which side each line of `body` is on: old, new, both (context).
        var sides: [(old: Bool, new: Bool)] = []
        var previousKept = false
        var changed = false
        for (index, line) in hunkLines.dropFirst().enumerated() {
            let marker = line.unicodeScalars.first ?? " "
            let picked = selected.contains(index)
            let rest = String(line.unicodeScalars.dropFirst())
            switch marker {
            case "\\":
                if previousKept {
                    body.append(line)
                    sides.append((false, false))
                }
                continue
            case "+" where picked, "-" where picked:
                body.append(line)
                sides.append(marker == "+" ? (false, true) : (true, false))
                changed = true
                previousKept = true
            case "+":
                previousKept = !forward
                if !forward {
                    body.append(" " + rest)
                    sides.append((true, true))
                }
            case "-":
                previousKept = forward
                if forward {
                    body.append(" " + rest)
                    sides.append((true, true))
                }
            default:
                body.append(line)
                sides.append((true, true))
                previousKept = true
            }
        }
        guard changed else { throw SubsetError(message: "No added or removed line is picked.") }
        // A line with no newline must be the last of each side it is on.
        for (index, line) in body.enumerated() where line.hasPrefix("\\") && index > 0 {
            let side = sides[index - 1]
            let after = sides[(index + 1)...]
            if (side.old && after.contains { $0.old }) || (side.new && after.contains { $0.new }) {
                throw SubsetError(
                    message: "The file's last line has no newline, and these lines would come after it: pick the lines at the end of the hunk too, or take the whole hunk.")
            }
        }
        let oldCount = sides.filter(\.old).count
        let newCount = sides.filter(\.new).count
        func start(_ start: Int, was: Int, now: Int) -> Int {
            // An empty side's start is the line before it.
            if was == 0, now > 0 { return start + 1 }
            if was > 0, now == 0 { return max(start - 1, 0) }
            return start
        }
        let oldStart = start(range.oldStart, was: range.oldCount, now: oldCount)
        let newStart = start(range.newStart, was: range.newCount, now: newCount)
        let header2 = rewritten(header, emptied: forward ? (newCount > 0 ? "+++ /dev/null" : nil) : (oldCount > 0 ? "--- /dev/null" : nil))
        let at2 = "@@ -\(oldStart),\(oldCount) +\(newStart),\(newCount) @@" + range.tail
        return self.patch(header: header2, hunk: at2 + body.joined())
    }

    /// A creation's or a deletion's header as a change to the file: the
    /// side named `/dev/null` (`emptied`) given the file's name again, the
    /// mode and `index` lines left out. Nil: as it is.
    private static func rewritten(_ header: String, emptied: String?) -> String {
        guard let emptied else { return header }
        let headerLines = lines(header)
        guard headerLines.contains(where: { $0.hasPrefix(emptied) && $0.dropFirst(emptied.count).allSatisfy(\.isNewline) }) else { return header }
        let otherPrefix = emptied.hasPrefix("+++") ? "--- " : "+++ "
        guard let other = headerLines.first(where: { $0.hasPrefix(otherPrefix) }) else { return header }
        // `--- a/name` ↔ `+++ b/name`, quoted or not.
        var name = String(other.dropFirst(4))
        let (from, to) = emptied.hasPrefix("+++") ? ("a/", "b/") : ("b/", "a/")
        if name.hasPrefix("\"" + from) {
            name = "\"" + to + name.dropFirst(3)
        } else if name.hasPrefix(from) {
            name = to + name.dropFirst(2)
        }
        let replacement = String(emptied.prefix(4)) + name
        return headerLines.compactMap { line -> String? in
            if line.hasPrefix("new file mode ") || line.hasPrefix("deleted file mode ") || line.hasPrefix("index ") { return nil }
            if line.hasPrefix(emptied), line.dropFirst(emptied.count).allSatisfy(\.isNewline) { return replacement }
            return line
        }.joined()
    }

    /// `@@ -12,7 +12,9 @@ func x()`: both ranges (a count left out is 1)
    /// and what follows them, its newline included.
    private struct HunkRange {
        let oldStart: Int
        let oldCount: Int
        let newStart: Int
        let newCount: Int
        let tail: String

        init?(_ line: String) {
            guard line.hasPrefix("@@ -") else { return nil }
            let afterOpen = line.dropFirst(4)
            guard let close = afterOpen.range(of: " @@") else { return nil }
            let parts = afterOpen[..<close.lowerBound].split(separator: " ")
            guard parts.count == 2, parts[1].hasPrefix("+") else { return nil }
            func pair(_ text: Substring) -> (Int, Int)? {
                let numbers = text.split(separator: ",", omittingEmptySubsequences: false)
                guard let start = Int(numbers[0]) else { return nil }
                if numbers.count == 1 { return (start, 1) }
                guard numbers.count == 2, let count = Int(numbers[1]) else { return nil }
                return (start, count)
            }
            guard let old = pair(parts[0]), let new = pair(parts[1].dropFirst()) else { return nil }
            (oldStart, oldCount) = old
            (newStart, newCount) = new
            tail = String(afterOpen[close.upperBound...])
        }
    }

    /// The lines, each with its own newline; a last line without one kept
    /// without. Split on `\n` alone: a `\r` before it stays in the line,
    /// as it is in the file.
    private static func lines(_ text: String) -> [String] {
        // By scalar: as Characters, "\r\n" is one, and no "\n" is found in it.
        let scalars = text.unicodeScalars
        var out: [String] = []
        var start = scalars.startIndex
        while let newline = scalars[start...].firstIndex(of: "\n") {
            let end = scalars.index(after: newline)
            out.append(String(scalars[start..<end]))
            start = end
        }
        if start < scalars.endIndex { out.append(String(scalars[start...])) }
        return out
    }
}
