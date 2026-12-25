#if E2E
import AppKit

/// Browser history: a page visited is in the History view (⌘Y) and comes
/// back as the address field's suggestion as its address is typed — this
/// run's own history file, never the person's. A Private Page is in neither.
extension E2ERunner {
    package func browserHistoryChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the history's echo server starts", false, "\(error)") }
        defer { server.stop() }
        app.store.select(tab)
        guard let workspace = app.browserWorkspace(for: tab) else { return check("the tab has a browser", false) }
        check(
            "history is this run's own file", AppEnvironment.browserHistoryFile.path.hasPrefix(AppEnvironment.supportDirectory.path),
            AppEnvironment.browserHistoryFile.path)
        let visited = URL(string: server.baseURL + "/cookie/get?history=remembered")!
        let page = workspace.newPage(visited)
        _ = await eventually(5) { page.url == visited && !page.isLoading }
        let secret = workspace.newPrivatePage(URL(string: server.baseURL + "/cookie/get?history=private")!)
        _ = await eventually(5) { !secret.isLoading && secret.url != nil }
        await pause(0.3)
        await BrowserHistoryService.shared.flush()

        // ⌘Y: the panel on its History, the page listed.
        app.showBrowserHistory(nil)
        check("⌘Y shows the Browser panel's History", await eventually(3) { self.app.browserPanel.showingHistory && self.app.browserPanel.panelVisible })
        var listed: [BrowserHistory.Entry] = []
        BrowserHistoryService.shared.recent(profile: nil, search: "") { listed = $0 }
        _ = await eventually(3) { !listed.isEmpty }
        check("the page visited is in History", listed.contains { $0.url == visited.absoluteString }, "\(listed.map(\.url))")
        check("…and a Private Page never", !listed.contains { $0.url.contains("history=private") })

        // The address field: typing its address suggests it — from history,
        // the page closed first (open, it would be its Switch to Page row).
        for doomed in [page, secret] { if let index = workspace.pages.firstIndex(where: { $0 === doomed }) { workspace.close(index) } }
        app.showBrowserPage()
        guard let browser = app.browserPageHost.controller ?? app.browser else { return check("a browser to type in", false) }
        // The full size gives its page the keyboard a turn after it shows: typed after that.
        await pause(0.3)
        browser.focusAddress()
        _ = await eventually(2) { browser.address.currentEditor() != nil }
        if let editor = browser.address.currentEditor() as? NSTextView {
            editor.string = "history=rem"
            browser.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: browser.address))
        }
        check(
            "typing part of its address suggests the page from history",
            await eventually(3) { browser.omniboxRows.contains { $0.url == visited && { if case .history = $0.kind { true } else { false } }($0) } },
            "\(browser.omniboxRows.map(\.url))")
        browser.focusAddress()
        if let editor = browser.address.currentEditor() as? NSTextView {
            editor.string = "127.0"
            browser.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: browser.address))
        }
        check(
            "…and an address prefix is completed inline",
            await eventually(3) { (browser.address.currentEditor() as? NSTextView)?.string.hasPrefix("127.0.0.1") == true },
            (browser.address.currentEditor() as? NSTextView)?.string ?? "-")
        browser.address.abortEditing()
        app.browserPanel.showingHistory = false
        if app.isBrowserFullOpen { app.closeOverlay(.browser) }
    }
}
#endif
