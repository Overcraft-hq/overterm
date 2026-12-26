#if E2E
import AppKit
import WebKit

/// BROW-G8: a store per checkout keeps two checkouts' sessions on one
/// address apart; Clear This Site's Data and Clear All Browser Data take
/// what they say from the store the tab's pages use, and an agent's pages
/// are in that same store. The echo server's `/cookie/set` and
/// `/cookie/get` on 127.0.0.1: nothing leaves the machine, and the
/// stores are this run's own, in memory.
extension E2ERunner {
    func browserSiteDataChecks() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let base = server.baseURL
        check("the shared store is this run's, in memory", !BrowserDataStores.shared.isPersistent)

        // Two checkouts of the same app.
        func checkout(_ name: String) -> URL {
            let folder = scratch.appendingPathComponent("site-data/\(name)", isDirectory: true)
            try? FileManager.default.createDirectory(at: folder.appendingPathComponent(".git"), withIntermediateDirectories: true)
            return folder
        }
        let first = checkout("shop"), second = checkout("shop-feature")
        Settings.shared.set("browser.isolation", .string("checkout"))
        defer { Settings.shared.set("browser.isolation", nil) }

        var made: [Tab] = []
        defer { app.closeTabsWithoutAsking(made) }
        func tab(in folder: URL) -> Tab? {
            app.newTab(nil)
            guard let tab = app.store.selected else { return nil }
            tab.attachedCheckout = folder
            made.append(tab)
            return tab
        }
        guard let a = tab(in: first), let b = tab(in: second) else { return check("two tabs", false) }
        func page(_ tab: Tab, _ path: String) async -> BrowserSession? {
            let target = URL(string: base + path)!
            app.openInBrowser(target, for: tab)
            guard let session = app.browserWorkspaces[tab.id]?.active else { return nil }
            // Its own document, not the one before it: the address the page itself says.
            _ = await eventually(5) { session.url == target && !session.isLoading }
            for _ in 0..<50 {
                if (try? await session.evaluate("location.href")) == target.absoluteString { break }
                await pause(0.1)
            }
            return session
        }
        var reads = 0
        func cookies(_ tab: Tab) async -> String {
            reads += 1
            guard let session = await page(tab, "/cookie/get?read=\(reads)") else { return "no page" }
            return ((try? await session.evaluate("document.body.innerText")) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard let pageA = await page(a, "/cookie/set?session=a"), let pageB = await page(b, "/cookie/set?session=b") else {
            return check("each tab has a browser", false)
        }
        let storeA = pageA.webView.configuration.websiteDataStore, storeB = pageB.webView.configuration.websiteDataStore
        check(
            "one store per checkout: each its own, neither the shared one",
            storeA !== storeB && storeA !== BrowserDataStores.shared && storeB !== BrowserDataStores.shared)
        check("…kept in memory in a scenario", !storeA.isPersistent && !storeB.isPersistent)
        check("the first checkout is signed in as itself", await cookies(a) == "session=a")
        check("…and the second as itself, on the same address", await cookies(b) == "session=b")

        // An agent's pages are the tab's: the same store.
        if let workspace = app.browserWorkspaces[a.id] {
            try? await workspace.openTab(URL(string: base + "/cookie/get?agent=1"), timeout: 5)
            check("an agent's new page uses its tab's store", workspace.active?.webView.configuration.websiteDataStore === storeA)
            let text = (try? await workspace.active?.evaluate("document.body.innerText")) ?? ""
            check("…and reads that checkout's cookies", text.contains("session=a"), text)
            if let index = workspace.pages.indices.last { workspace.close(index) }
        }

        // The toolbar's eraser: this site's data, then everything.
        app.store.select(a)
        if !(app.browserItem?.isCollapsed == false) { app.toggleBrowser(nil) }
        check("the toolbar has the eraser, hidden by default", app.browser?.view.findView(id: "browserSiteData")?.isHidden == true)
        check(
            "…and ⋯ has Site Data",
            app.browser?.developToolbarMenu().items.contains { $0.identifier?.rawValue == "browserDevelopMenu.siteData" && $0.submenu != nil } == true)
        _ = await eventually(3) { self.app.browser?.workspace === self.app.browserWorkspaces[a.id] }
        let menu = app.browser?.siteDataMenu().items ?? []
        let items = menu.map(\.title)
        check(
            "its menu names the site", items == ["Shields for 127.0.0.1", "", "Clear This Site's Data (127.0.0.1)", "Clear All Browser Data…"], "\(items)")
        check("Shields greyed on this Mac's own server", menu.first?.isEnabled == false && menu.first?.state == .off)
        let removed = await app.browserWorkspaces[a.id]?.clearSiteData() ?? 0
        let afterClear = await cookies(a)
        check("Clear This Site's Data signs the first checkout out", afterClear == "", "\(removed) removed, then \(afterClear)")
        check("…and leaves the second checkout's", await cookies(b) == "session=b")
        let question = BrowserDataStores.clearAllQuestion(checkout: BrowserDataStores.checkout(of: storeB))
        check(
            "Clear All asks first, naming the checkout",
            question.title == "Clear All Browser Data?" && question.detail.contains("(shop-feature)"), question.detail)
        await app.browserWorkspaces[b.id]?.clearAllData()
        let afterAll = await cookies(b)
        check("…and clears that store", afterAll == "", afterAll)

        // Today's shared store stays the default.
        Settings.shared.set("browser.isolation", nil)
        if let c = tab(in: first), let pageC = await page(c, "/echo") {
            check("shared by default", pageC.webView.configuration.websiteDataStore === BrowserDataStores.shared)
        } else {
            check("a third tab", false)
        }
    }
}

extension NSView {
    /// A subview by its identifier, depth first.
    fileprivate func findView(id: String) -> NSView? {
        if identifier?.rawValue == id { return self }
        for view in subviews { if let found = view.findView(id: id) { return found } }
        return nil
    }
}
#endif
