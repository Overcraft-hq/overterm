import AppKit

/// The card under a tab the pointer rests on (`TabHoverPanel`).
extension TerminalWindowController {
    package func tabHovered(_ tab: Tab, over view: NSView, inside: Bool) {
        guard inside else { return TabHoverPanel.shared.left(view) }
        guard let theme else { return }
        TabHoverPanel.shared.entered(tab, over: view, theme: theme) { [weak self] tab in self?.hoverCard(of: tab) ?? .of(tab, worktrees: [], pullRequests: [:]) }
    }

    /// From the window's own worktrees and pull requests: nothing is read.
    package func hoverCard(of tab: Tab) -> TabHoverCard {
        .of(tab, worktrees: worktrees.worktrees, pullRequests: worktrees.pullRequests)
    }
}
