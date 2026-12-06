import AppKit

/// What the browser's console shows (BROW-U6): its level chips and text
/// filter, and how a change to the page's log reaches the text — new lines
/// added at the end, lines the log let go taken off the top, rebuilt only
/// when the filter or the page changed. Pure.
package struct BrowserConsoleFilter: Equatable {
    package enum Level: String, CaseIterable, Sendable {
        case errors = "Errors"
        case warnings = "Warnings"
        case info = "Info"
        case debug = "Debug"
    }

    package var levels = Set(Level.allCases)
    package var text = ""

    package init(levels: Set<Level> = Set(Level.allCases), text: String = "") {
        self.levels = levels
        self.text = text
    }

    /// An entry's chip; nil for the line Preserve Log draws between pages.
    package static func level(of entry: BrowserSession.ConsoleEntry) -> Level? {
        switch entry.level {
        case "error": .errors
        case "warn": .warnings
        case "debug": .debug
        case BrowserSession.navigationLevel: nil
        default: .info
        }
    }

    /// Shown under the chips ticked and the text typed (case aside); the
    /// line between pages always is.
    package func passes(_ entry: BrowserSession.ConsoleEntry) -> Bool {
        guard let level = Self.level(of: entry) else { return true }
        guard levels.contains(level) else { return false }
        return text.isEmpty || entry.message.localizedCaseInsensitiveContains(text)
    }

    package enum Update: Equatable {
        /// The text again, from these.
        case rebuild([BrowserSession.ConsoleEntry])
        /// The first `dropFirst` lines shown go, these are added at the end.
        case edit(dropFirst: Int, append: [BrowserSession.ConsoleEntry])
    }

    /// From what is shown (the entries' ids, in order) to `entries`, the
    /// page's log now: ids only grow within a page's session, so a log
    /// trimmed at the front drops the oldest shown and one cleared drops
    /// them all.
    package func update(shown: [Int], entries: [BrowserSession.ConsoleEntry]) -> Update {
        guard let last = shown.last, let first = entries.first, let newest = entries.last, newest.id >= last else {
            return .rebuild(entries.filter(passes))
        }
        let drop = shown.prefix { $0 < first.id }.count
        return .edit(dropFirst: drop, append: entries.filter { $0.id > last && passes($0) })
    }
}

/// The band along the top of the console: dragged, the console is as tall
/// as you leave it (BROW-U6).
@MainActor
package final class BrowserConsoleHandle: NSView {
    package var onStart: (() -> Void)?
    /// Points dragged up since the press.
    package var onDrag: ((CGFloat) -> Void)?
    package var onEnd: (() -> Void)?
    private var start: CGFloat = 0

    package override func resetCursorRects() { addCursorRect(bounds, cursor: .resizeUpDown) }

    package override func mouseDown(with event: NSEvent) {
        start = event.locationInWindow.y
        onStart?()
    }

    package override func mouseDragged(with event: NSEvent) { onDrag?(event.locationInWindow.y - start) }
    package override func mouseUp(with event: NSEvent) { onEnd?() }
}
