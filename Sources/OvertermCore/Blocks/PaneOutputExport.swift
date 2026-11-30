import Foundation

/// A pane's whole output, read in the editor or saved to a file (TERM-N5):
/// what goes out, scrubbed where the pane's output is a cluster's, and
/// refused where it printed Terraform's secrets.
package enum PaneOutputExport {
    package enum Decision: Equatable {
        case text(String)
        case refused(String)
    }

    /// `text` as the pane holds it; `scrub` what ⌘L does to its selection
    /// (a pod's or a pinned tab's output through `Secrets`).
    package static func decide(text: String?, terraformSensitive: Bool, scrub: (String) -> String) -> Decision {
        if terraformSensitive { return .refused("Not opened: this pane printed Terraform's secrets") }
        let trimmed = trimmed(text ?? "")
        guard !trimmed.isEmpty else { return .refused("Nothing in this pane yet") }
        return .text(scrub(trimmed))
    }

    /// Trailing blank lines (the screen below the prompt) and trailing spaces dropped.
    package static func trimmed(_ text: String) -> String {
        var lines = text.components(separatedBy: "\n").map { line in
            var line = Substring(line)
            while line.last == " " { line = line.dropLast() }
            return String(line)
        }
        while lines.last?.isEmpty == true { lines.removeLast() }
        return lines.isEmpty ? "" : lines.joined(separator: "\n") + "\n"
    }

    /// "output-web-20261201-1405.txt": the pane's title as a file name, and when.
    package static func fileName(title: String, at date: Date) -> String {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_."))
        var name = String(title.unicodeScalars.map { allowed.contains($0) ? Character($0) : "-" })
        while name.contains("--") { name = name.replacingOccurrences(of: "--", with: "-") }
        name = name.trimmingCharacters(in: CharacterSet(charactersIn: "-."))
        if name.count > 40 { name = String(name.prefix(40)) }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMdd-HHmm"
        return "output-" + (name.isEmpty ? "" : name + "-") + formatter.string(from: date) + ".txt"
    }
}
