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
}
