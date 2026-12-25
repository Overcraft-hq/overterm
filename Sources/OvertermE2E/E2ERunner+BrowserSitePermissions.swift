#if E2E
import AppKit
import WebKit

/// Daily driver: the site menu on the address field's icon and the site
/// permissions behind it — kept per site and profile in this run's own
/// file; web notifications through the page world's shim, asked once,
/// posted only when allowed (recorded, never posted, in an isolated run);
/// and a page an agent is using refused whatever was decided, the band
/// saying so. Pages are an echo server's on 127.0.0.1.
extension E2ERunner {
    package func browserSitePermissionsChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the site permissions' echo server starts", false, "\(error)") }
        defer { server.stop() }
        app.store.select(tab)
        check(
            "site permissions are this run's own file",
            AppEnvironment.browserSitePermissionsFile.path.hasPrefix(AppEnvironment.supportDirectory.path))
        guard let workspace = app.browserWorkspace(for: tab), let browser = app.browser else { return check("the tab has a browser", false) }
        let page = workspace.newPage(URL(string: server.baseURL + "/cookie/get?site=permissions")!)
        _ = await eventually(5) { !page.isLoading && page.url != nil }
        app.showBrowser(.beside)
        _ = await eventually(3) { browser.session === page }
        let site = server.baseURL
        let store = BrowserSitePermissionStore.shared
        store.forget(site: site, profile: page.profile)
        defer { store.forget(site: site, profile: page.profile) }
        BrowserWebNotifications.posted = []

        // The menu: the connection, the permissions, zoom, site data, Site Settings….
        let menu = browser.siteMenu()
        let ids = menu.items.compactMap { $0.identifier?.rawValue }
        check("the address field's icon is there", browser.siteButton.superview != nil && browser.siteButton.image != nil)
        check("the menu says the connection", ids.contains("browserSiteSecurity") && browser.siteSecurity.kind == .local, "\(browser.siteSecurity)")
        for kind in ["camera", "microphone", "screen", "notifications"] {
            check("…offers \(kind)", ids.contains("browserSitePermission-\(kind)"), "\(ids)")
        }
        check("…zoom, Clear Site Data and Site Settings…", ["browserSiteZoom", "browserSiteClearData", "browserSiteSettings"].allSatisfy(ids.contains), "\(ids)")

        // Block from the menu: kept, ticked next time.
        let camera = menu.items.first { $0.identifier?.rawValue == "browserSitePermission-camera" }?.submenu
        if let block = camera?.items.first(where: { $0.identifier?.rawValue == "browserSitePermission-camera-block" }), let action = block.action {
            NSApp.sendAction(action, to: block.target, from: block)
        }
        check("Block from the menu is kept for the site", store.decision(.camera, site: site, profile: page.profile) == .block)
        check(
            "…and the menu says so",
            browser.siteMenu().items.first { $0.identifier?.rawValue == "browserSitePermission-camera" }?.title == "Camera: Block")

        // Notifications: the page's shim asks; Allow is kept; a notification is posted (recorded).
        func run(_ script: String) async -> String {
            await withCheckedContinuation { (done: CheckedContinuation<String, Never>) in
                page.webView.callAsyncJavaScript(script, arguments: [:], in: nil, in: .page) { result in
                    MainActor.assumeIsolated {
                        switch result {
                        case .success(let value): done.resume(returning: "\(value)")
                        case .failure(let error): done.resume(returning: "error: \(error)")
                        }
                    }
                }
            }
        }
        check("the page sees Notification, not yet decided", await run("return Notification.permission") == "default")
        let asking = Task { @MainActor in await run("return await Notification.requestPermission()") }
        let asked = await eventually(5) {
            if case .permission(.notifications, _) = page.dialogs.first?.dialog.kind { return true }
            return false
        }
        check("requestPermission() asks the person, naming the site", asked, "\(page.dialogs.map(\.dialog.title))")
        if let dialog = page.dialogs.first { page.answer(dialog.id, .ok) }
        check("…Allow answers granted", await asking.value == "granted")
        check("…and is kept for the site", store.decision(.notifications, site: site, profile: page.profile) == .allow)
        _ = await run("new Notification('Build finished', { body: 'all green' }); return 1")
        check("a notification is posted (recorded in an isolated run)", await eventually(3) { BrowserWebNotifications.posted.contains { $0.title == "Build finished" } })

        // Blocked from Settings' store: the page told at once, nothing posted.
        store.set(.block, .notifications, site: site, profile: page.profile)
        check("a change reaches the open page", await eventuallyAsync(3) { await run("return Notification.permission") == "denied" })
        let before = BrowserWebNotifications.posted.count
        // The page's script can't go around the shim: the app checks at every post.
        _ = await run("return await window.webkit.messageHandlers.\(BrowserWebNotifications.handler).postMessage({type: 'show', title: 'sneaky'})")
        check("…and nothing is posted, even sent past the shim", BrowserWebNotifications.posted.count == before)

        // An agent drives the page: refused whatever was decided, the band says so.
        store.set(.allow, .notifications, site: site, profile: page.profile)
        store.forget(site: site, profile: page.profile)
        page.agentCallBegan(asker: "Claude Code in this tab")
        let refused = await run("return await Notification.requestPermission()")
        check("a page an agent drives is refused without a question", refused != "granted" && page.dialogs.isEmpty, refused)
        check("…the band says so", await eventually(2) { browser.drivingWords.contains("agents can never grant") }, browser.drivingWords)
        check("…and nothing was kept for the site", store.decision(.notifications, site: site, profile: page.profile) == .ask)
        page.agentCallEnded(action: nil)
        page.stopAgent()

        // Site Settings… opens Settings ▸ Browser at the list.
        browser.onOpenSiteSettings?()
        check("Site Settings… opens Settings ▸ Browser", await eventually(3) { self.app.store.settingsShowing && self.app.settingsPage.section == .browser })
        app.hideOverlay()
        if let index = workspace.pages.firstIndex(where: { $0 === page }) { workspace.close(index) }
    }
}
#endif
