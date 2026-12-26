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
    func columnsSettled(browserCollapsed collapsed: Bool? = nil) async -> Bool {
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

    /// A key as AppKit routes a ⌘-key, through the window's views and then
    /// the menu — a call into the app, never typed into the system.
    private func pressKey(_ key: String, keyCode: UInt16, _ flags: NSEvent.ModifierFlags) -> String {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: key, charactersIgnoringModifiers: key, isARepeat: false, keyCode: keyCode)!
        if window.performKeyEquivalent(with: event) { return "a view" }
        if NSApp.mainMenu?.performKeyEquivalent(with: event) == true { return "the menu" }
        return "nobody"
    }

    /// What the docked inspector's own page shows: its selected tab's type
    /// ("console", "elements"…), asked of Web Inspector's frontend.
    private func inspectorTab(in pageArea: NSView?) async -> String {
        guard let frontend = pageArea?.subviews.first(where: { $0 is WKWebView }) as? WKWebView
        else { return "no inspector view" }
        let script = "(function(){ var v = WI.tabBrowser && WI.tabBrowser.selectedTabContentView; return String(v && (v.type || (v.constructor && v.constructor.Type))); })()"
        return await withCheckedContinuation { continuation in
            frontend.evaluateJavaScript(script) { value, error in
                continuation.resume(returning: (value as? String) ?? "error: \(error.map { "\($0)" } ?? "nothing")")
            }
        }
    }

    /// Browser Stage 1's size box: a docked inspector's size is the page's
    /// own — given one, parked and shown again, it has it again, and a
    /// second page in the same tab keeps its own.
    private func inspectorSizeChecks(tab: Tab, session: BrowserSession, browser: BrowserViewController) async {
        let inspector = BrowserInspector(session.webView)
        let pageArea = browser.pageContainer.superview
        guard await eventually(5, { inspector.isOpen && browser.dockedInspectorSize != nil }), let docked = browser.dockedInspectorSize,
            let place = pageArea?.bounds.size
        else { return check("a docked inspector, its size read", false, "open \(inspector.isOpen), \(browser.inspectorDocked.map { "\($0)" } ?? "nothing read")") }
        // Two sizes WebKit allows (250 pt at least, three quarters at most
        // below; the page keeps 320 pt beside), each away from where it is.
        let total = docked.axis == .height ? place.height : place.width
        func size(_ share: CGFloat) -> BrowserInspectorSize {
            var depth = (total * share).rounded()
            if abs(depth - docked.depth) < 20 { depth += 40 }
            // A low window's share may be less than WebKit allows.
            if docked.axis == .height { depth = max(depth, BrowserInspectorPlace.inspectorHeight) }
            return BrowserInspectorSize(axis: docked.axis, depth: depth)
        }
        let wantedA = docked.axis == .height ? size(0.45) : size(0.5)
        func near(_ a: BrowserInspectorSize?, _ b: BrowserInspectorSize?) -> Bool {
            guard let a, let b else { return false }
            return a.axis == b.axis && abs(a.depth - b.depth) < 2
        }
        browser.resizeDockedInspector(to: wantedA)
        await pause(1)
        let sizeA = browser.dockedInspectorSize
        check(
            "the inspector given a size of its own keeps it", near(sizeA, wantedA),
            "wanted \(wantedA), has \(sizeA.map { "\($0)" } ?? "none"), WebKit's was \(docked)")

        // Parked and shown again: that size, not WebKit's.
        app.newTab(nil)
        guard let other = app.store.selected, other !== tab else { return check("another tab", false) }
        check("parked: its size kept for the page", await eventually(3) { !inspector.isOpen } && near(session.inspectorSize, sizeA), "\(session.inspectorSize.map { "\($0)" } ?? "none")")
        app.store.select(tab)
        check(
            "back on the tab, the inspector opens again at the page's own size",
            await eventually(5) { inspector.isOpen && near(browser.dockedInspectorSize, sizeA) },
            "has \(browser.dockedInspectorSize.map { "\($0)" } ?? "none"), kept \(sizeA.map { "\($0)" } ?? "none")")
        app.closeTabsWithoutAsking([other])
        _ = await columnsSettled()

        // A second page in the tab: its own size, each page's given back.
        guard let workspace = app.browserWorkspaces[tab.id] else { return check("the tab's browser", false) }
        let second = workspace.newPage(session.url)
        let secondInspector = BrowserInspector(second.webView)
        _ = await eventually(3) { browser.session === second && second.webView.superview === browser.pageContainer }
        check("…the first page's inspector closed as the second shows", await eventually(3) { !inspector.isOpen } && session.inspectorWanted)
        browser.showInspector()
        check("a second page's inspector opens", await eventually(5) { secondInspector.isOpen && browser.dockedInspectorSize != nil })
        let wantedB = docked.axis == .height ? size(0.6) : size(0.35)
        browser.resizeDockedInspector(to: wantedB)
        await pause(1)
        let sizeB = browser.dockedInspectorSize
        check("…given another size, it keeps it", near(sizeB, wantedB) && !near(sizeB, sizeA), "\(sizeB.map { "\($0)" } ?? "none")")
        guard let firstIndex = workspace.pages.firstIndex(where: { $0 === session }), let secondIndex = workspace.pages.firstIndex(where: { $0 === second })
        else { return check("both pages in the tab", false) }
        workspace.select(firstIndex)
        check(
            "the first page again: its inspector at its own size, not the second's",
            await eventually(5) { browser.session === session && inspector.isOpen && near(browser.dockedInspectorSize, sizeA) },
            "has \(browser.dockedInspectorSize.map { "\($0)" } ?? "none"), its own \(sizeA.map { "\($0)" } ?? "none")")
        check("…the second's closed, its size kept", !secondInspector.isOpen && near(second.inspectorSize, sizeB))
        workspace.select(secondIndex)
        check(
            "the second page again: its own size",
            await eventually(5) { browser.session === second && secondInspector.isOpen && near(browser.dockedInspectorSize, sizeB) },
            "has \(browser.dockedInspectorSize.map { "\($0)" } ?? "none"), its own \(sizeB.map { "\($0)" } ?? "none")")
        browser.performBrowserCommand("browser.inspector")
        _ = await eventually(3) { !secondInspector.isOpen }
        if let index = workspace.pages.firstIndex(where: { $0 === second }) { workspace.close(index) }
        check("the second page closed, the first's inspector back", await eventually(5) { browser.session === session && inspector.isOpen })
        _ = await columnsSettled()
    }

    /// Browser Stage 1's keys box: ⌥⌘I, ⌥⌘C and ⇧⌘C pressed with the page
    /// focused, View ▸ Develop's rows, and ⌥⌘I in a terminal pane — Ghostty's
    /// binding, which says its inspector isn't part of Overterm, and the
    /// page's inspector left shut.
    private func inspectorKeyChecks(tab: Tab, session: BrowserSession, browser: BrowserViewController) async {
        let inspector = BrowserInspector(session.webView)
        let pageArea = browser.pageContainer.superview
        func items(_ menu: NSMenu?) -> [NSMenuItem] { (menu?.items ?? []).flatMap { [$0] + items($0.submenu) } }
        let all = items(NSApp.mainMenu)
        let rows: [(id: String, title: String, key: String)] = [
            ("browser.inspector", "Show Web Inspector", "⌥⌘I"), ("browser.console", "Show JavaScript Console", "⌥⌘C"),
            ("browser.selectElement", "Start Element Selection", "⇧⌘C"),
        ]
        window.makeFirstResponder(session.webView)
        for row in rows {
            let item = all.first { $0.identifier?.rawValue == row.id }
            check("View ▸ Develop has \(row.title)", item?.title == row.title && item?.parent?.title == "Develop", item?.title ?? "missing")
            // Their keys act only while a browser has the keyboard
            // (`KeyCommand.browser`): elsewhere ⌥⌘I is Ghostty's, ⌥⌘C New
            // Claude Tab, ⇧⌘C Copy Output — so the rows carry none, and
            // their tooltips name the key.
            check(
                "…carrying no key of its own, its tooltip naming \(row.key)",
                item?.keyEquivalent == "" && item?.toolTip?.hasPrefix(row.key) == true, "\(item?.keyEquivalent ?? "-") \(item?.toolTip ?? "no tooltip")")
            check("…enabled with the page focused", item.map { app.validateMenuItem($0) } == true)
        }
        if inspector.isOpen { browser.performBrowserCommand("browser.inspector") }
        _ = await eventually(3) { !inspector.isOpen }

        // ⌥⌘I: the inspector, open and shut.
        var by = pressKey("i", keyCode: 34, [.command, .option])
        check("⌥⌘I with the page focused opens the Web Inspector", await eventually(5) { inspector.isOpen }, "taken by \(by)")
        by = pressKey("i", keyCode: 34, [.command, .option])
        check("…and again shuts it", await eventually(3) { !inspector.isOpen }, "taken by \(by)")
        window.makeFirstResponder(session.webView)

        // ⌥⌘C: the Console, from another of its tabs.
        browser.performBrowserCommand("browser.pageSource")
        _ = await eventually(5) { inspector.isOpen }
        var shown = ""
        _ = await eventuallyAsync(5) {
            shown = await self.inspectorTab(in: pageArea)
            return shown != "console" && !shown.hasPrefix("error") && shown != "undefined"
        }
        let before = shown
        window.makeFirstResponder(session.webView)
        by = pressKey("c", keyCode: 8, [.command, .option])
        let console = await eventuallyAsync(5) {
            shown = await self.inspectorTab(in: pageArea)
            return shown == "console"
        }
        check("⌥⌘C with the page focused shows the inspector's Console", console && inspector.isOpen, "taken by \(by), \(before) then \(shown)")

        // ⇧⌘C: picking an element in the page.
        window.makeFirstResponder(session.webView)
        by = pressKey("c", keyCode: 8, [.command, .shift])
        check("⇧⌘C with the page focused starts picking an element", await eventually(5) { inspector.isOpen && inspector.isSelectingElement }, "taken by \(by)")
        if inspector.isSelectingElement { inspector.toggleElementSelection() }

        // The menu's rows do the same, the page focused or not.
        browser.performBrowserCommand("browser.inspector")
        _ = await eventually(3) { !inspector.isOpen }
        app.toggleWebInspector(nil)
        check("Show Web Inspector's row opens it", await eventually(5) { inspector.isOpen })
        browser.performBrowserCommand("browser.pageSource")
        _ = await eventuallyAsync(2) { await self.inspectorTab(in: pageArea) != "console" }
        app.showWebConsole(nil)
        check("Show JavaScript Console's row shows the Console", await eventuallyAsync(5) { await self.inspectorTab(in: pageArea) == "console" })
        app.startElementSelection(nil)
        check("Start Element Selection's row starts picking", await eventually(5) { inspector.isSelectingElement })
        if inspector.isSelectingElement { inspector.toggleElementSelection() }
        browser.performBrowserCommand("browser.inspector")
        check("…and shut again", await eventually(3) { !inspector.isOpen })

        // ⌥⌘I in a terminal pane: Ghostty's binding, as before Overterm had
        // a browser — its answer is that the terminal inspector isn't part
        // of Overterm (`GhosttyDefaultKeys`) — never the page's inspector.
        // In a low window the presses above took the column wide, over the
        // terminal: a pane nobody sees is sent no key.
        if browser.isZoomed {
            app.setZoomed(nil)
            _ = await columnsSettled()
        }
        let pane = tab.terminal
        check("the terminal pane takes the keyboard", window.makeFirstResponder(pane) && !pane.isHiddenOrHasHiddenAncestor)
        let blocks = app.blocks(of: pane)
        by = pressKey("i", keyCode: 34, [.command, .option])
        check(
            "⌥⌘I in a terminal pane is Ghostty's: its header says the terminal inspector isn't part of Overterm",
            await eventually(3) { blocks.notice?.text == GhosttyDefaultKeys.unavailable("inspector") }, "taken by \(by), \(blocks.notice?.text ?? "nothing said")")
        _ = await eventually(1) { inspector.isOpen }
        check("…and the browser's inspector stays shut", !inspector.isOpen && !session.inspectorWanted)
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

        await inspectorSizeChecks(tab: tab, session: session, browser: browser)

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
        await inspectorKeyChecks(tab: tab, session: session, browser: browser)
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
