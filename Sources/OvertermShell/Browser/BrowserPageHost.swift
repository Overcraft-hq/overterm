import AppKit
import Combine

/// The browser's full size (browser UX, stage 5): over the body, the
/// column's own `BrowserViewController` lent to it (`container`), so the
/// same pages and web views show — nothing moves, nothing loads. What it
/// holds besides is the retired Browser Page's workspace, made only for a
/// page a session of before left in it.
///
/// Before (browser Stage 3; docs/design/browser/analysis.md, 4.1, 4.2):
/// the Browser Page's pages and the second `BrowserViewController` that
/// showed them. It belongs to the window, not to a terminal tab, so no
/// pane's bridge path or token leads to it — no agent sees it. Its pages are
/// made the first time the page shows (a session's addresses wait until
/// then), parked off screen while it is hidden, and closed with the window.
///
/// Seams for the stages after it: Stage 4's rail panel lists `workspace`'s
/// pages and opens the page on one (`show` on the window); Stage 5's Move
/// (`TerminalWindowController+BrowserMove`) takes a `BrowserSession` out of
/// a tab's workspace and into this one (or back), its one web view
/// re-parented — nothing here copies a page.
@MainActor
package final class BrowserPageHost {
    /// The window's pages, made the first time they are needed.
    package private(set) var workspace: BrowserWorkspace?
    /// The controller that shows in the full size: the column's, while lent.
    package private(set) var controller: BrowserViewController?
    /// The full size's view, the column's browser put in it while it shows.
    package var container: NSView?
    /// What the column showed when the full size took the browser from it
    /// (nil: it was shut): given back when the full size goes.
    package var columnBefore: BrowserColumnController.Mode?
    /// What the last session left, loaded when the page first shows.
    package private(set) var pending: BrowserPageSession?
    /// Whether the page is the one over the body now.
    package private(set) var isShowing = false
    /// A page opened, closed, moved on or renamed: the session is saved.
    package let changed = PassthroughSubject<Void, Never>()
    private var workspaceObserver: AnyCancellable?

    package init() {}

    /// The window's workspace, made now if it isn't — with the session's
    /// pages, which load only now.
    package func makeWorkspace(configure: (BrowserWorkspace) -> Void) -> BrowserWorkspace {
        if let workspace { return workspace }
        let workspace = BrowserWorkspace()
        configure(workspace)
        self.workspace = workspace
        workspaceObserver = workspace.changed.sink { [weak self] in self?.changed.send() }
        if let saved = pending?.restorable { workspace.restore(saved.urls, active: saved.active, marks: saved.marks) }
        pending = nil
        watchIdlePages()
        return workspace
    }

    /// `browser.suspendAfter`'s clock: once a minute while the window's
    /// pages are made, its background pages unseen that long are suspended.
    private var idleWatch: Task<Void, Never>?

    private func watchIdlePages() {
        idleWatch?.cancel()
        idleWatch = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 60_000_000_000)
                self?.suspendIdlePages()
            }
        }
    }

    /// The background pages unseen for `browser.suspendAfter` minutes,
    /// suspended — each once it says nothing typed would be lost; never
    /// the page showing, a Private Page or one an agent acts on.
    package func suspendIdlePages(now: Date = Date()) {
        let minutes = Settings.shared.browserSuspendAfter
        // The pages the browser shows now: the selected tab's, its locked ones with them.
        guard minutes > 0, let controller, let workspace = controller.workspace ?? workspace else { return }
        let idle = workspace.idlePages(after: minutes, now: now)
        if !idle.isEmpty { controller.suspend(idle, quietly: true) }
    }

    package func setController(_ controller: BrowserViewController?) {
        self.controller = controller
        if controller != nil, idleWatch == nil { watchIdlePages() }
    }

    /// The session's part, read back at launch: the pages wait for the page.
    package func restore(_ saved: BrowserPageSession) {
        guard workspace == nil else { return }
        pending = saved
    }

    /// What the session file keeps: the pages (a Private Page never), or
    /// the ones still waiting; and whether the page is in the strip.
    package func session(open: Bool) -> BrowserPageSession? {
        if let workspace { return BrowserPageSession(saved: workspace.savedPages, open: open) }
        return BrowserPageSession(saved: pending?.restorable, open: open)
    }

    /// The page shows over the body, or stops: its showing page is put in
    /// the view, or parked off screen with its inspector remembered.
    package func setShowing(_ showing: Bool, ports: [ListeningPort] = []) {
        isShowing = showing
    }

    /// The window closes: every page goes with it, a Private Page's store too.
    package func closeAll() {
        idleWatch?.cancel()
        idleWatch = nil
        workspace?.closeAll()
    }
}
