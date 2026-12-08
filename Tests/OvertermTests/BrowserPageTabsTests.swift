import WebKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// A browser's page tabs (a terminal tab's and the Browser Page's alike):
/// renamed, and what the session keeps of it.
@MainActor
final class BrowserPageTabsTests: XCTestCase {
    private func url(_ text: String) -> URL { URL(string: text)! }

    // MARK: The Browser Page's own tab

    func testAPagesTabIsFoundWhereItIsDrawnWhileItIsOpen() {
        let store = TabStore()
        store.addOverlay(.browser)
        store.overlayFrames = [.browser: CGRect(x: 200, y: 4, width: 120, height: 28), .settings: CGRect(x: 330, y: 4, width: 120, height: 28)]
        XCTAssertEqual(store.overlay(at: CGPoint(x: 250, y: 15)), .browser)
        XCTAssertNil(store.overlay(at: CGPoint(x: 350, y: 15)), "a page not open is no tab, whatever frame is left")
        XCTAssertNil(store.overlay(at: CGPoint(x: 10, y: 15)))
    }

    // MARK: Rename

    func testANameTypedIsKeptUnlessEmptyOrThePagesOwnTitle() {
        XCTAssertEqual(BrowserTabStrip.customTitle("  Staging  ", pageTitle: "Docs"), "Staging")
        XCTAssertNil(BrowserTabStrip.customTitle("   ", pageTitle: "Docs"), "empty: the page's title again")
        XCTAssertNil(BrowserTabStrip.customTitle("Docs", pageTitle: "Docs"), "the page's own title is no name")
    }

    func testTheTabShowsTheNameGivenInsteadOfThePagesTitle() {
        let workspace = BrowserWorkspace()
        let page = workspace.newPage()
        XCTAssertEqual(BrowserTabStrip.title(of: page), "New Tab")
        page.customTitle = "Staging"
        XCTAssertEqual(BrowserTabStrip.title(of: page), "Staging")
        XCTAssertEqual(page.shownTitle, "Staging")
        let secret = workspace.newPrivatePage()
        secret.customTitle = "Bank"
        XCTAssertEqual(BrowserTabStrip.title(of: secret), "Private · Bank", "still said to be private")
        workspace.closeAll()
    }

    func testTheSessionKeepsANameButNeverAPrivatePagesOne() {
        let pages: [BrowserPageSession.Page] = [
            .init(url: url("https://a.example/"), isPrivate: false, mark: BrowserPageMark(title: "Staging")),
            .init(url: url("https://secret.example/"), isPrivate: true, mark: BrowserPageMark(title: "Bank")),
            .init(url: url("https://b.example/"), isPrivate: false),
        ]
        let kept = BrowserPageSession.kept(pages, active: 0)
        XCTAssertEqual(kept?.urls, [url("https://a.example/"), url("https://b.example/")])
        XCTAssertEqual(kept?.marks, [BrowserPageMark(title: "Staging"), BrowserPageMark()])
        // None named: nothing said in the file.
        let plain = BrowserPageSession.kept([.init(url: url("https://a.example/"), isPrivate: false)], active: 0)
        XCTAssertEqual(plain?.marks, [])
        XCTAssertNil(plain?.savedMarks)
    }

    func testTheBrowserPagesSessionRoundTripsItsNamesAndOlderFilesHaveNone() throws {
        let saved = BrowserSavedPages(urls: [url("https://a.example/"), url("https://b.example/")], active: 1, marks: [BrowserPageMark(), BrowserPageMark(title: "Docs")])
        let page = try XCTUnwrap(BrowserPageSession(saved: saved, open: true))
        let state = SessionState(tabs: [], browserPage: page)
        let decoded = try JSONDecoder().decode(SessionState.self, from: try state.encoded())
        XCTAssertEqual(decoded.browserPage?.restorable, saved)
        let older = try JSONDecoder().decode(BrowserPageSession.self, from: Data(#"{"pages":["https://a.example/"],"active":0,"open":true}"#.utf8))
        XCTAssertNil(older.marks)
        XCTAssertEqual(older.restorable?.mark(at: 0), BrowserPageMark())
    }

    func testATabsBrowserRoundTripsItsNames() throws {
        var tab = SessionState.TabState(isPinned: false)
        tab.browserPages = ["https://a.example/", "https://b.example/"]
        tab.browserPage = 0
        tab.browserMarks = [BrowserPageMark(title: "API"), BrowserPageMark()]
        let decoded = try JSONDecoder().decode(SessionState.TabState.self, from: try JSONEncoder().encode(tab))
        XCTAssertEqual(decoded.browserMarks, tab.browserMarks)
        let kept = BrowserSavedPages(pages: decoded.browserPages ?? [], active: decoded.browserPage, marks: decoded.browserMarks)
        XCTAssertEqual(kept?.mark(at: 0).title, "API")
        // A page that no longer reads as a URL drops its mark with it.
        let skipped = BrowserSavedPages(pages: ["", "https://b.example/"], active: 1, marks: [BrowserPageMark(title: "gone"), BrowserPageMark(title: "B")])
        XCTAssertEqual(skipped?.urls, [url("https://b.example/")])
        XCTAssertEqual(skipped?.marks, [BrowserPageMark(title: "B")])
    }

    func testAWorkspaceSavesAndRestoresANameAndAMoveCarriesIt() {
        let workspace = BrowserWorkspace()
        workspace.newPage(url("https://a.example/")).customTitle = "Staging"
        workspace.newPage(url("https://b.example/"))
        let saved = workspace.savedPages
        XCTAssertEqual(saved?.mark(at: 0).title, "Staging")
        let again = BrowserWorkspace()
        again.restore(saved?.urls ?? [], active: saved?.active ?? 0, marks: saved?.marks ?? [])
        XCTAssertEqual(again.pages.map(\.customTitle), ["Staging", nil])
        // Moved: the same page, its name with it.
        let page = again.pages[0]
        XCTAssertTrue(again.take(page))
        workspace.adopt(page)
        XCTAssertEqual(page.customTitle, "Staging")
        XCTAssertEqual(workspace.savedPages?.marks.compactMap(\.title), ["Staging", "Staging"])
        workspace.closeAll()
        again.closeAll()
    }

    // MARK: Pin

    func testPinnedPagesGoFirstAndNewOnesAfterThem() {
        XCTAssertEqual(BrowserPageOrder.insertion(after: 1, pinned: 2, isPinned: false), 2, "never among the pinned")
        XCTAssertEqual(BrowserPageOrder.insertion(after: 4, pinned: 2, isPinned: false), 4)
        XCTAssertEqual(BrowserPageOrder.insertion(after: 4, pinned: 2, isPinned: true), 2, "a pinned one moved in: last of them")
        XCTAssertEqual(BrowserPageOrder.place(of: 3, pinning: true, pinned: 1), 1)
        XCTAssertEqual(BrowserPageOrder.place(of: 0, pinning: false, pinned: 2), 1, "first of the rest")
        XCTAssertEqual(BrowserPageOrder.settled([false, true, false, true]), [1, 3, 0, 2])
        XCTAssertEqual(BrowserPageOrder.settled([true, false]), [0, 1])
    }

    func testPinningMovesThePageFirstAndTheOneShowingKeepsShowing() {
        let workspace = BrowserWorkspace()
        let a = workspace.newPage(url("https://a.example/"))
        let b = workspace.newPage(url("https://b.example/"))
        let c = workspace.newPage(url("https://c.example/"))
        XCTAssertTrue(workspace.active === c)
        workspace.setPinned(2, true)
        XCTAssertEqual(workspace.pages.map(\.url), [c, a, b].map(\.url))
        XCTAssertTrue(workspace.active === c && c.isPinned)
        XCTAssertEqual(workspace.pinnedCount, 1)
        workspace.setPinned(2, true)
        XCTAssertEqual(workspace.pages.map(\.url), [c, b, a].map(\.url), "after the first pinned")
        // A new page goes after the pinned ones, even from a pinned one.
        workspace.select(0)
        let d = workspace.newPage(url("https://d.example/"))
        XCTAssertEqual(workspace.pages.firstIndex { $0 === d }, 2)
        // Unpinned: first of the rest.
        workspace.setPinned(0, false)
        XCTAssertEqual(workspace.pages.map(\.url), [b, c, d, a].map(\.url))
        workspace.closeAll()
    }

    func testCloseOtherTabsLeavesThePinnedOnesAndAnAgentCantCloseOne() {
        let workspace = BrowserWorkspace()
        let pinned = workspace.newPage(url("https://a.example/"))
        workspace.setPinned(0, true)
        let kept = workspace.newPage(url("https://b.example/"))
        workspace.newPage(url("https://c.example/"))
        workspace.closeOthers(workspace.pages.firstIndex { $0 === kept }!)
        XCTAssertEqual(workspace.pages.map(\.url), [pinned.url, kept.url])
        XCTAssertThrowsError(try workspace.closeTab(0)) { error in
            XCTAssertEqual(error.localizedDescription, BrowserWorkspace.pinnedStays)
        }
        XCTAssertEqual(workspace.pages.count, 2)
        workspace.closeAll()
        XCTAssertTrue(workspace.pages.isEmpty, "the tab or window going closes them all")
    }

    func testThePinsAreSavedAndComeBackFirst() throws {
        let workspace = BrowserWorkspace()
        workspace.newPage(url("https://a.example/"))
        workspace.newPage(url("https://b.example/"))
        workspace.setPinned(1, true)
        let saved = try XCTUnwrap(workspace.savedPages)
        XCTAssertEqual(saved.urls, [url("https://b.example/"), url("https://a.example/")])
        XCTAssertEqual(saved.marks.map(\.isPinned), [true, false])
        let page = try XCTUnwrap(BrowserPageSession(saved: saved, open: true))
        let decoded = try JSONDecoder().decode(BrowserPageSession.self, from: try JSONEncoder().encode(page))
        XCTAssertEqual(decoded.restorable, saved)
        // A file with a pin after an unpinned page: the pinned one first, the one shown still shown.
        let again = BrowserWorkspace()
        again.restore([url("https://x.example/"), url("https://y.example/")], active: 0, marks: [BrowserPageMark(), BrowserPageMark(pinned: true)])
        XCTAssertEqual(again.pages.map(\.url), [url("https://y.example/"), url("https://x.example/")])
        XCTAssertEqual(again.active?.url, url("https://x.example/"))
        workspace.closeAll()
        again.closeAll()
    }

    func testAPinnedTabShowsItsMark() {
        XCTAssertEqual(BrowserTabStrip.monogram("docs.example"), "D")
        XCTAssertEqual(BrowserTabStrip.monogram("Private · grafana"), "G")
        XCTAssertEqual(BrowserTabStrip.monogram("8080 admin"), "8")
        XCTAssertNil(BrowserTabStrip.monogram("—"), "nothing to show: a globe")
    }

    // MARK: Suspend

    func testWhichPagesMaySuspendAndWhyNot() {
        typealias Facts = BrowserPageSuspension.Facts
        XCTAssertNil(BrowserPageSuspension.refusal(Facts()))
        XCTAssertEqual(BrowserPageSuspension.refusal(Facts(isPrivate: true))?.hasPrefix("A Private Page can't be suspended"), true)
        XCTAssertEqual(BrowserPageSuspension.refusal(Facts(agentActing: true)), "An agent's call is running on it.")
        XCTAssertEqual(BrowserPageSuspension.refusal(Facts(isShowing: true)), "It is the page showing.")
        XCTAssertEqual(BrowserPageSuspension.refusal(Facts(hasAddress: false)), "Nothing is loaded in it.")
        XCTAssertNotNil(BrowserPageSuspension.refusal(Facts(waitsOnPerson: true)))
        XCTAssertNotNil(BrowserPageSuspension.refusal(Facts(isSuspended: true)))
        // A private page says so first, whatever else it is.
        XCTAssertEqual(
            BrowserPageSuspension.refusal(Facts(isPrivate: true, isShowing: true)), BrowserPageSuspension.refusal(Facts(isPrivate: true)))
    }

    func testOnlyAPageSureOfNothingTypedIsLetGo() {
        XCTAssertFalse(BrowserPageSuspension.losesInput("clean"))
        XCTAssertTrue(BrowserPageSuspension.losesInput("edited"))
        XCTAssertTrue(BrowserPageSuspension.losesInput("asks"))
        XCTAssertTrue(BrowserPageSuspension.losesInput(nil), "no answer: unsure, kept")
        XCTAssertTrue(BrowserPageSuspension.inputScript.contains("onbeforeunload"))
    }

    func testAPageIsIdleOnlyAfterTheSettingsMinutes() {
        let now = Date()
        XCTAssertFalse(BrowserPageSuspension.isIdle(lastShown: now.addingTimeInterval(-3600), now: now, after: 0), "0: never")
        XCTAssertTrue(BrowserPageSuspension.isIdle(lastShown: now.addingTimeInterval(-600), now: now, after: 10))
        XCTAssertFalse(BrowserPageSuspension.isIdle(lastShown: now.addingTimeInterval(-599), now: now, after: 10))
        XCTAssertEqual(SettingsSchema.byKey["browser.suspendAfter"]?.defaultValue, .int(0), "off by default")
    }

    func testASuspendedPageKeepsWhatItSaysAndLoadsAgainWhenItShows() throws {
        let workspace = BrowserWorkspace()
        let a = workspace.newPage(url("https://a.example/"))
        a.customTitle = "Docs"
        workspace.setPinned(0, true)
        workspace.newPage(url("https://b.example/"))
        let secret = workspace.newPrivatePage(url("https://secret.example/"))
        XCTAssertNotNil(workspace.suspensionRefusal(workspace.pages.firstIndex { $0 === secret }!), "a Private Page is never let go")
        XCTAssertFalse(workspace.suspend(secret))
        XCTAssertNotNil(workspace.suspensionRefusal(workspace.activeIndex), "the page showing")
        XCTAssertTrue(workspace.suspend(a))
        let held = workspace.pages[0]
        XCTAssertFalse(held === a, "its page let go: another in its place")
        XCTAssertTrue(held.isSuspended)
        XCTAssertEqual(held.url, url("https://a.example/"))
        XCTAssertEqual(held.customTitle, "Docs")
        XCTAssertTrue(held.isPinned)
        XCTAssertFalse(workspace.closedPages.contains(url("https://a.example/")), "suspended, not closed")
        XCTAssertNotNil(workspace.suspensionRefusal(0), "already suspended")
        // Kept suspended in the session.
        let saved = try XCTUnwrap(workspace.savedPages)
        XCTAssertEqual(saved.mark(at: 0), BrowserPageMark(title: "Docs", pinned: true, suspended: true))
        // Shown: loaded again from its address.
        workspace.select(0)
        XCTAssertFalse(held.isSuspended)
        XCTAssertEqual(held.url, url("https://a.example/"))
        workspace.closeAll()
    }

    func testASuspendedPageComesBackSuspendedButTheOneShowingLoads() {
        let pages = [url("https://a.example/"), url("https://b.example/")]
        let workspace = BrowserWorkspace()
        workspace.restore(pages, active: 1, marks: [BrowserPageMark(suspended: true), BrowserPageMark(suspended: true)])
        XCTAssertTrue(workspace.pages[0].isSuspended, "nothing loaded until it shows")
        XCTAssertEqual(workspace.pages[0].url, pages[0])
        XCTAssertFalse(workspace.pages[1].isSuspended, "the page showing loads")
        XCTAssertEqual(workspace.activeIndex, 1)
        // Its neighbour closed, it shows: loaded.
        workspace.close(1)
        XCTAssertFalse(workspace.pages[0].isSuspended)
        workspace.closeAll()
        // The showing page is never saved suspended.
        let kept = BrowserPageSession.kept([.init(url: pages[0], isPrivate: false, mark: BrowserPageMark(suspended: true))], active: 0)
        XCTAssertEqual(kept?.marks, [])
    }

    func testIdlePagesAreTheBackgroundOnesUnseenLongEnough() {
        let workspace = BrowserWorkspace()
        let old = workspace.newPage(url("https://a.example/"))
        let recent = workspace.newPage(url("https://b.example/"))
        workspace.newPage(url("https://c.example/"))
        old.lastShown = Date().addingTimeInterval(-3600)
        recent.lastShown = Date()
        XCTAssertEqual(workspace.idlePages(after: 30).map(\.url), [old.url])
        XCTAssertTrue(workspace.idlePages(after: 0).isEmpty)
        workspace.closeAll()
    }
}
