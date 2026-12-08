#if E2E
import AppKit

/// BROW-N3, a background tab's page and its tab's attention, against the
/// echo server (127.0.0.1, the scenario's own): with another tab in front
/// the page is parked and keeps running —
/// - a plain `console.error` marks nothing;
/// - an error nobody catches marks the tab, once however often it is
///   thrown; an unhandled rejection and a failed request are counted
///   beside it, in the tab's note and on the page's row in the rail;
/// - Ask Why hands the uncaught error and the page's address over;
/// - looked at, the count goes; a new load says the same error again;
/// - a load that fails outright (its server gone) marks the tab too;
/// - off in Settings ▸ Browser, nothing is marked.
extension E2ERunner {
    func browserErrorAttentionChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the attention's echo server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve("/attention.html", type: "text/html", body: Data("<html><head><title>Attention</title></head><body>quiet</body></html>".utf8))
        let address = URL(string: "\(server.baseURL)/attention.html?session_token=attention-token-7719")!

        app.store.select(tab)
        guard let workspace = app.browserWorkspace(for: tab) else { return check("the tab has a browser", false) }
        let shownBefore = workspace.activeIndex
        workspace.newPage(address)
        guard let session = workspace.active else { return check("a page for the attention", false) }
        check("the quiet page loads", await eventually(8) { !session.isLoading && session.title == "Attention" }, session.title)

        // Another tab in front: this one's page is parked, and runs on.
        app.newTab(nil)
        guard let other = app.store.selected, other !== tab else { return check("a tab in front of the page's", false) }
        defer {
            Settings.shared.set("browser.errorAttention", nil)
            app.closeTabsWithoutAsking([other])
            app.store.select(tab)
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
            tab.activity = TabActivity()
        }
        check("behind another tab, the page is parked", await eventually(3) { BrowserParking.shared.holds(session.webView) })
        check("the setting is on by default", Settings.shared.browserErrorAttention)
        tab.activity = TabActivity()
        session.problemsSeen()
        func run(_ script: String) { session.webView.evaluateJavaScript(script, completionHandler: nil) }
        func logged(_ text: String) -> [BrowserSession.ConsoleEntry] { session.console.filter { $0.level == "error" && $0.message.contains(text) } }

        run("console.error('attention only logged')")
        check("a console.error in a background tab's page is logged", await eventually(5) { !logged("attention only logged").isEmpty })
        await pause(0.2)
        check("…and marks nothing", tab.activity.mark == .none && session.unseenProblems == 0, "\(tab.activity.mark) \(session.unseenProblems)")

        // One place in the page's code throws it: an error is told apart by where it came from.
        run("window.__attentionBreak = () => { throw new Error('attention broke') }")
        run("setTimeout(window.__attentionBreak, 0)")
        check(
            "an uncaught error there marks its tab",
            await eventually(5) { tab.activity.mark == .failed && tab.activity.note?.contains("attention broke") == true },
            "\(tab.activity.mark) \(tab.activity.note ?? "")")
        check("…its note without the address's token", tab.activity.note?.contains("attention-token-7719") == false, tab.activity.note ?? "")
        check("…logged as uncaught, counted once", logged("attention broke").first?.uncaught == true && session.unseenProblems == 1, "\(session.unseenProblems)")
        check("…and the tab is one that needs you", app.store.tabs.filter { $0.activity.needsAttention }.contains { $0 === tab })

        run("setTimeout(window.__attentionBreak, 0); setTimeout(window.__attentionBreak, 10)")
        check("thrown twice more, it is logged each time", await eventually(5) { logged("attention broke").count == 3 }, "\(logged("attention broke").count)")
        check("…and said once", session.unseenProblems == 1 && tab.activity.note?.contains("page problems") == false, tab.activity.note ?? "")

        run("Promise.reject(new Error('attention rejected'))")
        check(
            "an unhandled rejection is the second, and the note counts them",
            await eventually(5) {
                session.unseenProblems == 2 && tab.activity.note?.contains("attention rejected") == true && tab.activity.note?.contains("2 page problems") == true
            }, "\(session.unseenProblems) \(tab.activity.note ?? "")")
        run("fetch('/status/500'); setTimeout(() => fetch('/status/500'), 100)")
        check(
            "a failed request is the third, asked twice and said once",
            await eventually(8) {
                session.network.log.requests.filter { $0.url.path == "/status/500" && $0.isFinished }.count == 2 && session.unseenProblems == 3
            }, "\(session.unseenProblems) \(tab.activity.note ?? "")")
        check("…the mark still the page's", tab.activity.fromPage && tab.activity.mark == .failed)
        let listed = app.pageProblems(of: tab)
        check("the tab's pages count three", listed == 3, "\(listed)")
        if await eventually(5, { other.checkoutSource?.root.standardizedFileURL == tab.checkoutSource?.root.standardizedFileURL && other.checkoutSource != nil }) {
            let row = app.browserPanelInputs().otherTabs.first { $0.id == tab.id }?.pages.first { $0.url == address }
            check("the rail's Browser panel has the count on the page's row", row?.problems == 3, "\(row?.problems ?? -1)")
        }

        // Ask Why: the uncaught error, the page's address masked.
        app.askWhy(aboutPage: session, focus: nil)
        check("Ask Why opens the Ask Agent sheet", await eventually(3) { self.app.askAgent.isOpen && self.window.attachedSheet != nil })
        let why = app.askAgent.selection
        check(
            "…with the uncaught error, the rejection, the failed request and the page's address",
            why.contains("Uncaught:") && why.contains("attention broke") && why.contains("attention rejected") && why.contains("/status/500")
                && why.contains("/attention.html"), String(why.prefix(700)))
        check("…and no secret of its address", !why.contains("attention-token-7719"), why)
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }

        // Looked at: the count goes. A run behind another app never looks
        // (`isVisible`), so there the window is told as a look tells it.
        app.store.select(tab)
        if !(await eventually(1) { self.app.isVisible(tab) && session.unseenProblems == 0 }) { app.pageProblemsSeen(of: tab) }
        check("looked at, the page's count goes", session.unseenProblems == 0 && app.pageProblems(of: tab) == 0)
        tab.activity = TabActivity()
        app.store.select(other)
        _ = await eventually(3) { BrowserParking.shared.holds(session.webView) }

        run("setTimeout(window.__attentionBreak, 0)")
        check("the same error on the same load is not news again", await eventually(5) { logged("attention broke").count == 4 })
        await pause(0.2)
        check("…the tab stays unmarked", tab.activity.mark == .none && session.unseenProblems == 0, "\(tab.activity.mark)")

        // Off in Settings: logged, never marked.
        Settings.shared.set("browser.errorAttention", .bool(false))
        run("setTimeout(() => { throw new Error('attention while off') }, 0)")
        check("off in Settings, an uncaught error is still logged", await eventually(5) { !logged("attention while off").isEmpty })
        await pause(0.2)
        check("…and marks nothing", tab.activity.mark == .none && session.unseenProblems == 0, "\(tab.activity.mark) \(session.unseenProblems)")
        Settings.shared.set("browser.errorAttention", nil)

        // A new load: its errors are news again.
        session.reload()
        _ = await eventually(8) { !session.isLoading && logged("attention broke").isEmpty }
        run("setTimeout(() => { throw new Error('attention broke') }, 0)")
        check(
            "after a reload the same error marks the tab again",
            await eventually(5) { tab.activity.mark == .failed && session.unseenProblems == 1 && tab.activity.note?.contains("attention broke") == true },
            "\(tab.activity.mark) \(session.unseenProblems) \(tab.activity.note ?? "")")

        // The page's own load failing outright: its server gone behind the tab.
        let gone = E2EEchoServer()
        do { try gone.start() } catch { return check("a server to stop", false, "\(error)") }
        let dead = URL(string: "\(gone.baseURL)/gone.html?session_token=attention-token-7719")!
        gone.stop()
        tab.activity = TabActivity()
        session.problemsSeen()
        session.load(dead)
        check(
            "a load that fails outright marks the tab",
            await eventually(8) { tab.activity.mark == .failed && tab.activity.note?.hasPrefix("Page didn't load: 127.0.0.1") == true },
            "\(tab.activity.mark) \(tab.activity.note ?? "")")
        check("…its note without the address's token", tab.activity.note?.contains("attention-token-7719") == false, tab.activity.note ?? "")
        // Overterm's error page loads in its place: the count stays.
        _ = await eventually(5) { !session.isLoading }
        await pause(0.5)
        check("…counted once, Overterm's error page in its place", session.unseenProblems == 1 && tab.activity.fromPage, "\(session.unseenProblems) \(tab.activity.note ?? "")")
        Settings.shared.set("browser.errorAttention", .bool(false))
        tab.activity = TabActivity()
        session.problemsSeen()
        session.load(dead)
        _ = await eventually(8) { session.failedLoad == dead && !session.isLoading }
        await pause(0.5)
        check("off in Settings, a failed load marks nothing", tab.activity.mark == .none && session.unseenProblems == 0, "\(tab.activity.mark)")
        Settings.shared.set("browser.errorAttention", nil)
    }
}
#endif
