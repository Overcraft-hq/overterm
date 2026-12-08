import WebKit
import XCTest

@testable import Overterm

/// BROW-N8: a page kept across tabs — first in whichever tab's browser the
/// column shows, handed on as itself, out of every session but the window's
/// — and never an agent's: every browser tool skips or refuses it; a page
/// moved to another tab is that tab's from then on.
@MainActor
final class BrowserKeepTests: XCTestCase {
    private func url(_ text: String) -> URL { URL(string: text)! }
    private func ids(_ pages: [BrowserSession]) -> [ObjectIdentifier] { pages.map { ObjectIdentifier($0) } }

    func testAKeptPageGoesFirstBeforeThePinnedAndStaysWhenTurnedOff() {
        let workspace = BrowserWorkspace()
        let pinned = workspace.newPage(url("https://pinned.example/"))
        workspace.setPinned(0, true)
        let own = workspace.newPage(url("https://own.example/"))
        let docs = workspace.newPage(url("https://docs.example/"))
        XCTAssertTrue(workspace.active === docs)

        workspace.setKept(docs, true)
        XCTAssertTrue(docs.isKept)
        XCTAssertEqual(ids(workspace.pages), ids([docs, pinned, own]), "first, before the pinned")
        XCTAssertTrue(workspace.active === docs, "the one showing keeps showing")
        XCTAssertEqual(workspace.keptCount, 1)
        XCTAssertEqual(workspace.pinnedCount, 2)

        // A new page goes after the kept and pinned ones, even while the kept one shows.
        let later = workspace.newPage(url("https://later.example/"))
        XCTAssertEqual(ids(workspace.pages), ids([docs, pinned, later, own]))
        // Close Other Tabs leaves it, as it leaves a pinned one.
        workspace.closeOthers(workspace.pages.firstIndex { $0 === own }!)
        XCTAssertEqual(ids(workspace.pages), ids([docs, pinned, own]))
        // Pinning a kept page keeps it first.
        workspace.setPinned(0, true)
        XCTAssertEqual(ids(workspace.pages), ids([docs, pinned, own]))
        workspace.setPinned(0, false)

        // Off: it stays in this browser, first of the rest.
        workspace.setKept(docs, false)
        XCTAssertFalse(docs.isKept)
        XCTAssertEqual(ids(workspace.pages), ids([pinned, docs, own]))
        workspace.closeAll()
    }

    func testKeptPagesAreHandedOnAsThemselvesAndKeepShowing() {
        let first = BrowserWorkspace()
        let second = BrowserWorkspace()
        let a = first.newPage(url("https://a.example/"))
        let docs = first.newPage(url("https://docs.example/"))
        first.setKept(docs, true)
        let b = second.newPage(url("https://b.example/"))
        let web = docs.webView

        first.handKeptPages(to: second)
        XCTAssertEqual(ids(first.pages), ids([a]))
        XCTAssertEqual(ids(second.pages), ids([docs, b]), "first in the strip")
        XCTAssertTrue(second.active === docs, "it showed, so it shows")
        XCTAssertTrue(docs.isKept && docs.webView === web, "the same page, still kept")

        // Not showing: the page showing there keeps showing.
        second.select(1)
        second.handKeptPages(to: first)
        XCTAssertEqual(ids(first.pages), ids([docs, a]))
        XCTAssertTrue(first.active === a, "the tab's own page still shows")
        XCTAssertTrue(second.active === b)
        first.closeAll()
        second.closeAll()
    }

    func testTheTabsSessionLeavesKeptPagesToTheWindowsAndTheyComeBackKept() {
        let workspace = BrowserWorkspace()
        let own = workspace.newPage(url("https://own.example/"))
        let docs = workspace.newPage(url("https://docs.example/"))
        workspace.setKept(docs, true)
        XCTAssertEqual(workspace.savedPages?.urls, [url("https://own.example/")])
        XCTAssertEqual(workspace.keptSavedPages?.urls, [url("https://docs.example/")])
        XCTAssertTrue(workspace.showsKeptPage)
        workspace.select(1)
        XCTAssertTrue(workspace.active === own && !workspace.showsKeptPage)
        workspace.closeAll()

        let restored = BrowserWorkspace()
        let tabs = restored.newPage(url("https://tab.example/"))
        restored.restoreKept(BrowserSavedPages(urls: [url("https://docs.example/")], active: 0), showing: false)
        XCTAssertEqual(restored.pages.map(\.isKept), [true, false])
        XCTAssertEqual(restored.pages.first?.url, url("https://docs.example/"))
        XCTAssertTrue(restored.active === tabs, "not showing when saved: the tab's own page shows")
        restored.restoreKept(BrowserSavedPages(urls: [url("https://more.example/")], active: 0), showing: true)
        XCTAssertEqual(restored.keptCount, 2)
        XCTAssertEqual(restored.active?.url, url("https://more.example/"), "it showed: it shows")
        restored.closeAll()
    }

    func testASuspendedKeptPageIsStillKept() {
        let workspace = BrowserWorkspace()
        let docs = workspace.newPage(url("https://docs.example/"))
        _ = workspace.newPage(url("https://own.example/"))
        workspace.setKept(docs, true)
        XCTAssertTrue(workspace.suspend(docs))
        XCTAssertTrue(workspace.pages[0].isKept && workspace.pages[0].isSuspended)
        workspace.closeAll()
    }

    func testAMovedPageIsNoLongerKept() {
        let first = BrowserWorkspace()
        let second = BrowserWorkspace()
        let docs = first.newPage(url("https://docs.example/"))
        first.setKept(docs, true)
        first.take(docs, endingCalls: BrowserError.movedToTab)
        second.adopt(docs)
        XCTAssertFalse(docs.isKept, "moved, it is its new tab's")
        XCTAssertEqual(second.agentPages.count, 1, "its agents see it")
        XCTAssertEqual(BrowserError.movedToTab.localizedDescription, BrowserKeptPage.movedToOtherTab)
        second.closeAll()
    }

    // MARK: No agent reaches a kept page

    func testTheWorkspaceGivesAgentsOnlyTheTabsOwnPages() async {
        let workspace = BrowserWorkspace()
        let own = workspace.newPage(url("https://own.example/"))
        let docs = workspace.newPage(url("https://docs.example/"))
        workspace.setKept(docs, true)
        XCTAssertTrue(workspace.active === docs)

        let tabs = workspace.tabsDescription { $0.absoluteString }
        XCTAssertFalse(tabs.contains("docs.example"), tabs)
        XCTAssertTrue(tabs.contains("[0]") && tabs.contains("own.example") && tabs.hasPrefix(BrowserKeptPage.tabsNote), tabs)
        XCTAssertNil(workspace.currentURL)
        XCTAssertNil(workspace.agentActionLog)
        XCTAssertNil(workspace.pendingDialog)
        XCTAssertNil(workspace.networkLog(ofTab: nil))
        XCTAssertNil(workspace.url(ofTab: 1), "index 1 is no page of the agent's")
        XCTAssertEqual(workspace.url(ofTab: 0), url("https://own.example/"))
        XCTAssertEqual(workspace.consoleText(onlyErrors: false, limit: 10), "")
        let cookies = await workspace.cookies()
        XCTAssertTrue(cookies.isEmpty)
        for attempt in [
            { try await workspace.snapshot() }, { try await workspace.evaluate("1") },
            { try await workspace.screenshot(masked: true).summary }, { try await workspace.storage(values: false).description },
        ] as [@MainActor () async throws -> String] {
            do {
                _ = try await attempt()
                XCTFail("a kept page answered an agent")
            } catch {
                XCTAssertEqual(error.localizedDescription, BrowserKeptPage.agentRefusal)
            }
        }
        // Nothing held on it either.
        workspace.holdAgentGuard { _ in false }
        XCTAssertFalse(docs.agentActing())
        workspace.releaseAgentGuard(after: 0)
        XCTAssertThrowsError(try workspace.closeTab(1))

        // browser_tab_select picks the tab's own page.
        XCTAssertNoThrow(try workspace.selectTab(0))
        XCTAssertTrue(workspace.active === own)
        XCTAssertFalse(workspace.showsKeptPage)
        XCTAssertEqual(workspace.currentURL, url("https://own.example/"))
        workspace.closeAll()
    }

    func testKeepingEndsAnAgentsCallOnThePage() async throws {
        let workspace = BrowserWorkspace()
        let page = workspace.newPage()
        page.webView.loadHTMLString("<p>here</p>", baseURL: nil)
        for _ in 0..<100 where page.webView.isLoading { try await Task.sleep(nanoseconds: 20_000_000) }
        workspace.holdAgentGuard { _ in false }
        XCTAssertTrue(page.agentActing())
        let call = Task { @MainActor in try await page.evaluate("new Promise(r => setTimeout(() => r('late'), 10000))") }
        for _ in 0..<100 where page.scriptCalls.isEmpty { try await Task.sleep(nanoseconds: 10_000_000) }
        workspace.setKept(page, true)
        do {
            _ = try await call.value
            XCTFail("the call should end")
        } catch {
            XCTAssertEqual(error.localizedDescription, BrowserKeptPage.agentRefusal)
        }
        XCTAssertFalse(page.agentActing(), "the guard lets go of it")
        workspace.releaseAgentGuard(after: 0)
        workspace.closeAll()
    }

    /// Every browser tool through the bridge's own handler: refused while a
    /// kept page shows — but those that list, open, pick or close the tab's
    /// own pages — and no row on the kept page's Agent tab.
    func testEveryBrowserToolRefusesWhileAKeptPageShows() async {
        let workspace = BrowserWorkspace()
        _ = workspace.newPage(url("http://localhost:9/own"))
        let docs = workspace.newPage(url("http://localhost:9/docs"))
        workspace.setKept(docs, true)
        func call(_ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, error: Bool) {
            let answer = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]) { workspace }
            let result = answer?["result"] as? [String: Any]
            let text = (result?["content"] as? [[String: Any]])?.compactMap { $0["text"] as? String }.joined(separator: "\n") ?? "\(answer as Any)"
            return (text, result?["isError"] as? Bool ?? false)
        }
        let names = BrowserMCP.tools.compactMap { $0["name"] as? String }
        XCTAssertTrue(names.contains("browser_storage_set") && names.contains("browser_screenshot") && names.contains("browser_network_request"))
        for name in names where !BrowserKeptPage.allowsWhileShowing(name, arguments: [:]) {
            let answer = await call(name, ["url": "http://localhost:9/docs", "ref": "e1", "text": "x", "script": "1", "key": "Enter"])
            XCTAssertTrue(answer.error, "\(name) answered: \(answer.text)")
            XCTAssertEqual(answer.text, BrowserKeptPage.agentRefusal, name)
            XCTAssertTrue(workspace.active === docs, "\(name) moved nothing")
        }
        XCTAssertTrue(docs.agentActions.rows.isEmpty, "nothing recorded on the kept page")
        let tabs = await call("browser_tabs")
        XCTAssertFalse(tabs.error)
        XCTAssertTrue(tabs.text.contains("localhost:9/own") && !tabs.text.contains("/docs"), tabs.text)
        let network = await call("browser_network", ["tab": 0])
        XCTAssertFalse(network.text.contains(BrowserKeptPage.agentRefusal), "the tab's own page's log: \(network.text)")
        let close = await call("browser_tab_close", ["index": 1])
        XCTAssertTrue(close.error, "the agent has no page 1 to close: \(close.text)")
        XCTAssertEqual(workspace.pages.count, 2, "the kept page wasn't closed")
        _ = await call("browser_tab_select", ["index": 0])
        XCTAssertFalse(workspace.showsKeptPage, "the agent picked its own page")
        workspace.closeAll()
    }

    func testOnlyTabToolsRunWhileAKeptPageShows() {
        for name in ["browser_tabs", "browser_tab_new", "browser_tab_select", "browser_tab_close"] {
            XCTAssertTrue(BrowserKeptPage.allowsWhileShowing(name, arguments: [:]), name)
        }
        XCTAssertFalse(BrowserKeptPage.allowsWhileShowing("browser_network", arguments: [:]))
        XCTAssertTrue(BrowserKeptPage.allowsWhileShowing("browser_network", arguments: ["tab": 0]))
        for name in ["browser_snapshot", "browser_screenshot", "browser_storage", "browser_cookies", "browser_evaluate", "browser_navigate"] {
            XCTAssertFalse(BrowserKeptPage.allowsWhileShowing(name, arguments: [:]), name)
        }
        XCTAssertEqual(BrowserError.kept.localizedDescription, BrowserKeptPage.agentRefusal)
        XCTAssertTrue(BrowserKeptPage.agentRefusal.contains("kept across tabs and isn't available to agents"))
    }

    func testTheOrderPutsKeptThenPinnedThenTheRest() {
        XCTAssertEqual(BrowserPageOrder.settled([false, true, false, true], kept: [false, false, true, false]), [2, 1, 3, 0])
        XCTAssertEqual(BrowserPageOrder.settled([true, false], kept: [true, false]), [0, 1], "a kept pinned page is kept first")
    }
}
