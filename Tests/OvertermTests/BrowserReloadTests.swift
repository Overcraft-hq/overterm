import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore

/// BROW-G10: a page's own reload on save, and the files that ask for one.
final class BrowserReloadTests: XCTestCase {
    func testAPagesOwnSwitchWinsOverTheSetting() {
        XCTAssertTrue(BrowserReload.reloads(page: nil, setting: true))
        XCTAssertFalse(BrowserReload.reloads(page: nil, setting: false))
        XCTAssertTrue(BrowserReload.reloads(page: true, setting: false))
        XCTAssertFalse(BrowserReload.reloads(page: false, setting: true))
    }

    func testPatterns() {
        XCTAssertTrue(BrowserReload.shouldReload(changed: ["src/app.ts"], patterns: []), "no patterns: any file")
        XCTAssertTrue(BrowserReload.shouldReload(changed: [], patterns: ["*.css"]), "nothing known of what changed: as before")
        XCTAssertTrue(BrowserReload.shouldReload(changed: ["/Users/me/shop/web/site.css"], patterns: ["*.css"]))
        XCTAssertFalse(BrowserReload.shouldReload(changed: ["src/app.ts", "README.md"], patterns: ["*.css", "*.html"]))
        XCTAssertTrue(BrowserReload.shouldReload(changed: ["templates/base/index.html"], patterns: ["templates/*"]))
        XCTAssertTrue(BrowserReload.shouldReload(changed: ["/Users/me/shop/templates/a.html"], patterns: ["templates/*"]), "a path's end")
        XCTAssertFalse(BrowserReload.shouldReload(changed: ["static/a.html"], patterns: ["templates/*"]))
        XCTAssertTrue(BrowserReload.shouldReload(changed: ["a.md"], patterns: ["  "]), "a blank pattern is none")
    }

    func testChangedPathsAreWhatMovedBetweenReads() {
        func file(_ path: String, _ added: Int) -> ChangedFile {
            ChangedFile(path: path, originalPath: nil, kind: .modified, isStaged: false, hasUnstaged: true, added: added, removed: 0)
        }
        let before = [file("a.css", 1), file("b.ts", 2)]
        let after = [file("a.css", 3), file("b.ts", 2), file("c.html", 1)]
        XCTAssertEqual(BrowserReload.changedPaths(from: before, to: after), ["a.css", "c.html"])
        XCTAssertEqual(BrowserReload.changedPaths(from: after, to: [file("b.ts", 2)]), ["a.css", "c.html"], "gone counts too")
    }
}
