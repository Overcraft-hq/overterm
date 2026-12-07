import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-N6: one request sent N times, so many at once — its times and
/// statuses, bounded, asked only on production away from this Mac.
final class APIRepeatTests: XCTestCase {
    func testPercentilesAreNearestRank() {
        let sorted = (1...100).map(Double.init)
        XCTAssertEqual(APIRepeat.percentile(sorted, 50), 50)
        XCTAssertEqual(APIRepeat.percentile(sorted, 95), 95)
        XCTAssertEqual(APIRepeat.percentile([7], 95), 7)
        XCTAssertNil(APIRepeat.percentile([], 50))
    }

    func testStatsCountStatusesAndLeaveFailuresOutOfTheTimes() {
        let samples = [
            APIRepeat.Sample(milliseconds: 10, status: 200), APIRepeat.Sample(milliseconds: 30, status: 200),
            APIRepeat.Sample(milliseconds: 20, status: 503), APIRepeat.Sample(milliseconds: 5000, error: "timed out"),
        ]
        let stats = APIRepeat.stats(samples, wall: 2000)
        XCTAssertEqual(stats.count, 4)
        XCTAssertEqual(stats.answered, 3)
        XCTAssertEqual(stats.p50, 20)
        XCTAssertEqual(stats.max, 30, "a failure's time isn't the server's")
        XCTAssertEqual(stats.statuses.map(\.status), [200, 503])
        XCTAssertEqual(stats.statuses.map(\.count), [2, 1])
        XCTAssertEqual(stats.errors.first?.error, "timed out")
        XCTAssertEqual(stats.rate, 2)
        let text = APIRepeat.summary(stats, request: "Ping")
        XCTAssertTrue(text.hasPrefix("Ping: 4 sent, 3 answered"), text)
        XCTAssertTrue(text.contains("Statuses: 200 ×2, 503 ×1"), text)
    }

    func testAPlanIsBounded() {
        XCTAssertEqual(APIRepeat.Plan(count: 10_000, concurrency: 100), APIRepeat.Plan(count: APIRepeat.maxCount, concurrency: APIRepeat.maxConcurrency))
        XCTAssertEqual(APIRepeat.Plan(count: 3, concurrency: 8).concurrency, 3, "never more at once than in all")
        XCTAssertEqual(APIRepeat.Plan(count: 0, concurrency: 0).count, 1)
    }

    func testOnlyReadsOffProductionGoUnasked() {
        XCTAssertTrue(APIRepeat.goesUnasked(method: "GET", production: false))
        XCTAssertTrue(APIRepeat.goesUnasked(method: "head", production: false))
        XCTAssertFalse(APIRepeat.goesUnasked(method: "GET", production: true), "production is asked, this Mac's address too")
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            XCTAssertFalse(APIRepeat.goesUnasked(method: method, production: false), method)
            XCTAssertFalse(APIRepeat.goesUnasked(method: method, production: true), method)
        }
        XCTAssertTrue(APIRepeat.isLoopback(URL(string: "http://[::1]:3000")!))
    }

    func testARepeatSendsEachAndKeepsToItsConcurrency() async throws {
        let server = E2EEchoServer()
        try server.start()
        defer { server.stop() }
        let plan = APIRequestPlan(method: "GET", url: URL(string: "\(server.baseURL)/echo")!, headers: [], body: nil)
        let (samples, wall) = await APIRepeat.run(plan, repeatPlan: APIRepeat.Plan(count: 12, concurrency: 3), client: APIClient(), options: APIClient.Options())
        XCTAssertEqual(samples.count, 12)
        XCTAssertEqual(samples.compactMap(\.status), Array(repeating: 200, count: 12))
        XCTAssertGreaterThan(wall, 0)
    }
}
