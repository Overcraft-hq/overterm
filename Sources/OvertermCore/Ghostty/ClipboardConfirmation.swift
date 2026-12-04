import GhosttyKit

/// A clipboard request libghostty wants confirmed before carrying it out
/// (`confirm_read_clipboard_cb`): a paste that could run commands, or a
/// program in the terminal reading the clipboard (OSC 52), or setting it
/// where the config says ask (`write_clipboard_cb`'s `confirm`). The window
/// asks in a sheet (TerminalWindowController.confirmClipboard).
///
/// Allowing completes the request *confirmed*, with the text the sheet
/// showed; denying denies it (`ghostty_surface_deny_clipboard_request`,
/// Ghostty 1.4). Completed unconfirmed, libghostty asks again at once —
/// Overterm answered a denial that way once and looped until the stack
/// overflowed.
package struct ClipboardConfirmation: Equatable {
    package enum Kind: Equatable {
        /// A paste libghostty flags: a line break no bracketed paste frames,
        /// or the bracketed-paste end sequence inside it.
        case paste
        /// A program asks for the clipboard's contents (OSC 52).
        case read
        /// A program asks to set the clipboard (OSC 52) and the config says
        /// ask first (`clipboard-write = ask`): `write_clipboard_cb`'s.
        case write
    }

    /// What libghostty is answered: the text, confirmed, or a denial.
    package enum Reply: Equatable {
        case hand(String)
        case deny
    }

    package let kind: Kind
    /// What would be pasted, or handed to the program.
    package let text: String

    /// Nil for any other request: OSC 52 writes are confirmed through
    /// `write_clipboard_cb`.
    package init?(request: ghostty_clipboard_request_e, text: String) {
        switch request {
        case GHOSTTY_CLIPBOARD_REQUEST_PASTE: kind = .paste
        case GHOSTTY_CLIPBOARD_REQUEST_OSC_52_READ: kind = .read
        default: return nil
        }
        self.text = text
    }

    /// An OSC 52 write libghostty wants confirmed, with what it would put
    /// on the clipboard.
    package init(write text: String) {
        kind = .write
        self.text = text
    }

    /// What is done with a request as it comes (TERM-U13).
    package enum Decision: Equatable {
        /// The sheet, now: its tab is the one in front, nothing else asks.
        case ask
        /// Kept, unanswered, until its tab is looked at — then asked —
        /// or until `holdLimit` passes — then refused. Said meanwhile in
        /// its pane's header and on its tab.
        case hold
        /// Refused at once, and said in its pane's header.
        case refuse
    }

    /// Only the tab you look at asks, one sheet at a time. A program in a
    /// tab out of sight — or one asking while another sheet is up — waits
    /// to be asked when you get there: never answered silently, never
    /// asked about a tab you can't see. A pane keeps one request waiting
    /// (`alreadyHolding`), so a program can't pile them up; a paste is
    /// never kept, since one handed over later would land in whatever
    /// runs then.
    package static func decide(fromSelectedTab: Bool, alreadyAsking: Bool, alreadyHolding: Bool, kind: Kind) -> Decision {
        if fromSelectedTab && !alreadyAsking { return .ask }
        if kind == .paste || alreadyHolding { return .refuse }
        return .hold
    }

    /// How long a request is kept for a tab nobody looks at. The program
    /// waits for its answer as long; most give up sooner, and an answer
    /// long after would be typed into whatever runs then.
    package static let holdLimit: Duration = .seconds(60)

    /// The pane header's word while it waits: what asked, and what to do.
    package var heldWord: String {
        switch kind {
        case .paste: "A paste waits to be confirmed"
        case .read: "Asked to read the clipboard — look here to answer"
        case .write: "Asked to set the clipboard — look here to answer"
        }
    }

    /// The pane header's word once refused unseen.
    package var refusedWord: String {
        switch kind {
        case .paste: "A paste was refused while another question was open"
        case .read: "Asked to read the clipboard, refused in the background"
        case .write: "Asked to set the clipboard, refused in the background"
        }
    }

    /// The tab's note while it waits (the strip, the Inbox).
    package var tabNote: String {
        switch kind {
        case .paste: "A paste waits to be confirmed"
        case .read: "Wants to read the clipboard"
        case .write: "Wants to set the clipboard"
        }
    }

    package func reply(allowed: Bool) -> Reply {
        allowed ? .hand(text) : .deny
    }

    package var title: String {
        switch kind {
        case .paste: "Paste Potentially Unsafe Text?"
        case .read: "Allow Clipboard Access?"
        case .write: "Allow Setting the Clipboard?"
        }
    }

    package func message(tab: String) -> String {
        // A tab's title is often the running command line; its start, the
        // program, is who is asking.
        let name = tab.count > 40 ? String(tab.prefix(39)) + "…" : tab
        return switch kind {
        case .paste: "Pasting this into “\(name)” could run it as commands."
        case .read: "A program in “\(name)” wants to read the clipboard. Allowing hands it the text below."
        case .write: "A program in “\(name)” wants to put the text below on the clipboard."
        }
    }

    package var allowTitle: String { kind == .paste ? "Paste" : "Allow" }
    package var denyTitle: String { kind == .paste ? "Cancel" : "Deny" }

    /// The text as the sheet shows it: control characters as their symbols
    /// (an escape sequence hidden in a paste is what the sheet is for), line
    /// breaks and tabs as they are, cut after `limit` characters.
    package func preview(limit: Int = 2_000) -> String {
        var shown = ""
        shown.unicodeScalars.append(contentsOf: text.prefix(limit).unicodeScalars.map(Self.visible))
        let rest = text.count - limit
        if rest > 0 { shown += "\n… \(rest) more \(rest == 1 ? "character" : "characters")" }
        return shown
    }

    /// ␛ for ESC, ␍ for CR, ␡ for DEL — the Control Pictures block.
    private static func visible(_ scalar: Unicode.Scalar) -> Unicode.Scalar {
        switch scalar.value {
        case 0x09, 0x0A: scalar
        case 0x00..<0x20: Unicode.Scalar(0x2400 + scalar.value)!
        case 0x7F: "\u{2421}"
        default: scalar
        }
    }
}
