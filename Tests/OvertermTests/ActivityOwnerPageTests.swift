import XCTest

@testable import OvertermActivity

/// FLOW-U7: a Listening row offers its owner's own page — a container's
/// Docker page, a forward's Kubernetes ▸ Forwards, a tunnel's Database —
/// and nothing for an owner without one.
final class ActivityOwnerPageTests: XCTestCase {
    func testEachOwnerWithAPageIsOffered() {
        XCTAssertEqual(ActivityPageActions.ownerPage(.container(name: "acme-db", project: "acme"))?.title, "Show on the Docker Page")
        XCTAssertEqual(ActivityPageActions.ownerPage(.forward(target: "svc/api:80"))?.title, "Show in Kubernetes ▸ Forwards")
        XCTAssertEqual(ActivityPageActions.ownerPage(.tunnel(name: "staging"))?.title, "Show in Database")
        for owner: ActivityPortOwner in [.pane, .bridge, .overterm, .macOS, .elsewhere, .app("Figma"), .engine("docker")] {
            XCTAssertNil(ActivityPageActions.ownerPage(owner), "\(owner)")
        }
    }
}
