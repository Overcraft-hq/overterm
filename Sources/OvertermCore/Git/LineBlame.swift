import Foundation

/// One line's blame (GIT-G7): who last changed it, when, in which commit —
/// what the editor's status bar says for the caret's line. Pure: the
/// arguments out, `git blame --porcelain`'s answer in.
package struct LineBlame: Equatable, Sendable {
    package let sha: String
    package let author: String
    package let date: Date?
    package let summary: String

    /// A line nobody committed yet: blame's all-zero hash.
    package var isUncommitted: Bool { sha.allSatisfy { $0 == "0" } }

    /// `git blame` of one line (1-based) of `file`, a path relative to the
    /// folder git runs in. `--` before it: a file named like an option is a file.
    package static func arguments(file: String, line: Int) -> [String] {
        ["blame", "--porcelain", "-L", "\(max(1, line)),\(max(1, line))", "--", file]
    }

    /// The porcelain's first entry: its header line's hash, then `author`,
    /// `author-time` and `summary`. Nil for anything else.
    package static func parse(_ output: String) -> LineBlame? {
        var lines = output.split(separator: "\n", omittingEmptySubsequences: false).makeIterator()
        guard let header = lines.next(), let sha = header.split(separator: " ").first, sha.count == 40, sha.allSatisfy(\.isHexDigit) else { return nil }
        var author = ""
        var date: Date?
        var summary = ""
        while let line = lines.next(), !line.hasPrefix("\t") {
            if line.hasPrefix("author ") {
                author = String(line.dropFirst("author ".count))
            } else if line.hasPrefix("author-time "), let seconds = TimeInterval(line.dropFirst("author-time ".count)) {
                date = Date(timeIntervalSince1970: seconds)
            } else if line.hasPrefix("summary ") {
                summary = String(line.dropFirst("summary ".count))
            }
        }
        return LineBlame(sha: String(sha), author: author, date: date, summary: summary)
    }

    /// What the status bar says: who, how long ago, the commit's subject —
    /// cut to `limit` characters; a line not committed yet says so.
    package func said(now: Date = Date(), limit: Int = 60) -> String {
        guard !isUncommitted else { return "Not committed yet" }
        let when = date.map { Self.ago(from: $0, to: now) }
        let text = [author.isEmpty ? nil : author, when, summary.isEmpty ? nil : summary].compactMap { $0 }.joined(separator: " · ")
        return text.count > limit ? String(text.prefix(limit - 1)) + "…" : text
    }

    /// "3 days ago", in English as the rest of the app; numbers never localised.
    package static func ago(from date: Date, to now: Date) -> String {
        let seconds = max(0, now.timeIntervalSince(date))
        let units: [(Double, String)] = [(365 * 86_400, "year"), (30 * 86_400, "month"), (7 * 86_400, "week"), (86_400, "day"), (3_600, "hour"), (60, "minute")]
        for (size, name) in units where seconds >= size {
            let count = Int(seconds / size)
            return "\(count) \(name)\(count == 1 ? "" : "s") ago"
        }
        return "just now"
    }

    /// Overgit's search for a file's history: `path:` with the path quoted
    /// when it holds a space (`CommitSearch`'s rule).
    package static func historyQuery(_ relativePath: String) -> String {
        relativePath.contains(" ") ? "path:\"\(relativePath)\"" : "path:\(relativePath)"
    }
}
