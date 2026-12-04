import Foundation

/// What a status mark says in words, for assistive apps (AGT-U11): a dot,
/// a ring or a coloured glyph is invisible to VoiceOver and to anyone who
/// can't tell its colours apart, so each one carries these as its value.
/// Pure.
package enum StatusWords {
    /// A tab's mark: "Waiting for you", "Failed", "Finished"; nil for none.
    package static func mark(_ mark: TabActivity.Mark) -> String? {
        switch mark {
        case .waiting: "Waiting for you"
        case .failed: "Failed"
        case .done: "Finished"
        case .none: nil
        }
    }

    /// A tab's state as its mark or its work says it: the mark first, then
    /// "Working", else "Idle".
    package static func state(_ activity: TabActivity) -> String {
        mark(activity.mark) ?? (activity.isWorking ? "Working" : "Idle")
    }

    /// A button's name without the key drawn after it: "Deny  ⌫" is
    /// "Deny", "Yes  ↩" is "Yes" — the key is a hint for the eye, and a
    /// glyph read aloud ("delete left") says nothing about the button.
    package static func buttonName(_ drawn: String) -> String {
        let name = drawn.components(separatedBy: "  ").first ?? drawn
        return name.trimmingCharacters(in: .whitespaces)
    }
}
