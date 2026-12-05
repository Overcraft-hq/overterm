import Foundation

/// The repository's run and archive commands (#61), as the menus and ⌘K
/// say them. Pure.
package enum TaskScripts {
    /// A menu item's or a palette row's title: "Run “npm run dev”", cut
    /// short past 40 characters.
    package static func runTitle(_ command: String) -> String {
        let trimmed = command.trimmingCharacters(in: .whitespaces)
        let shown = trimmed.count > 40 ? String(trimmed.prefix(39)) + "…" : trimmed
        return "Run “\(shown)”"
    }

    /// The tab the archive command is typed in.
    package static func archiveTabTitle(_ name: String) -> String { "Archive: \(name)" }
}

/// The panes a task script was typed in, each waiting for its command's
/// end as the shell reports it (`COMMAND_FINISHED`, shell integration):
/// the archive command's exit code decides whether a worktree's removal
/// goes on.
@MainActor
package final class TaskScriptWatch {
    package init() {}

    private var watched: [ObjectIdentifier: (Int?) -> Void] = [:]

    /// `finished` is told the first command's exit code in `pane`, once.
    package func watch(_ pane: TerminalView, finished: @escaping (Int?) -> Void) {
        watched[ObjectIdentifier(pane)] = finished
    }

    package func isWatching(_ pane: TerminalView) -> Bool { watched[ObjectIdentifier(pane)] != nil }

    /// A command ended in `pane`; true when it was one watched.
    @discardableResult
    package func commandFinished(in pane: TerminalView, exit: Int?) -> Bool {
        guard let finished = watched.removeValue(forKey: ObjectIdentifier(pane)) else { return false }
        finished(exit)
        return true
    }

    package func forget(_ pane: TerminalView) { watched[ObjectIdentifier(pane)] = nil }
}
