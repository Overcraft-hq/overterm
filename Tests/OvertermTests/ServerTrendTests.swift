import XCTest

@testable import OvertermDatabase

/// The Server page's numbers over time (DB-N2).
final class ServerTrendTests: XCTestCase {
    private func overview(connections: Double, commits: Double) -> ServerOverview {
        ServerOverview(measures: [ServerMeasure("Connections", connections, limit: 100), ServerMeasure("Transactions/s", commits, cumulative: true)])
    }

    func testACounterIsDrawnAsItsRate() {
        var trend = ServerTrend()
        let start = Date(timeIntervalSince1970: 1_000)
        trend.add(overview(connections: 10, commits: 1_000), at: start)
        trend.add(overview(connections: 12, commits: 1_050), at: start.addingTimeInterval(5))
        XCTAssertEqual(trend.series.map(\.name), ["Connections", "Transactions/s"])
        XCTAssertEqual(trend.series[0].samples.map(\.value), [10, 12])
        XCTAssertEqual(trend.series[0].limit, 100)
        XCTAssertEqual(trend.series[1].samples.map(\.value), [10], "50 commits in 5 s; the first reading has no rate")
        XCTAssertEqual(trend.series[1].unit, .perSecond)
        XCTAssertEqual(trend.drawable.map(\.name), ["Connections"], "one reading is no line yet")
    }

    func testARestartedCounterStartsAgain() {
        var trend = ServerTrend()
        let start = Date(timeIntervalSince1970: 1_000)
        trend.add(overview(connections: 1, commits: 500), at: start)
        trend.add(overview(connections: 1, commits: 10), at: start.addingTimeInterval(5))
        trend.add(overview(connections: 1, commits: 20), at: start.addingTimeInterval(10))
        XCTAssertEqual(trend.series.first { $0.name == "Transactions/s" }?.samples.map(\.value), [2], "never a negative rate")
    }

    func testOnlyTheLastHalfHourIsKept() {
        var trend = ServerTrend()
        for index in 0..<(ServerTrend.keep + 20) {
            trend.add(overview(connections: Double(index), commits: 0), at: Date(timeIntervalSince1970: Double(index) * 5))
        }
        XCTAssertEqual(trend.series[0].samples.count, ServerTrend.keep)
        XCTAssertEqual(trend.series[0].samples.first?.value, 20)
    }

    func testTheEnginesSayTheirNumbers() {
        let postgres = PostgresOps.overview(
            QueryResult(
                columns: ["server_version", "connections", "max_connections", "cache_hit", "commits", "waiting", "replica"],
                rows: [["16.2", "7", "100", "0.99", "1234", "2", "false"]]), redshift: false)
        XCTAssertEqual(postgres.measures.map(\.name), ["Connections", "Transactions/s", "Cache hit", "Waiting on a lock"])
        XCTAssertEqual(postgres.measures.first?.limit, 100)
        XCTAssertEqual(ServerMeasure.format(0.5, unit: .ratio), OpsText.percent(0.5))
        XCTAssertEqual(ServerMeasure.format(12.345, unit: .perSecond), "12.3/s")
    }
}
