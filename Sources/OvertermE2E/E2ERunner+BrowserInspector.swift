#if E2E
import AppKit
import WebKit

/// Browser Stage 1, the Web Inspector first-class (docs/design/browser/
/// analysis.md, Section 9), run inside the `browser` scenario. The
/// inspector is sent only `show` and `close` here: the E2E app shares the
/// user's defaults domain for WebKit's inspector keys, and `attach` and
/// `detach` write there (spikes.md, 2.4).
extension E2ERunner {
    /// WebKit's own inspector keys in the app's defaults domain.
    private func inspectorDefaultsKeys() -> [String] {
        UserDefaults.standard.dictionaryRepresentation().keys.filter { $0.contains("WebKit2Inspector") }.sorted()
    }

    /// The window's columns settled: every column's frame the same over
    /// four polls in a row (a collapse or a zoom animates), `collapsed`
    /// asked of the browser's column too when given. Bounded at 5 s.
    private func columnsSettled(browserCollapsed collapsed: Bool? = nil) async -> Bool {
        var frames: [CGRect] = []
        var still = 0
        return await eventually(5) {
            let now = self.app.split.splitViewItems.map { $0.viewController.view.frame } + [self.window.frame]
            let state = collapsed.map { self.app.browserItem?.isCollapsed == $0 } ?? true
            still = (now == frames && state) ? still + 1 : 0
            frames = now
            return still >= 4
        }
    }

    func browserInspectorChecks(tab: Tab, session: BrowserSession) async {
        guard let browser = app.browser else { return check("a browser", false) }
        let keysBefore = inspectorDefaultsKeys()
        let inspector = BrowserInspector(session.webView)
        if app.zoomedColumn == .browser { app.setZoomed(nil) }
        _ = await columnsSettled()
        let windowWidth = window.frame.width
        let columnWidth = browser.view.bounds.width
        let pageArea = browser.pageContainer.superview

        // Wide and back with no inspector: the window keeps its width — it
        // grew 1400 → 2140 pt here, the terminal's column holding least.
        app.setZoomed(.browser)
        _ = await columnsSettled()
        app.setZoomed(nil)
        check(
            "leaving wide, the window keeps its width and the terminal gets its column back",
            await eventually(2) { abs(self.window.frame.width - windowWidth) < 1 && abs(browser.view.bounds.width - columnWidth) < 2 },
            "window \(window.frame.width) was \(windowWidth), column \(browser.view.bounds.width) was \(columnWidth)")
        _ = await columnsSettled()
        let narrowColumn = browser.view.bounds.width
        check(
            "…and once the columns settle, still: no column opened behind it, the window its width",
            abs(window.frame.width - windowWidth) < 1 && abs(narrowColumn - columnWidth) < 2 && app.editorItem?.isCollapsed != false,
            "window \(window.frame.width), column \(narrowColumn), items \(app.split.splitViewItems.map { "\(Int($0.viewController.view.frame.width))\($0.isCollapsed ? "c" : "")" })")

        // The hammer, in the column.
        browser.showInspector()
        check("the hammer opens the Web Inspector", await eventually(5) { inspector.isOpen }, "column \(columnWidth)")
        check(
            "…docked in the column, beside the page's own container",
            await eventually(5) { if case .below = browser.inspectorDocked { return true } else if case .side = browser.inspectorDocked { return true } else { return false } },
            "\(browser.inspectorDocked.map { "\($0)" } ?? "nothing read"), container \(browser.pageContainer.frame), column \(columnWidth)")
        let inspectorViews = { (pageArea?.subviews ?? []).filter { $0 !== browser.pageContainer } }
        check(
            "…its view inside the browser's page area, the page in the container",
            !inspectorViews().isEmpty && session.webView.superview === browser.pageContainer,
            "\(pageArea?.subviews.map { "\(Swift.type(of: $0)) \($0.frame)" } ?? [])")
        // What holds a docked inspector's width, for the record: constraints
        // reaching the views WebKit put in the page area.

        // Wide, and back.
        app.setZoomed(.browser)
        check(
            "wide, it stays docked, the page wider",
            await eventually(5) { inspector.isOpen && browser.pageContainer.frame.width > columnWidth + 50 && self.window.frame.width == windowWidth },
            "container \(browser.pageContainer.frame), window \(window.frame.width)")
        app.setZoomed(nil)
        check(
            "leaving wide with it docked, the inspector closes first and the window keeps its width",
            await eventually(3) { abs(self.window.frame.width - windowWidth) < 1 && abs(browser.view.bounds.width - narrowColumn) < 2 },
            "window \(window.frame.width) was \(windowWidth), column \(browser.view.bounds.width) was \(narrowColumn)")
        check("…the inspector open again in the column, where it fits", await eventually(5) { inspector.isOpen }, "wanted \(session.inspectorWanted)")
        check("…and still the window's width", abs(window.frame.width - windowWidth) < 1, "\(window.frame.width)")

        // Parked: another tab selected, then this one again.
        app.newTab(nil)
        guard let other = app.store.selected, other !== tab else { return check("another tab", false) }
        check(
            "another tab selected: the page is parked and its inspector closed",
            await eventually(3) { !inspector.isOpen && BrowserParking.shared.holds(session.webView) })
        check("…open remembered for the page", session.inspectorWanted)
        check("…nothing of it left in the column", inspectorViews().isEmpty, "\(pageArea?.subviews.map { "\(Swift.type(of: $0))" } ?? [])")
        app.store.select(tab)
        check(
            "back on the tab, the inspector opens again, docked beside the page",
            await eventually(5) { inspector.isOpen && session.webView.superview === browser.pageContainer && !inspectorViews().isEmpty })
        app.closeTabsWithoutAsking([other])
        _ = await columnsSettled()

        // The column shut and opened again: the same.
        app.closeBrowser()
        check("the column shut: its inspector closed", await eventually(3) { !inspector.isOpen })
        // Shut, the column is still animating away for a moment: opened
        // before the columns settle, AppKit collapses it again (as before
        // this stage). Settled: collapsed, and every column's frame the same
        // over four polls in a row.
        check("the column shut and settled", await columnsSettled(browserCollapsed: true))
        app.toggleBrowser(nil)
        check(
            "the column back: open again", await eventually(5) { inspector.isOpen },
            "wanted \(session.inspectorWanted), held \(session.inspectorHeld), shown \(browser.session === session), column \(app.browserItem?.isCollapsed == false ? "open" : "shut"), hidden \(browser.view.isHiddenOrHasHiddenAncestor), page \(browser.pageContainer.superview?.bounds ?? .zero), web in container \(session.webView.superview === browser.pageContainer)"
        )

        // The keys' commands; the toggle shuts it and forgets.
        check("⌥⌘I, ⌥⌘C, ⇧⌘C are the browser's commands", browser.performBrowserCommand("browser.console") && inspector.isOpen)
        browser.performBrowserCommand("browser.inspector")
        check("⌥⌘I again closes it", await eventually(3) { !inspector.isOpen })
        check("…and it is not wanted back", !session.inspectorWanted)
        app.newTab(nil)
        if let other = app.store.selected, other !== tab {
            _ = await eventually(3) { browser.session !== session }
            app.store.select(tab)
            _ = await eventually(3) { browser.session === session && session.webView.superview === browser.pageContainer }
            _ = await columnsSettled()
            check("closed by the person, it stays closed when the tab comes back", !inspector.isOpen)
            app.closeTabsWithoutAsking([other])
        }

        // Develop's other inspector rows (Stage 7): Show Page Source opens
        // it; Start Timeline Recording opens it recording, the menu's row
        // then reading Stop, and stops it again.
        if browser.session === session {
            let performed = browser.performBrowserCommand("browser.pageSource")
            check("Show Page Source opens the inspector", await eventually(5) { performed && inspector.isOpen })
            let timelineItem = NSMenuItem(title: "", action: #selector(TerminalWindowController.toggleTimelineRecording(_:)), keyEquivalent: "")
            check("…no timeline recording before it is asked for", !inspector.isProfilingPage)
            app.toggleTimelineRecording(nil)
            check("Start Timeline Recording records the page", await eventually(5) { inspector.isOpen && inspector.isProfilingPage })
            _ = app.validateMenuItem(timelineItem)
            check("…its row then reads Stop Timeline Recording", timelineItem.title == "Stop Timeline Recording", timelineItem.title)
            app.toggleTimelineRecording(nil)
            check("…and stops it", await eventually(5) { !inspector.isProfilingPage })
            _ = app.validateMenuItem(timelineItem)
            check("…Start again", timelineItem.title == "Start Timeline Recording", timelineItem.title)
            browser.performBrowserCommand("browser.inspector")
            _ = await eventually(3) { !inspector.isOpen }
        }

        // The fallback: a WebKit without the attachment call docks where it
        // likes or opens its window — never a crash; without `_inspector`
        // nothing opens.
        let saved = (BrowserInspector.inspectorSelector, BrowserInspector.attachmentSelector)
        BrowserInspector.attachmentSelector = "_overtermNoSuchAttachment:"
        guard let workspace = app.browserWorkspaces[tab.id] else { return check("the tab's browser", false) }
        let fresh = workspace.newPage(session.url)
        _ = await eventually(3) { browser.session === fresh && fresh.webView.superview === browser.pageContainer }
        let freshInspector = BrowserInspector(fresh.webView)
        browser.showInspector()
        check("without the attachment call, the inspector still opens (WebKit's own place)", await eventually(5) { freshInspector.isOpen })
        freshInspector.close()
        check("…and closes", await eventually(3) { !freshInspector.isOpen })
        BrowserInspector.inspectorSelector = "_overtermNoSuchInspector"
        browser.showInspector()
        _ = await columnsSettled()
        BrowserInspector.inspectorSelector = saved.0
        check("without `_inspector`, nothing opens and nothing breaks", !freshInspector.isOpen && browser.session === fresh)
        BrowserInspector.attachmentSelector = saved.1
        if let index = workspace.pages.firstIndex(where: { $0 === fresh }) { workspace.close(index) }
        _ = await eventually(3) { browser.session === session }
        if inspector.isOpen { inspector.close() }
        check(
            "no inspector key written to the app's defaults (only show and close were sent)", inspectorDefaultsKeys() == keysBefore,
            "\(inspectorDefaultsKeys())")
    }
}
#endif
