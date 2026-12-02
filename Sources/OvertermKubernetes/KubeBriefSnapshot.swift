import Foundation

/// Save Snapshot… (K8S-N8): an Ask Why brief kept — the same brief an
/// agent would be handed, as a Markdown note's text or a pull request
/// comment's. Every word goes through `Secrets` again here, after the
/// brief's own scrub; it is shown whole before anything is written or
/// copied, and written only on the person's press (into the notes vault,
/// through `NoteFiles` — nothing of Overterm's is kept there). Pure.
package struct KubeBriefSnapshot: Equatable {
    /// The note's name, without `.md`: `pod shop-billing-7f CrashLoopBackOff 2026-12-02 1430`.
    package let name: String
    /// What is written or copied: a heading, where and when, the question,
    /// the brief, each part fenced.
    package let text: String
    package let production: Bool

    package init(brief: KubeAgentBrief, at date: Date = Date(), timeZone: TimeZone = .current) {
        let stamp = Self.stamp(date, timeZone: timeZone)
        name = Self.noteName("\(brief.subject) \(stamp.name)")
        production = brief.production
        text = Self.text(brief, said: stamp.said)
    }

    /// The characters a note's name can't carry (Obsidian's, and those a
    /// link can't): each one a `-`.
    package static let refused: Set<Character> = ["*", "\"", "\\", "/", "<", ">", ":", "|", "?", "#", "^", "[", "]"]
    package static let maxName = 120

    /// `subject` as a note's name: refused characters and newlines a `-`,
    /// no leading dot, bounded.
    package static func noteName(_ subject: String) -> String {
        var name = String(subject.map { refused.contains($0) || $0.isNewline ? "-" : $0 })
        name = name.trimmingCharacters(in: .whitespaces)
        while name.hasPrefix(".") { name.removeFirst() }
        if name.count > maxName { name = String(name.prefix(maxName)).trimmingCharacters(in: .whitespaces) }
        return name.isEmpty ? "Snapshot" : name
    }

    /// The note's text, scrubbed whole once more.
    package static func text(_ brief: KubeAgentBrief, said: String) -> String {
        var lines = ["# \(oneLine(brief.subject))", ""]
        var place = "Context \(brief.context)"
        if brief.production { place = "PRODUCTION context \(brief.context)" }
        if let namespace = brief.namespace { place += ", namespace \(namespace)" }
        lines.append("\(place) · \(said)")
        lines.append("")
        if !brief.message.isEmpty {
            lines += ["> \(oneLine(brief.message))", ""]
        }
        lines += [fenced(brief.text), ""]
        // The deployed commit is a part of its own (`withDeployedCommit`).
        for part in brief.parts where part.on && !part.text.isEmpty {
            lines += ["## \(oneLine(part.title))", "", fenced(part.text), ""]
        }
        lines.append("_A snapshot of what Ask Why read; values that look like credentials are masked._")
        return KubeMCPText.scrubbed(lines.joined(separator: "\n")) + "\n"
    }

    /// In a fence longer than any run of backticks inside, so nothing in
    /// it closes the block (a log line can carry Markdown).
    package static func fenced(_ text: String) -> String {
        var longest = 0
        var run = 0
        for character in text {
            if character == "`" {
                run += 1
                longest = max(longest, run)
            } else {
                run = 0
            }
        }
        let fence = String(repeating: "`", count: max(3, longest + 1))
        let body = text.hasSuffix("\n") ? String(text.dropLast()) : text
        return "\(fence)text\n\(body)\n\(fence)"
    }

    private static func oneLine(_ text: String) -> String {
        text.split(whereSeparator: \.isNewline).joined(separator: " ")
    }

    private static func stamp(_ date: Date, timeZone: TimeZone) -> (name: String, said: String) {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        let day = String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
        let time = String(format: "%02d%02d", parts.hour ?? 0, parts.minute ?? 0)
        let said = String(format: "%@ %02d:%02d", day, parts.hour ?? 0, parts.minute ?? 0)
        let offset = timeZone.secondsFromGMT(for: date) / 60
        let zone = String(format: "UTC%@%02d:%02d", offset < 0 ? "-" : "+", abs(offset) / 60, abs(offset) % 60)
        return ("\(day) \(time)", "\(said) \(zone)")
    }
}
