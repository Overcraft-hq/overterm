import AppKit
import SwiftUI

// MARK: The pull request inbox: every repository's, one page (issue-tracker#62)

/// A page over the body like Docker's and Terraform's — not the right slot:
/// the slot's Pull Request pane is one pull request of the selected tab's
/// checkout, and the inbox is many repositories' at once, a list with
/// columns that needs the window's width. One model for the app
/// (`PullRequestInboxModel.shared`), read only while some window shows the
/// page on screen.
extension TerminalWindowController {
    package var pullRequestInbox: PullRequestInboxModel { .shared }

    package func pullRequestInboxWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.pullRequests)
        page.makeView = { [weak self] in
            guard let self, let theme = self.theme else { return nil }
            return NSHostingView(
                rootView: PullRequestInboxView(model: self.pullRequestInbox, theme: theme, focusList: { [weak self] in self?.focusPageList(.pullRequests) }))
        }
        // The emitted value: `showingOverlay` isn't set yet.
        page.visibilityChanged = { [weak self] visible in self?.updatePullRequestInboxVisibility(showing: visible) }
        page.closed = { [weak self] in self?.updatePullRequestInboxVisibility(showing: false) }
        page.hasList = true
        page.press = { [weak self] characters in self?.pullRequestInbox.press(characters) ?? false }
        page.paletteItems = { [weak self] in self?.pullRequestInboxPaletteItems() ?? [] }
        page.selectedVerbs = { [weak self] in
            guard let self, self.pullRequestInbox.selection.count == 1,
                let row = self.pullRequestInbox.rows.first(where: { self.pullRequestInbox.selection.contains($0.id) })
            else { return nil }
            return ResourceSelection(subject: "\(row.repository) #\(row.number)", verbs: self.pullRequestInbox.verbs(for: [row.id]))
        }
        page.occlusionChanged = { [weak self] in self?.updatePullRequestInboxVisibility() }
        page.windowClosing = { [weak self] in
            guard let self else { return }
            self.pullRequestInbox.close(by: ObjectIdentifier(self))
        }
        return page
    }

    package func wirePullRequestInbox() {
        declarePage(pullRequestInboxWorkspacePage())
        let inbox = pullRequestInbox
        inbox.openCheckouts = { Self.inboxOpenCheckouts() }
        var actions = PullRequestInboxActions()
        actions.openInPane = { row, checkout in Self.openInboxRow(row, checkout: checkout, how: .pane) }
        actions.review = { row, checkout in Self.openInboxRow(row, checkout: checkout, how: .review) }
        actions.checkOut = { row, checkout in Self.openInboxRow(row, checkout: checkout, how: .checkOut) }
        actions.openOnGitHub = { url in (Self.inboxOpenedOnGitHub ?? { NSWorkspace.shared.open($0) })(url) }
        inbox.actions = actions
    }

    /// A scenario's: what would have opened in the default browser.
    package static var inboxOpenedOnGitHub: ((URL) -> Void)?

    /// On screen: the page showing here, the window visible.
    package func updatePullRequestInboxVisibility(showing: Bool? = nil) {
        let shown = (showing ?? (store.showingOverlay == .pullRequests)) && kubernetesPage.windowVisible && window != nil
        pullRequestInbox.setShown(shown, by: ObjectIdentifier(self))
    }

    /// View ▸ Git ▸ Pull Requests (⌃⌥⌘I): the inbox, or back to the terminal.
    @objc package func togglePullRequestInbox(_ sender: Any?) { togglePage(.pullRequests) }

    /// The inbox, shown (⌘K, a scenario).
    package func showPullRequestInbox() {
        if store.showingOverlay != .pullRequests { togglePage(.pullRequests) }
    }

    package func pullRequestInboxPaletteItems() -> [PaletteItem] {
        [
            PaletteItem(
                id: "a.prInbox", group: .action, title: "Pull Requests",
                subtitle: "Every repository's: awaiting your review, yours and where they stand, mentions", symbol: "arrow.triangle.pull",
                command: "pullRequests.inbox"
            ) { [weak self] _, _ in self?.showPullRequestInbox() }
        ]
    }

    /// The checkouts the open windows' tabs are in — the key window's first.
    package static func inboxOpenCheckouts() -> [URL] {
        var controllers: [TerminalWindowController] = []
        if let key = NSApp.keyWindow?.windowController as? TerminalWindowController { controllers.append(key) }
        for window in NSApp.windows {
            if let controller = window.windowController as? TerminalWindowController, !controllers.contains(where: { $0 === controller }) {
                controllers.append(controller)
            }
        }
        var urls: [URL] = []
        var seen: Set<String> = []
        for controller in controllers {
            let tabs = (controller.store.selected.map { [$0] } ?? []) + controller.store.tabs
            for tab in tabs {
                guard let root = tab.checkoutSource?.root, seen.insert(root.standardizedFileURL.path).inserted else { continue }
                urls.append(root)
            }
        }
        return urls
    }

    /// The window and tab whose checkout is `checkout`, the key window's first.
    static func inboxOwner(of checkout: URL) -> (TerminalWindowController, Tab)? {
        let path = checkout.standardizedFileURL.path
        var windows = NSApp.windows
        if let key = NSApp.keyWindow, let index = windows.firstIndex(of: key) { windows.insert(windows.remove(at: index), at: 0) }
        for window in windows {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            if let selected = controller.store.selected, selected.checkoutSource?.root.standardizedFileURL.path == path { return (controller, selected) }
            if let tab = controller.store.tabs.first(where: { $0.checkoutSource?.root.standardizedFileURL.path == path }) { return (controller, tab) }
        }
        return nil
    }

    enum InboxOpening { case pane, review, checkOut }

    /// A row opened where its checkout is: that window in front, the tab
    /// selected, the page put away; then the pull request in its Pull
    /// Request pane, a review tab, or Check Out in a New Worktree… (asked).
    static func openInboxRow(_ row: PullRequestInboxRow, checkout: URL, how: InboxOpening) {
        guard let (controller, tab) = inboxOwner(of: checkout) else {
            if how != .checkOut, let url = row.url { (inboxOpenedOnGitHub ?? { NSWorkspace.shared.open($0) })(url) }
            return
        }
        for window in NSApp.windows {
            if let other = window.windowController as? TerminalWindowController, other.store.showingOverlay == .pullRequests { other.hideOverlay(focus: false) }
        }
        if controller.window?.isKeyWindow == false { controller.window?.makeKeyAndOrderFront(nil) }
        controller.store.reveal(tab)
        let root = checkout.resolvingSymlinksInPath().path
        Task { @MainActor [weak controller] in
            guard let controller else { return }
            switch how {
            case .review:
                controller.openReview(.pullRequest(number: row.number), in: checkout)
            case .pane:
                // The tab's checkout and branch first: their arrival lets go of a pick.
                for _ in 0..<60 {
                    if controller.diff.root?.resolvingSymlinksInPath().path == root, controller.diff.branch != nil { break }
                    try? await Task.sleep(nanoseconds: 50_000_000)
                }
                controller.pullRequest.show(number: row.number, in: controller.diff.root ?? checkout)
                controller.showPullRequest(nil)
            case .checkOut:
                // The worktree list follows the selected tab: its repository's, then asked.
                for _ in 0..<100 {
                    if controller.worktrees.worktrees.contains(where: { $0.path.resolvingSymlinksInPath().path == root }) { break }
                    try? await Task.sleep(nanoseconds: 50_000_000)
                }
                controller.checkOutPullRequest(number: row.number, branch: row.branch, fork: row.crossRepository)
            }
        }
    }
}
