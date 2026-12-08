#if E2E
import AppKit
import WebKit

/// BROW-N7, the console area's Storage tab: a page of the echo server's
/// (127.0.0.1, the scenario's own) with a cookie, an HttpOnly cookie, a
/// localStorage and a sessionStorage value — and a script that replaced
/// `Storage.prototype.getItem` in its own world. Read only while the tab
/// shows, masked until a row's Show, Delete and Clear asked first. No
/// value is ever in a check's detail: names and counts only.
extension E2ERunner {
    func browserStorageChecks(workspace: BrowserWorkspace) async {
        guard let browser = app.browser else { return check("a browser", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let cookieValue = "site-cookie-value-2236"
        let httpOnlyValue = "site-httponly-value-1732"
        let localValue = "site-local-value-4142"
        let sessionValue = "site-session-value-6180"
        let page = """
            <html><head><title>Site data</title></head><body><h1>Site data</h1><script>
            localStorage.setItem('site_note', '\(localValue)');
            localStorage.setItem('site_other', 'kept-until-clear');
            sessionStorage.setItem('site_tab', '\(sessionValue)');
            document.cookie = 'site_c=\(cookieValue); path=/';
            Storage.prototype.getItem = function () { return 'forged-by-the-page'; };
            </script></body></html>
            """
        server.serve("/site-data.html", type: "text/html", body: Data(page.utf8))
        let shownBefore = workspace.activeIndex
        browser.showConsoleArea(.console)
        let readsBefore = browser.siteDataReads
        let session = workspace.newPage(URL(string: "\(server.baseURL)/site-data.html"))
        let store = session.webView.configuration.websiteDataStore.httpCookieStore
        if let httpOnly = HTTPCookie(properties: [
            .name: "site_sid", .value: httpOnlyValue, .domain: "127.0.0.1", .path: "/", HTTPCookiePropertyKey("HttpOnly"): "TRUE",
        ]) {
            await store.setCookie(httpOnly)
        }
        let confirm = BrowserViewController.confirmSiteData
        var asked: [WriteConfirmation] = []
        var answer = false
        BrowserViewController.confirmSiteData = { question, _ in
            asked.append(question)
            return answer
        }
        defer {
            BrowserViewController.confirmSiteData = confirm
            browser.showConsoleArea(nil)
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
        }
        check("the site data page loads", await eventually(5) { session.title == "Site data" && !session.isLoading }, session.title)
        let panel = browser.siteDataPanel
        check(
            "nothing of the page's cookies or storage is read while the Storage tab doesn't show",
            browser.siteDataReads == readsBefore && panel.rows.isEmpty && panel.isHidden, "\(browser.siteDataReads - readsBefore) reads, \(panel.rows.count) rows")

        browser.showConsoleArea(.storage)
        func row(_ store: BrowserSiteData.Store, _ name: String) -> BrowserSiteData.Row? { panel.rows.first { $0.store == store && $0.name == name } }
        func names() -> String { panel.rows.map { "\($0.store.rawValue):\($0.name)" }.joined(separator: ", ") }
        check(
            "the Storage tab lists the page's cookies, localStorage and sessionStorage",
            await eventually(5) { row(.cookie, "site_c") != nil && row(.local, "site_note") != nil && row(.session, "site_tab") != nil } && !panel.isHidden
                && browser.showsStorage, names())
        check("…read once for it", browser.siteDataReads == readsBefore + 1, "\(browser.siteDataReads - readsBefore)")
        let sid = row(.cookie, "site_sid")
        check(
            "an HttpOnly cookie is listed and says so", sid?.httpOnly == true && sid.map { BrowserSiteData.details($0).contains("HttpOnly") } == true && sid?.value == httpOnlyValue,
            names())
        check(
            "the values are the store's own, whatever the page did to Storage.prototype",
            row(.local, "site_note")?.value == localValue && row(.session, "site_tab")?.value == sessionValue && row(.cookie, "site_c")?.value == cookieValue)
        let forged = (try? await session.evaluate("localStorage.getItem('site_note')")) ?? ""
        check("…which the page's own world still sees forged", forged == "forged-by-the-page")
        check("the summary names the origin", panel.summaryText.hasPrefix(server.baseURL + " — "), panel.summaryText)
        check(
            "every value is masked until its Show", !panel.rows.isEmpty && panel.rows.allSatisfy { panel.shownValue($0) == "••••••" || $0.value.isEmpty },
            "\(panel.rows.filter { panel.shownValue($0) != "••••••" }.map(\.name))")
        if let note = row(.local, "site_note") {
            panel.toggleShown(note)
            check(
                "Show shows that row's value, the others stay masked",
                panel.shownValue(note) == localValue && panel.rows.filter { $0.id != note.id }.allSatisfy { panel.shownValue($0) == "••••••" })
            panel.toggleShown(note)
            check("…and Hide masks it again", panel.shownValue(note) == "••••••")
        }

        // The tab follows its page, and only while it shows.
        var reads = browser.siteDataReads
        session.reload()
        check("a reload is read again while the tab shows", await eventually(5) { browser.siteDataReads > reads && !session.isLoading }, "\(browser.siteDataReads - reads)")
        browser.showConsoleArea(.console)
        check("another tab of the console area drops what was read", panel.rows.isEmpty && panel.snapshot == nil && panel.isHidden)
        reads = browser.siteDataReads
        session.reload()
        _ = await eventually(5) { !session.isLoading }
        await pause(0.3)
        check("…and a reload then reads nothing", browser.siteDataReads == reads && panel.rows.isEmpty, "\(browser.siteDataReads - reads)")
        browser.showConsoleArea(.storage)
        check("shown again, it is read again", await eventually(5) { row(.local, "site_note") != nil && row(.cookie, "site_sid") != nil }, names())

        // Delete: asked first; a no deletes nothing.
        func keys(_ storage: String) async -> String { (try? await session.evaluate("Object.keys(\(storage)).sort().join(',')")) ?? "?" }
        func cookieNames() async -> [String] { await store.allCookies().filter { $0.domain == "127.0.0.1" }.map(\.name).sorted() }
        func clean(_ question: WriteConfirmation) -> Bool {
            ![cookieValue, httpOnlyValue, localValue, sessionValue].contains { question.detail.contains($0) || question.title.contains($0) }
        }
        if let note = row(.local, "site_note") {
            await browser.deleteSiteData(note)
            check(
                "Delete asks first, naming the key and never its value",
                asked.count == 1 && asked[0].title == "Delete this stored value?" && asked[0].destroys && asked[0].scope == server.baseURL && asked[0].detail.contains("“site_note”")
                    && clean(asked[0]), "\(asked.count)")
            let kept = await keys("localStorage")
            check("…and a no deletes nothing", kept == "site_note,site_other", kept)
            answer = true
            await browser.deleteSiteData(note)
            let left = await keys("localStorage")
            check("…a yes deletes that key alone", left == "site_other" && asked.count == 2, left)
            check("…and the tab is read again without it", await eventually(3) { row(.local, "site_note") == nil && row(.local, "site_other") != nil }, names())
        } else {
            check("a localStorage row to delete", false, names())
        }
        if let sid = row(.cookie, "site_sid") {
            await browser.deleteSiteData(sid)
            let left = await cookieNames()
            check(
                "an HttpOnly cookie is deleted from the page's store, asked as a cookie",
                !left.contains("site_sid") && left.contains("site_c") && asked.last?.title == "Delete this cookie?" && asked.last.map(clean) == true, "\(left)")
        } else {
            check("the HttpOnly cookie's row to delete", false, names())
        }

        // Clear: the origin's cookies and both storages, asked first.
        _ = await eventually(3) { row(.cookie, "site_sid") == nil && row(.cookie, "site_c") != nil }
        answer = false
        let cookiesShown = panel.snapshot?.count(.cookie) ?? -1
        await browser.clearShownSiteData()
        let question = asked.last
        check(
            "Clear asks first, counting what goes",
            question?.title == "Clear this site's cookies and storage?" && question?.destroys == true && question?.scope == server.baseURL
                && question?.detail.contains("the \(cookiesShown) cookie") == true && question.map(clean) == true, question?.detail ?? "not asked")
        let keptCookies = await cookieNames()
        check("…and a no clears nothing", keptCookies.contains("site_c") && row(.session, "site_tab") != nil, "\(keptCookies)")
        answer = true
        await browser.clearShownSiteData()
        let cookiesLeft = await cookieNames()
        let localLeft = await keys("localStorage")
        let sessionLeft = await keys("sessionStorage")
        check(
            "…a yes removes the host's cookies and empties both storages", cookiesLeft.isEmpty && localLeft.isEmpty && sessionLeft.isEmpty,
            "\(cookiesLeft) local:\(localLeft) session:\(sessionLeft)")
        check(
            "…and the tab says there is nothing left",
            await eventually(3) { panel.rows.isEmpty && panel.messageText.contains("No cookies or stored values for \(server.baseURL)") }, "\(names()) \(panel.messageText)")
    }
}
#endif
