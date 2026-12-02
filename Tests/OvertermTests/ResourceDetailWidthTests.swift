import XCTest

@testable import Overterm

/// The list pages' one detail width (CON-N3): Docker's, Kubernetes' and
/// Activity's detail all follow `ResourceDetailWidth`.
final class ResourceDetailWidthTests: XCTestCase {
    func testAShareOfTheRoomBetweenTheLimits() {
        XCTAssertEqual(ResourceDetailWidth.width(available: 1000), 450)
        // Never narrower than the minimum…
        XCTAssertEqual(ResourceDetailWidth.width(available: 700), ResourceDetailWidth.minimum)
        // …nor, unasked, wider than the preferred maximum.
        XCTAssertEqual(ResourceDetailWidth.width(available: 2000), ResourceDetailWidth.preferredMaximum)
    }

    func testTheListKeepsItsRoom() {
        // A width asked for gives way to the list's minimum, then the maximum.
        XCTAssertEqual(ResourceDetailWidth.width(available: 800, preferred: 600), 800 - ResourceDetailWidth.listMinimum)
        XCTAssertEqual(ResourceDetailWidth.width(available: 3000, preferred: 900), ResourceDetailWidth.maximum)
        XCTAssertEqual(ResourceDetailWidth.width(available: 1200, preferred: 100), ResourceDetailWidth.minimum)
    }

    func testAPageTooNarrowStillShowsTheMinimum() {
        XCTAssertEqual(ResourceDetailWidth.width(available: 400), ResourceDetailWidth.minimum)
        XCTAssertEqual(ResourceDetailWidth.width(available: 400, preferred: 500), ResourceDetailWidth.minimum)
    }

    func testEveryWidthIsWithinTheLimits() {
        for available in stride(from: CGFloat(0), through: 3000, by: 37) {
            for preferred in [nil, 0, 330, 500, 700, 5000] as [CGFloat?] {
                let width = ResourceDetailWidth.width(available: available, preferred: preferred)
                XCTAssertGreaterThanOrEqual(width, ResourceDetailWidth.minimum)
                XCTAssertLessThanOrEqual(width, ResourceDetailWidth.maximum)
            }
        }
    }

    func testADragFromTheWidthItBeganAt() {
        // Leftwards widens, rightwards narrows, within the limits.
        XCTAssertEqual(ResourceDetailWidth.dragged(from: 450, by: -50, available: 1200), 500)
        XCTAssertEqual(ResourceDetailWidth.dragged(from: 450, by: 80, available: 1200), 370)
        XCTAssertEqual(ResourceDetailWidth.dragged(from: 450, by: 400, available: 1200), ResourceDetailWidth.minimum)
        XCTAssertEqual(ResourceDetailWidth.dragged(from: 450, by: -900, available: 1200), ResourceDetailWidth.maximum)
        XCTAssertEqual(ResourceDetailWidth.dragged(from: 450, by: -900, available: 900), 900 - ResourceDetailWidth.listMinimum)
        XCTAssertEqual(ResourceDetailWidth.stepped(from: 450, wider: true, available: 1200), 450 + ResourceDetailWidth.step)
        XCTAssertEqual(ResourceDetailWidth.stepped(from: 450, wider: false, available: 1200), 450 - ResourceDetailWidth.step)
    }

    @MainActor
    func testEachPageKeepsItsOwnWidth() throws {
        let suite = "ResourceDetailWidthTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let widths = ResourceDetailWidths(defaults: defaults)
        XCTAssertNil(widths.width(of: "docker"), "none until dragged")
        widths.set(480.4, for: "docker")
        widths.set(9000, for: "kubernetes")
        XCTAssertEqual(widths.width(of: "docker"), 480)
        XCTAssertEqual(widths.width(of: "kubernetes"), ResourceDetailWidth.maximum, "kept within the limits")
        XCTAssertNil(widths.width(of: "activity"))
        // Read again by the next launch.
        let again = ResourceDetailWidths(defaults: defaults)
        XCTAssertEqual(again.width(of: "docker"), 480)
        XCTAssertEqual(again.width(of: "kubernetes"), ResourceDetailWidth.maximum)
        // A double-click forgets it: the page's share again.
        again.set(nil, for: "docker")
        XCTAssertNil(again.width(of: "docker"))
        XCTAssertNil(defaults.object(forKey: ResourceDetailWidths.key("docker")))
        XCTAssertEqual(ResourceDetailWidths(defaults: defaults).widths, ["kubernetes": ResourceDetailWidth.maximum])
    }
}
