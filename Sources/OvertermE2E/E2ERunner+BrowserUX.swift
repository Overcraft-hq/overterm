#if E2E
import AppKit

/// The browser column's UX items (issue-tracker#78), run inside the
/// `browser` scenario: each asks the window and the views, or sends the
/// menu's own actions — never the system's input.
extension E2ERunner {
    /// BROW-U3: the address field from anywhere, and ⌘K's rows.
    func browserFocusAddressChecks(tab: Tab, second: URL) async {
        app.closeBrowser()
        check("the column is shut", await eventually(2) { self.app.browserItem?.isCollapsed == true })
        app.focusBrowserAddress(nil)
        check(
            "Focus the Browser's Address opens the column on the browser",
            await eventually(2) { self.app.browserItem?.isCollapsed == false && self.app.browserColumn?.mode == .web })
        check(
            "…with the keyboard in the address field",
            await eventually(2) { (self.window.firstResponder as? NSTextView)?.delegate === self.app.browser?.address },
            "\(window.firstResponder.map { "\(Swift.type(of: $0))" } ?? "nothing")")
        // Opened while the close still animated: the close's end used to
        // collapse it again a moment later, its button still lit.
        await pause(0.8)
        check(
            "…and it stays open once the close's animation has ended",
            app.browserItem?.isCollapsed == false && app.browserButton.isOpen, "collapsed \(app.browserItem?.isCollapsed as Any)")
        app.focusBrowserAddress(nil)
        check("asked again, it never shuts the column (⇧⌘B does)", app.browserItem?.isCollapsed == false)
        check("it is a command, in the menu, with a key of its own", KeyCommands.byID["browser.focusAddress"]?.defaultKey != nil)

        let items = app.browserPaletteItems()
        guard let open = items.first(where: { $0.id == "a.openInBrowser" }) else { return check("⌘K offers Open in Browser…", false) }
        check("⌘K offers Open in Browser…, with a field for the address", open.placeholders == ["address"])
        // Beside, as set: full size its page would start locked, in every tab's browser.
        Settings.shared.set("browser.opensIn", .string("column"))
        open.perform(true, ["address": second.absoluteString])
        check(
            "…which opens what is typed in this tab's browser",
            await eventually(5) { self.app.browserWorkspaces[tab.id]?.pages.contains { $0.url?.lastPathComponent == second.lastPathComponent } == true },
            "\(app.browserWorkspaces[tab.id]?.pages.map { $0.url?.absoluteString ?? "-" } ?? [])")
        Settings.shared.set("browser.opensIn", nil)
    }

    private static func subviews(of view: NSView) -> [NSView] { view.subviews + view.subviews.flatMap(subviews(of:)) }

    /// BROW-U4: a server started while the empty column shows is offered
    /// at once, not after a tab switch — and ⌘K has a row for it (U3).
    func browserPortsChecks() async {
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab for a server", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        if app.browserItem?.isCollapsed != false { app.focusBrowserAddress(nil) }
        check(
            "the new tab's column is the empty one", await eventually(3) { self.app.browser?.workspace == nil && self.app.browser?.offeredPorts.isEmpty == true },
            "\(app.browser?.offeredPorts ?? [])")
        // Opening the column that way puts the keyboard in the address field
        // (asked again a turn later): the command below is the terminal's,
        // or it is typed into the address and searched for on the web.
        await pause(0.2)
        _ = app.focusColumn(.terminal)
        check(
            "the terminal has the keyboard back", await eventually(3) { self.window.firstResponder === tab.terminal },
            "\(window.firstResponder.map { "\(Swift.type(of: $0))" } ?? "nothing")")
        let port = Self.freePort()
        await runAndExpect(
            "nc -l 127.0.0.1 \(port) >/dev/null 2>&1 & echo up > \(out("browser-port").path)", file: out("browser-port"), content: "up",
            "a server starts with the column open")
        check(
            "its port is offered without a tab switch", await eventually(15) { self.app.browser?.offeredPorts.contains(port) == true },
            "offered \(app.browser?.offeredPorts ?? []), the tab's \(tab.ports.map(\.port))")
        check(
            "…and ⌘K has a row to open it", app.browserPaletteItems().contains { $0.title.hasSuffix(":\(port) in Browser") },
            app.browserPaletteItems().map(\.title).joined(separator: ", "))
        // Its button offers both sizes, and says what ⌥-click does.
        let button = app.browser.flatMap { browser in
            Self.subviews(of: browser.view).compactMap { $0 as? NSButton }.first { $0.identifier?.rawValue == "browserPort-\(port)" }
        }
        check(
            "the new page's button has Open Full Size and Open Beside in its menu",
            button?.menu?.items.map(\.title) == ["Open Full Size", "Open Beside"], "\(button?.menu?.items.map(\.title) ?? [])")
        check(
            "…and its tooltip names ⌥-click as the keys are drawn", button?.toolTip?.contains(KeyHints.click(option: true)) == true,
            button?.toolTip ?? "no button")
    }

    /// BROW-U5: a link from outside the browser doesn't take the place of
    /// the page you were looking at — the echo server's page on two hosts,
    /// `localhost` and `127.0.0.1`, as two sites.
    func browserLinkPlacementChecks() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab for links", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        let site = "http://localhost:\(server.port)"
        app.openInBrowser(URL(string: "\(site)/echo?a=1")!, for: tab)
        guard let workspace = app.browserWorkspaces[tab.id], let first = workspace.active else { return check("the tab has a browser", false) }
        app.openInBrowser(URL(string: "\(site)/echo?b=2")!, for: tab)
        check("a link on the page's own site loads in it", workspace.pages.count == 1 && workspace.active === first, "\(workspace.pages.count) pages")
        let other = URL(string: "http://127.0.0.1:\(server.port)/echo?docs=1")!
        app.openInBrowser(other, for: tab)
        check(
            "a link to another site opens a page of its own, the first kept",
            workspace.pages.count == 2 && workspace.active !== first && workspace.pages.contains { $0 === first }, "\(workspace.pages.count) pages")
        app.openInBrowser(URL(string: "\(site)/echo?c=3")!, for: tab)
        check("back on the first site, its page shows again", workspace.pages.count == 2 && workspace.active === first, "\(workspace.pages.count) pages")
        check(
            "…and loads the link", await eventually(5) { first.url?.query == "c=3" && !first.isLoading }, first.url?.absoluteString ?? "-")
    }

    /// BROW-U12: find in the page and its zoom, while the browser has the
    /// keyboard — through the view controller's own entry points, as its
    /// keys call them.
    func browserFindAndZoomChecks(session: BrowserSession) async {
        guard let browser = app.browser else { return check("a browser", false) }
        browser.showFind()
        check("⌘F shows the find bar, with the keyboard in it", browser.isFindShown && (window.firstResponder as? NSTextView)?.delegate === browser.findField)
        browser.findField.stringValue = "Hello"
        browser.find(backwards: false)
        check("it finds what the page says", await eventually(3) { browser.lastFindMatched == true }, "\(browser.lastFindMatched as Any)")
        browser.findField.stringValue = "nowhere-on-this-page"
        browser.find(backwards: false)
        check("…and says when it isn't there", await eventually(3) { browser.lastFindMatched == false }, "\(browser.lastFindMatched as Any)")
        browser.hideFind()
        check("Done hides it", !browser.isFindShown)

        let site = BrowserZoom.site(of: session.url) ?? "-"
        browser.zoomPage(1)
        check("⌘+ zooms the page a step", abs(session.webView.pageZoom - 1.15) < 0.001, "\(session.webView.pageZoom)")
        check("…remembered for its site", abs(BrowserZoom.zoom(for: site) - 1.15) < 0.001, "\(BrowserZoom.zoom(for: site))")
        browser.zoomPage(-1)
        browser.zoomPage(-1)
        check("⌘− steps down", abs(session.webView.pageZoom - 0.85) < 0.001, "\(session.webView.pageZoom)")
        browser.zoomPage(0)
        check("⌘0 is actual size again, and forgotten", session.webView.pageZoom == 1 && BrowserZoom.zoom(for: site) == 1)
    }

    /// BROW-U6: the console's timestamps, chips, filter, height and
    /// Preserve Log, and a new line added to what is shown.
    func browserConsoleChecks(session: BrowserSession) async {
        guard let browser = app.browser else { return check("a browser", false) }
        if !browser.isConsoleOpen { browser.toggleConsole() }
        defer { if browser.isConsoleOpen { browser.toggleConsole() } }
        check(
            "the console shows the page's log, each line with its time",
            await eventually(3) {
                browser.consoleShownText.contains("boom on load")
                    && browser.consoleShownText.range(of: #"\d\d:\d\d:\d\d\.\d\d\d ERROR"#, options: .regularExpression) != nil
            }, browser.consoleShownText)
        browser.setConsoleFilter(BrowserConsoleFilter(levels: [.warnings]))
        check("a level's chip hides the others", !browser.consoleShownText.contains("boom on load"), browser.consoleShownText)
        browser.setConsoleFilter(BrowserConsoleFilter(text: "BOOM"))
        check("the filter keeps the lines that say it", browser.consoleShownText.contains("boom on load"), browser.consoleShownText)
        browser.setConsoleFilter(BrowserConsoleFilter())
        _ = try? await session.evaluate("console.log('a line logged later'); 1")
        check(
            "a new line is added to what shows", await eventually(3) { browser.consoleShownText.hasSuffix("a line logged later\n") },
            String(browser.consoleShownText.suffix(120)))
        browser.setConsoleHeight(240)
        check("the console is as tall as it is dragged", abs(browser.openConsoleHeight - 240) < 0.5, "\(browser.openConsoleHeight)")
        browser.setConsoleHeight(160)

        BrowserSession.preservesLog = true
        session.reload()
        check(
            "with Preserve Log a new page's log goes on under a line naming it",
            await eventually(5) {
                !session.isLoading && session.console.contains { $0.level == BrowserSession.navigationLevel }
                    && session.console.count { $0.message.contains("boom on load") } >= 2
            }, session.consoleText())
        check("…and the line shows", await eventually(3) { browser.consoleShownText.contains("──── Navigated to") }, String(browser.consoleShownText.suffix(160)))
        BrowserSession.preservesLog = false
        session.reload()
        check(
            "without it, the new page's log starts empty",
            await eventually(5) {
                !session.isLoading && !session.console.contains { $0.level == BrowserSession.navigationLevel }
                    && session.console.contains { $0.message.contains("boom on load") }
            }, session.consoleText())
    }

    /// BROW-U7: a page's tab menu — Duplicate, Copy Address, Close Other
    /// Tabs — and ⇧⌘T's Reopen Closed Tab, through the menu's own actions.
    func browserTabMenuChecks(workspace: BrowserWorkspace, session: BrowserSession) async {
        guard let browser = app.browser, let index = workspace.pages.firstIndex(where: { $0 === session }), let url = session.url,
            let menu = browser.tabMenu(for: index)
        else { return check("a page's tab has a menu", false) }
        func choose(_ id: String) {
            guard let item = menu.items.first(where: { $0.identifier?.rawValue == id }), let action = item.action else {
                return check("the tab menu has \(id)", false)
            }
            NSApp.sendAction(action, to: item.target, from: item)
        }
        // BROW-G10: the page's own reload on save, over the setting (off by default).
        let reloadItem = menu.items.first { $0.identifier?.rawValue == "browserTabReloadOnSave" }
        check("the tab menu shows the page's reload on save as the setting's", reloadItem?.state == (Settings.shared.browserReloadOnSave ? .on : .off))
        choose("browserTabReloadOnSave")
        check("…and turns it the other way for this page alone", session.reloadsOnSave == !Settings.shared.browserReloadOnSave, "\(session.reloadsOnSave as Any)")
        session.reloadsOnSave = nil
        choose("browserTabCopy")
        check("Copy Address puts the page's address on the clipboard", ImagePaste.pasteboard.string(forType: .string) == url.absoluteString)
        choose("browserTabDuplicate")
        check(
            "Duplicate opens the page again beside it", await eventually(5) { workspace.pages.count == 2 && workspace.active?.url == url },
            "\(workspace.pages.map { $0.url?.absoluteString ?? "-" })")
        guard let keep = workspace.pages.firstIndex(where: { $0 === session }), let again = browser.tabMenu(for: keep) else { return }
        if let item = again.items.first(where: { $0.identifier?.rawValue == "browserTabCloseOthers" }), let action = item.action {
            NSApp.sendAction(action, to: item.target, from: item)
        }
        check("Close Other Tabs leaves this one", workspace.pages.count == 1 && workspace.active === session, "\(workspace.pages.count)")
        check("…and remembers the one it closed", workspace.closedPages.last == url, "\(workspace.closedPages)")
        browser.reopenClosedPage()
        check("⇧⌘T opens it again", workspace.pages.count == 2 && workspace.active !== session, "\(workspace.pages.count)")
        if let reopened = workspace.pages.firstIndex(where: { $0 !== session }) { browser.closePage(reopened) }
        workspace.select(workspace.pages.firstIndex { $0 === session } ?? 0)
    }
}
#endif
