import WebKit
import XCTest

@testable import Overterm
@testable import OvertermShell

/// Browser Stage 5: a page moved between a tab's workspace and the window's
/// Browser Page — the same object and web view, out of one list and into the
/// other, its hooks to its new workspace, an agent's call on it ended, the
/// sessions following where it lives; and the verbs' words.
@MainActor
final class BrowserMoveTests: XCTestCase {
    private func url(_ text: String) -> URL { URL(string: text)! }

    func testTheVerbsSayWhatTheMoveMeansForTheTabsAgents() {
        XCTAssertEqual(
            BrowserMove.title(.toBrowserPage, tabHasAgent: true), "Move to the Browser Page — agents in this tab will no longer see it")
        XCTAssertEqual(BrowserMove.title(.toBrowserPage, tabHasAgent: false), "Move to the Browser Page")
        XCTAssertEqual(BrowserMove.title(.toTab, tabHasAgent: true), "Move to This Tab — agents in this tab will be able to see it")
        XCTAssertEqual(
            BrowserMove.title(.toTab, tabHasAgent: false), BrowserMove.title(.toTab, tabHasAgent: true),
            "an agent may start in the tab later: always said")
        XCTAssertEqual(BrowserError.moved.localizedDescription, BrowserMove.movedOut)
        XCTAssertTrue(BrowserMove.movedOut.contains("moved this page out of this tab") && BrowserMove.movedOut.contains("browser_tabs"))
    }

    func testAPageMovesAsItselfAndShowsInItsNewPlace() {
        let tab = BrowserWorkspace()
        let window = BrowserWorkspace()
        let first = tab.newPage(url("https://a.example/"))
        let moved = tab.newPage(url("https://b.example/"))
        let kept = window.newPage(url("https://docs.example/"))
        let web = moved.webView
        XCTAssertEqual(tab.activeIndex, 1)

        XCTAssertTrue(tab.take(moved))
        XCTAssertEqual(tab.pages.map { ObjectIdentifier($0) }, [ObjectIdentifier(first)], "out of the tab's list")
        XCTAssertEqual(tab.activeIndex, 0, "its neighbour shows")
        XCTAssertFalse(tab.take(moved), "taken once")

        window.adopt(moved)
        XCTAssertEqual(window.pages.map { ObjectIdentifier($0) }, [ObjectIdentifier(kept), ObjectIdentifier(moved)])
        XCTAssertTrue(window.active === moved, "the moved page shows")
        XCTAssertTrue(moved.webView === web, "its one web view: never a second")
        XCTAssertEqual(moved.url, url("https://b.example/"), "not loaded again elsewhere")

        // The sessions: each place keeps what it holds now.
        XCTAssertEqual(tab.savedPages?.urls, [url("https://a.example/")])
        XCTAssertEqual(window.savedPages?.urls, [url("https://docs.example/"), url("https://b.example/")])
        XCTAssertEqual(window.savedPages?.active, 1)

        // And back: adopted again by the first.
        XCTAssertTrue(window.take(moved))
        tab.adopt(moved)
        XCTAssertTrue(tab.active === moved && moved.webView === web)
        XCTAssertEqual(window.pages.count, 1)
        tab.closeAll()
        window.closeAll()
    }

    func testWhatAMovedPageTellsGoesToItsNewWorkspace() {
        let tab = BrowserWorkspace()
        let window = BrowserWorkspace()
        let page = tab.newPage()
        var heardByTab: [String] = [], heardByWindow: [String] = []
        tab.onProblem = { _, text in heardByTab.append(text) }
        window.onProblem = { _, text in heardByWindow.append(text) }
        tab.fileFolder = { URL(fileURLWithPath: "/tmp/tab") }
        tab.take(page)
        XCTAssertNil(page.onProblem, "nothing reaches the workspace it left")
        XCTAssertNil(page.fileFolder())
        window.adopt(page)
        page.onProblem?("TypeError: x")
        XCTAssertEqual(heardByWindow, ["TypeError: x"])
        XCTAssertTrue(heardByTab.isEmpty)
        XCTAssertNotNil(page.onOpenPage, "its popups open in its new workspace")
        window.closeAll()
    }

    func testAPrivatePageStaysPrivateWithItsOwnStore() {
        let tab = BrowserWorkspace()
        let window = BrowserWorkspace()
        let page = tab.newPrivatePage(url("https://secret.example/"))
        let store = page.webView.configuration.websiteDataStore
        tab.take(page)
        window.adopt(page)
        XCTAssertTrue(page.isPrivate)
        XCTAssertTrue(page.webView.configuration.websiteDataStore === store)
        XCTAssertNil(window.savedPages, "still kept by no session")
        window.closeAll()
    }

    func testAnAgentsCallOnAPageMovedOutEndsSayingSoAndItsGuardLetsGo() async throws {
        let tab = BrowserWorkspace()
        let window = BrowserWorkspace()
        let page = tab.newPage()
        page.webView.loadHTMLString("<p>here</p>", baseURL: nil)
        for _ in 0..<100 where page.webView.isLoading { try await Task.sleep(nanoseconds: 20_000_000) }
        tab.holdAgentGuard { _ in false }
        XCTAssertTrue(page.agentActing(), "the agent's call holds the page")
        let call = Task { @MainActor in try await page.evaluate("new Promise(r => setTimeout(() => r('late'), 10000))") }
        for _ in 0..<100 where page.scriptCalls.isEmpty { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertFalse(page.scriptCalls.isEmpty, "the call waits on the page")

        tab.take(page, endingCalls: BrowserError.moved)
        do {
            _ = try await call.value
            XCTFail("the call should end")
        } catch {
            XCTAssertEqual(error.localizedDescription, BrowserMove.movedOut)
        }
        XCTAssertFalse(page.agentActing(), "the guard lets go of it")
        XCTAssertNil(page.agentGuard)
        window.adopt(page)
        XCTAssertEqual(page.agentGuard?(url("https://anywhere.example/")), true, "no agent holds it where it is now")
        tab.releaseAgentGuard(after: 0)
        window.closeAll()
    }

    func testTheMoveHasACommandWithNoKeyOfItsOwn() {
        let command = KeyCommands.byID["browser.movePage"]
        XCTAssertNotNil(command)
        XCTAssertNil(command?.defaultKey)
    }
}
