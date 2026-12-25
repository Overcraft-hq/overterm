import XCTest

@testable import Overterm

/// Overterm as the default browser: which links it takes, and never in an isolated run.
final class BrowserDefaultTests: XCTestCase {
    func testWebLinksAreTheBrowsersAndFilesStayOpenWiths() {
        let urls = [
            URL(string: "https://mail.example/inbox")!, URL(fileURLWithPath: "/tmp/notes.md"), URL(string: "HTTP://localhost:5173/")!,
            URL(string: "mailto:a@b.c")!,
        ]
        let split = BrowserDefault.split(urls)
        XCTAssertEqual(split.web.map(\.absoluteString), ["https://mail.example/inbox", "HTTP://localhost:5173/"])
        XCTAssertEqual(split.other.count, 2)
    }

    func testAnIsolatedRunTakesNoLink() {
        XCTAssertFalse(BrowserDefault.takesLinks(isolated: true))
        XCTAssertTrue(BrowserDefault.takesLinks(isolated: false))
    }

    @MainActor
    func testAnIsolatedRunNeverAsksToBeTheDefault() async {
        XCTAssertTrue(AppEnvironment.isIsolated, "unit tests are isolated")
        let refused = await BrowserDefault.make()
        XCTAssertNotNil(refused)
    }
}
