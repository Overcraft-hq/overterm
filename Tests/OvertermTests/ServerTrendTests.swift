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

    func testAGapBreaksTheLineAndDrawsNoAverageRate() {
        var trend = ServerTrend()
        let start = Date(timeIntervalSince1970: 1_000)
        trend.add(overview(connections: 1, commits: 0), at: start)
        trend.add(overview(connections: 2, commits: 50), at: start.addingTimeInterval(5))
        // Hidden for a minute: the counter's rate over it isn't drawn.
        trend.add(overview(connections: 3, commits: 6_050), at: start.addingTimeInterval(65))
        trend.add(overview(connections: 4, commits: 6_100), at: start.addingTimeInterval(70))
        let rates = trend.series.first { $0.name == "Transactions/s" }?.samples
        XCTAssertEqual(rates?.map(\.value), [10, 10], "no 100/s averaged over the gap")
        XCTAssertEqual(rates?.map(\.segment), [0, 1])
        XCTAssertEqual(trend.series[0].samples.map(\.segment), [0, 0, 1, 1], "a new stretch of line after the gap")
    }

    func testAHugeNumberIsSaidWithoutATrap() {
        XCTAssertEqual(ServerMeasure.format(1e300, unit: .count), "1e+300")
        XCTAssertEqual(ServerMeasure.format(1e20, unit: .perSecond), "1e+20/s")
        XCTAssertEqual(ServerMeasure.format(42, unit: .count), "42")
        XCTAssertEqual(ServerMeasure.format(250, unit: .perSecond), "250/s")
        XCTAssertEqual(ServerMeasure.format(1e20, unit: .seconds), "1e+20 s")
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
