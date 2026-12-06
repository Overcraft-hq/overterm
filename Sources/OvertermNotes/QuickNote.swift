import Foundation

/// Quick Note (NOTE-N4): one line typed from anywhere, put at the end of
/// today's note — or the tab's branch note — under the time, with the
/// checkout it was typed in. Pure: what the line and its heading say, and
/// where in the note's text they go.
package enum QuickNote {
    package enum Target: String, CaseIterable, Sendable {
        case today, branch

        package var title: String {
            switch self {
            case .today: "Today"
            case .branch: "Branch Note"
            }
        }
    }

    /// The line as a list item — a task's checkbox in front when asked —,
    /// its newlines folded into spaces; nil when nothing was typed.
    package static func line(_ text: String, task: Bool) -> String? {
        let folded = text.components(separatedBy: .newlines).map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }.joined(separator: " ")
        guard !folded.isEmpty else { return nil }
        return (task ? "- [ ] " : "- ") + folded
    }

    /// `#### 14:05 — ~/code/app (feature-x)`: the time in the vault's own
    /// format, then where it was typed. A branch note says its checkout
    /// already, so its heading is the time alone.
    package static func heading(date: Date, timeFormat: String, checkout: String?, branch: String?) -> String {
        var heading = "#### " + MomentFormat.string(from: date, format: timeFormat)
        if let checkout, !checkout.isEmpty {
            heading += " — " + (checkout as NSString).abbreviatingWithTildeInPath
            if let branch, !branch.isEmpty { heading += " (\(branch))" }
        }
        return heading
    }

    /// `line` at the end of `existing`: under the last heading when it is
    /// this one and nothing but list items follows it (a second thought in
    /// the same minute and checkout), else under a new one, a blank line
    /// before it.
    package static func append(_ line: String, under heading: String, to existing: String) -> String {
        var lines = existing.components(separatedBy: "\n")
        while let last = lines.last, last.trimmingCharacters(in: .whitespaces).isEmpty { lines.removeLast() }
        if let index = lines.lastIndex(where: { $0.hasPrefix("#") }), lines[index] == heading,
            lines[(index + 1)...].allSatisfy({ $0.hasPrefix("- ") })
        {
            return (lines + [line]).joined(separator: "\n") + "\n"
        }
        return NoteAppend.append("\(heading)\n\(line)\n", to: existing)
    }
}
