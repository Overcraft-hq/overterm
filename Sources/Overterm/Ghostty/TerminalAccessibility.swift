import Foundation

/// What a terminal pane says to VoiceOver (A11Y-G1): a text area whose
/// value is the screen's text, its selection within it. Pure — the pane
/// hands in what libghostty read, after the window's scrub (a pinned
/// tab's, a pod's or a pane that printed Terraform's secrets is scrubbed
/// as ⌘L's selection is).
package enum TerminalAccessibility {
    /// The screen as read aloud: each row's trailing blanks gone, and the
    /// blank rows under the last one written.
    package static func value(_ screen: String) -> String {
        var lines = screen.components(separatedBy: "\n").map { line -> String in
            var line = Substring(line)
            while let last = line.last, last == " " || last == "\t" || last == "\r" { line = line.dropLast() }
            return String(line)
        }
        while let last = lines.last, last.isEmpty { lines.removeLast() }
        return lines.joined(separator: "\n")
    }

    /// Where `selection` is in `value`, in UTF-16 as AppKit counts: its
    /// last appearance (the newest output is lowest); nothing selected, or
    /// a selection that isn't on screen, is an empty range at the end.
    package static func selectedRange(_ selection: String?, in value: String) -> NSRange {
        let text = value as NSString
        let end = NSRange(location: text.length, length: 0)
        guard let selection else { return end }
        let wanted = Self.value(selection)
        guard !wanted.isEmpty else { return end }
        let found = text.range(of: wanted, options: .backwards)
        return found.location == NSNotFound ? end : found
    }

    /// The label: which pane this is, as its header names it.
    package static func label(title: String?) -> String {
        guard let title = title?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty else { return "Terminal" }
        return "Terminal, \(title)"
    }
}
