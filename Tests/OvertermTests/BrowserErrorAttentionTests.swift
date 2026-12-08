import XCTest

@testable import Overterm

/// BROW-N3: which of a page's problems are news for its tab.
final class BrowserErrorAttentionTests: XCTestCase {
    func testAnUncaughtErrorIsSaidOnceALoad() {
        var attention = BrowserErrorAttention()
        let message = "TypeError: x is undefined (http://localhost:5173/src/App.tsx:12:7)\nApp@http://localhost:5173/src/App.tsx:12:7"
        XCTAssertEqual(attention.uncaught(message), "Page error: TypeError: x is undefined (http://localhost:5173/src/App.tsx:12:7)")
        XCTAssertNil(attention.uncaught(message), "the same error again")
        XCTAssertNotNil(attention.uncaught("ReferenceError: y is not defined"))
        attention.pageLoaded()
        XCTAssertNotNil(attention.uncaught(message), "a new load: news again")
    }

    func testADevServersCacheBustingQueryIsTheSameError() {
        var attention = BrowserErrorAttention()
        XCTAssertNotNil(attention.uncaught("Error: boom (http://localhost:5173/src/main.ts?t=1733650000000:3:9)"))
        XCTAssertNil(attention.uncaught("Error: boom (http://localhost:5173/src/main.ts?t=1733650009999:3:9)"))
        XCTAssertNotNil(attention.uncaught("Error: boom (http://localhost:5173/src/main.ts?t=1733650009999:4:9)"), "another line is another error")
        XCTAssertEqual(BrowserErrorAttention.signature("a (http://h/x.js?v=1:2:3) b"), "a (http://h/x.js:2:3) b")
    }

    func testTheNoteLeavesAnAddresssQueryAndCredentialsOut() {
        var attention = BrowserErrorAttention()
        let note = attention.uncaught("Error: boom (http://ada:hunter2secret@localhost:3000/app.js?session_token=tok-123456789:3:9)")
        XCTAssertEqual(note?.contains("tok-123456789"), false, note ?? "")
        XCTAssertEqual(note?.contains("hunter2secret"), false, note ?? "")
        XCTAssertEqual(note?.contains("app.js:3:9"), true, note ?? "")
    }

    func testTheNoteIsOneLineAndCapped() {
        var attention = BrowserErrorAttention()
        let note = attention.uncaught("\n" + String(repeating: "x", count: 500) + "\nstack")
        XCTAssertEqual(note, "Page error: " + String(repeating: "x", count: 120))
    }

    func testAFailedRequestIsSaidOnceByMethodPathAndStatus() {
        var attention = BrowserErrorAttention()
        XCTAssertEqual(attention.failed(method: "GET", path: "/api/items", status: "500"), "Request failed: GET /api/items 500")
        XCTAssertNil(attention.failed(method: "GET", path: "/api/items", status: "500"), "a poll's 500 again")
        XCTAssertNotNil(attention.failed(method: "POST", path: "/api/items", status: "500"))
        XCTAssertNotNil(attention.failed(method: "GET", path: "/api/items", status: "404"))
        XCTAssertEqual(attention.failed(method: "GET", path: "", status: "failed"), "Request failed: GET / failed")
        // An error whose text is a request's is not that request.
        XCTAssertNotNil(attention.uncaught("request GET /api/items 500"))
    }

    func testALoadThatFailsOutrightIsSaidOnceALoad() {
        var attention = BrowserErrorAttention()
        let address = URL(string: "http://ada:hunter2secret@localhost:5173/app?session_token=tok-123456789")!
        let note = attention.loadFailed(address: address, reason: "Could not connect to the server.")
        XCTAssertEqual(note, "Page didn't load: localhost:5173/app — Could not connect to the server.")
        XCTAssertNil(attention.loadFailed(address: address, reason: "Could not connect to the server."), "the same load again")
        XCTAssertNotNil(attention.loadFailed(address: URL(string: "http://localhost:5173/other")!, reason: "x"))
        attention.pageLoaded()
        XCTAssertNotNil(attention.loadFailed(address: address, reason: "Could not connect to the server."), "a new load: news again")
        XCTAssertEqual(attention.loadFailed(address: nil, reason: "gone"), "Page didn't load: the page — gone")
        XCTAssertEqual(BrowserErrorAttention.place(URL(string: "http://localhost:3000/")!), "localhost:3000")
        XCTAssertEqual(BrowserErrorAttention.place(URL(fileURLWithPath: "/tmp/site/index.html")), "index.html")
    }

    func testPastTheLimitNothingMoreIsNews() {
        var attention = BrowserErrorAttention()
        for index in 0..<BrowserErrorAttention.limit { XCTAssertNotNil(attention.uncaught("Error \(index)")) }
        XCTAssertNil(attention.uncaught("One more"))
        XCTAssertNil(attention.failed(method: "GET", path: "/", status: "500"))
        attention.pageLoaded()
        XCTAssertNotNil(attention.uncaught("One more"))
    }

    func testTheTabsNoteCountsOnlyPastOne() {
        XCTAssertEqual(BrowserErrorAttention.note("Page error: x", unseen: 1), "Page error: x")
        XCTAssertEqual(BrowserErrorAttention.note("Page error: x", unseen: 3), "Page error: x — 3 page problems since you looked")
    }

    func testTheSettingIsOnAndGoesWithTheBrowser() {
        let spec = SettingsSchema.all.first { $0.key == "browser.errorAttention" }
        XCTAssertEqual(spec?.defaultValue, .bool(true))
        XCTAssertEqual(spec?.requires, "browser.enabled")
    }

    func testThePanelsRowCarriesItsPagesCount() {
        var inputs = BrowserPanel.Inputs()
        let id = UUID()
        inputs.thisTab = .init(id: UUID(), title: "here", pages: [.init(title: "Quiet", url: URL(string: "http://localhost:1/"))], active: 0)
        inputs.otherTabs = [
            .init(id: id, title: "server", pages: [.init(title: "Shop", url: URL(string: "http://localhost:3000/"), problems: 2)], active: 0)
        ]
        let sections = BrowserPanel.sections(inputs)
        let other = sections.first { $0.id == .otherTabs }?.rows.first
        XCTAssertEqual(other?.problems, 2)
        XCTAssertEqual(other?.spoken.hasSuffix("2 page problems"), true, other?.spoken ?? "")
        let here = sections.first { $0.id == .thisTab }?.rows.first
        XCTAssertEqual(here?.problems, 0)
        XCTAssertEqual(here?.spoken.contains("problem"), false)
        XCTAssertEqual(BrowserPanel.problemsText(1), "1 page problem")
        XCTAssertNil(BrowserPanel.problemsText(0))
    }
}
