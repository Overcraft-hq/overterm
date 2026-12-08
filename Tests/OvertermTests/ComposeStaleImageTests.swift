import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// A service's image older than the code it is built from (DOCK-N2).
final class ComposeStaleImageTests: XCTestCase {
    func testWatchedOrMountedServicesAreSkipped() {
        XCTAssertTrue(ComposeStaleImage.skipped(context: "/w/shop/web", watched: true, bindSources: []))
        XCTAssertTrue(ComposeStaleImage.skipped(context: "/w/shop/web", watched: false, bindSources: ["/w/shop/web/src"]))
        XCTAssertTrue(ComposeStaleImage.skipped(context: "/w/shop/web", watched: false, bindSources: ["/host_mnt/w/shop"]))
        XCTAssertFalse(ComposeStaleImage.skipped(context: "/w/shop/web", watched: false, bindSources: ["/w/shop/data", "/var/run/docker.sock"]))
    }

    func testChangesNewerThanTheImage() {
        let log = "1700000300\n1700000200\n1700000100\n"
        XCTAssertEqual(ComposeStaleImage.commitTimes(fromLog: log), [1_700_000_300, 1_700_000_200, 1_700_000_100])
        XCTAssertEqual(ComposeStaleImage.changes(commitTimes: [300, 200, 100], dirtyTimes: [50, 400, .max], created: 150), 4)
        XCTAssertEqual(ComposeStaleImage.changes(commitTimes: [100], dirtyTimes: [], created: 150), 0)
    }

    func testStatusPaths() {
        let status = " M web/app.js\n?? web/new.js\nR  web/old.js -> web/renamed.js\n M \"web/with space.js\"\n"
        XCTAssertEqual(ComposeStaleImage.paths(fromStatus: status), ["web/app.js", "web/new.js", "web/renamed.js", "web/with space.js"])
    }

    func testWhatTheRowSays() {
        XCTAssertNil(ComposeStaleImage.said(service: "web", changes: 0))
        XCTAssertEqual(ComposeStaleImage.said(service: "web", changes: 1), "web's image is probably older than 1 change here")
        XCTAssertEqual(ComposeStaleImage.said(service: "web", changes: 3), "web's image is probably older than 3 changes here")
        XCTAssertEqual(ComposeStaleImage.said(service: "web", changes: 140), "web's image is probably older than 100 or more changes here")
    }
}
