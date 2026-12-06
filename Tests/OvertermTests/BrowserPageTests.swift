import WebKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// Browser Stage 3: the window's Browser Page — what its session keeps,
/// and Private Pages, which nothing keeps.
@MainActor
final class BrowserPageTests: XCTestCase {
    private func url(_ text: String) -> URL { URL(string: text)! }

    func testTheSessionKeepsEveryPageButPrivateOnesAndTheShowingOneShows() {
        let pages: [BrowserPageSession.Page] = [
            .init(url: url("https://a.example/"), isPrivate: false),
            .init(url: url("https://secret.example/"), isPrivate: true),
            .init(url: url("http://localhost:3000/"), isPrivate: false),
        ]
        let kept = BrowserPageSession.kept(pages, active: 2)
        XCTAssertEqual(kept?.urls, [url("https://a.example/"), url("http://localhost:3000/")])
        XCTAssertEqual(kept?.active, 1, "the page that showed shows again")
        // A private page showing: the kept one before it shows.
        XCTAssertEqual(BrowserPageSession.kept(pages, active: 1)?.active, 0)
        XCTAssertEqual(BrowserPageSession.kept(pages, active: 0)?.active, 0)
    }

    func testNothingIsKeptOfOnlyPrivateFileOrBlankPages() {
        let pages: [BrowserPageSession.Page] = [
            .init(url: url("https://secret.example/"), isPrivate: true),
            .init(url: url("file:///tmp/page.html"), isPrivate: false),
            .init(url: url("about:blank"), isPrivate: false),
            .init(url: nil, isPrivate: false),
        ]
        XCTAssertNil(BrowserPageSession.kept(pages, active: 0))
        XCTAssertNil(BrowserPageSession(saved: nil, open: false), "no page, not in the strip: nothing to save")
        XCTAssertEqual(BrowserPageSession(saved: nil, open: true), BrowserPageSession(pages: [], active: 0, open: true))
    }

    func testTheSessionRoundTripsAndOlderFilesHaveNone() throws {
        let page = BrowserPageSession(pages: ["https://docs.example/", "http://localhost:8080/"], active: 1, open: true)
        let state = SessionState(tabs: [], browserPage: page)
        let decoded = try JSONDecoder().decode(SessionState.self, from: try state.encoded())
        XCTAssertEqual(decoded.browserPage, page)
        XCTAssertEqual(decoded.browserPage?.restorable?.urls.count, 2)
        XCTAssertEqual(decoded.browserPage?.restorable?.active, 1)
        let older = try JSONDecoder().decode(SessionState.self, from: Data(#"{"tabs":[]}"#.utf8))
        XCTAssertNil(older.browserPage)
        // An active index past the end is clamped, not trusted.
        XCTAssertEqual(BrowserPageSession(pages: ["https://a.example/"], active: 7, open: false).restorable?.active, 0)
    }

    func testAPrivatePageHasAStoreOfItsOwnInMemoryAndLeavesNothing() {
        let workspace = BrowserWorkspace()
        let shared = workspace.newPage(url("https://a.example/"))
        let first = workspace.newPrivatePage(url("https://secret.example/"))
        let second = workspace.newPrivatePage()
        XCTAssertTrue(first.isPrivate && second.isPrivate && !shared.isPrivate)
        let store = first.webView.configuration.websiteDataStore
        XCTAssertFalse(store.isPersistent)
        XCTAssertFalse(store === shared.webView.configuration.websiteDataStore, "never the shared profile")
        XCTAssertFalse(store === second.webView.configuration.websiteDataStore, "each private page its own")
        // Its duplicate is private too.
        let index = workspace.pages.firstIndex { $0 === first }!
        XCTAssertEqual(workspace.duplicate(index)?.isPrivate, true)
        XCTAssertEqual(workspace.savedPages?.urls, [url("https://a.example/")], "never in the session")
        // Closed: not offered to reopen.
        workspace.close(workspace.pages.firstIndex { $0 === first }!)
        XCTAssertFalse(workspace.closedPages.contains(url("https://secret.example/")))
        workspace.closeAll()
    }

    func testAPrivatePagesTabSaysSo() {
        XCTAssertEqual(BrowserTabStrip.title("Docs", url: nil, isPrivate: false), "Docs")
        XCTAssertEqual(BrowserTabStrip.title("", url: url("http://localhost:3000/"), isPrivate: true), "Private · localhost:3000")
        XCTAssertEqual(BrowserTabStrip.title("", url: nil, isPrivate: true), "Private · New Tab")
    }

    func testRestoredPagesComeBackInOrder() {
        let workspace = BrowserWorkspace()
        let urls = [url("https://a.example/"), url("https://b.example/"), url("https://c.example/")]
        workspace.restore(urls, active: 1)
        XCTAssertEqual(workspace.pages.map(\.url), urls.map(Optional.some))
        XCTAssertEqual(workspace.activeIndex, 1)
        workspace.closeAll()
    }

    func testTheHostKeepsTheSessionsPagesUntilThePageShows() {
        let host = BrowserPageHost()
        let saved = BrowserPageSession(pages: ["https://a.example/"], active: 0, open: true)
        host.restore(saved)
        XCTAssertNil(host.workspace, "nothing loaded while the page hasn't shown")
        XCTAssertEqual(host.session(open: true), saved, "still saved as it came")
        let workspace = host.makeWorkspace { _ in }
        XCTAssertEqual(workspace.pages.map(\.url), [url("https://a.example/")])
        workspace.newPrivatePage(url("https://secret.example/"))
        XCTAssertEqual(host.session(open: false)?.pages, ["https://a.example/"])
        host.closeAll()
        XCTAssertTrue(workspace.pages.isEmpty)
    }

    func testTheKeysAreFreeAndInTheMenu() {
        let page = KeyCommands.byID["browser.page"], privatePage = KeyCommands.byID["browser.privatePage"]
        XCTAssertEqual(page?.defaultKey, "alt+cmd+l")
        XCTAssertEqual(privatePage?.defaultKey, "shift+alt+cmd+n")
        XCTAssertNotNil(page?.defaultKey.flatMap(KeyCombo.init))
        XCTAssertNotNil(privatePage?.defaultKey.flatMap(KeyCombo.init))
        for command in [page, privatePage].compactMap({ $0 }) {
            let combo = command.defaultKey.flatMap(KeyCombo.init)
            let others = KeyCommands.all.filter { $0.id != command.id && $0.sharesScope(with: command) }
            XCTAssertFalse(others.contains { $0.defaultKey.flatMap(KeyCombo.init) == combo }, command.id)
            XCTAssertTrue(command.menu)
        }
        XCTAssertEqual(WorkspaceOverlay.browser.title, "Browser")
    }
}
