import Foundation

/// What the notes say when something they were asked can't be done
/// (NOTE-U11): one sentence each, where a beep, or nothing, said it
/// before. Pure.
package enum NotesSaid {
    /// Copy or Export Drawing with nothing to make a picture of (NOTE-G12).
    package static let drawingNotExported = "The drawing couldn't be made into a picture: it may be empty, or still loading."

    /// Previous or Next Daily Note with none that way (NOTE-G8).
    package static func noDailyNote(forward: Bool) -> String {
        forward ? "There is no later daily note in the vault." : "There is no earlier daily note in the vault."
    }

    /// A task ticked from the Tasks pane, gone from where the index saw it.
    package static func taskMoved(_ task: String?, in note: String) -> String {
        let named = task.map { "“\(VisibleText.displayed($0))”" } ?? "The task"
        return "\(named) is no longer in “\(note)” as it was: the note changed since it was read. Open the note to tick it there."
    }

    /// Note for This Branch, from a tab outside any checkout.
    package static let noCheckout = "This tab isn't in a git checkout: a branch's note is for the branch a checkout is on."

    /// Note for This Branch, on a detached HEAD.
    package static func noBranch(_ checkout: String) -> String {
        "“\(checkout)” isn't on a branch — its HEAD is detached — so there is no branch to keep a note for."
    }

    /// A pasted image that couldn't be written into the vault.
    package static func imageNotSaved(in folder: String, because reason: String) -> String {
        "The pasted image couldn't be saved in “\(folder)”: \(reason)"
    }

    /// A link to a note not written yet, whose note couldn't be made.
    package static func noteNotMade(_ name: String, because reason: String) -> String {
        "“\(name)” couldn't be made: \(reason)"
    }

    /// A link a note may not open: only the web, mail and Obsidian's.
    package static func linkNotOpened(_ url: URL) -> String {
        "Overterm doesn't open “\(url.scheme ?? "")” links from a note — only web, mail and Obsidian links."
    }

    /// A drop whose files are already where it would put them, said once
    /// for all of them.
    package static func dropConflicts(_ names: [String], in folder: String) -> String? {
        guard !names.isEmpty else { return nil }
        let place = folder.isEmpty ? "the vault's top" : "“\(folder)”"
        if names.count == 1 { return "There is a “\(names[0])” in \(place) already; it wasn't moved." }
        let shown = names.prefix(5).map { "“\($0)”" }
        let more = names.count > 5 ? ["\(names.count - 5) more"] : []
        return "\(place.prefix(1).uppercased() + place.dropFirst()) already has \(NoteTrash.join(shown + more)); they weren't moved."
    }
}
