import AppKit

/// Git's and GitHub's agents' reads (GIT-N9): the window tells `GitMCP`
/// which checkout a pane works in — read as `tf_`'s and `port_`'s are
/// (`paneCheckout`) — and hands it the models that already read GitHub:
/// its worktree list (pull requests) and its Pull Request pane.
extension TerminalWindowController {
    package func wireGitMCP() {
        GitMCP.scene = { tag in await TerminalWindowController.gitMCPScene(pane: tag) }
    }

    package static func gitMCPScene(pane tag: String) async -> GitMCP.Scene? {
        guard locate(pane: tag) != nil else { return nil }
        let checkout = await paneCheckout(tag)
        // Read again after the wait: the pane may have closed meanwhile.
        guard let (window, tab) = locate(pane: tag) else { return nil }
        guard let root = checkout ?? tab.checkoutSource?.root else { return nil }
        return GitMCP.Scene(checkout: root, worktrees: window.worktrees, pullRequest: window.pullRequest)
    }
}
