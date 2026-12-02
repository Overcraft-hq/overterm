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
}
