import XCTest

@testable import OvertermDatabase

/// A result drawn as a chart (DB-N7).
final class ResultChartTests: XCTestCase {
    func testADateAndACountAreALine() throws {
        let result = QueryResult(columns: ["day", "count"], rows: [["2024-01-02", "5"], ["2024-01-01", "3"], [nil, "1"]])
        let chart = try XCTUnwrap(ResultChart.defaultChart(result))
        XCTAssertEqual(chart.axis, .time)
        XCTAssertEqual(chart.mark, .line)
        XCTAssertEqual(chart.series, ["count"])
        XCTAssertEqual(chart.points.map(\.value), [3, 5], "in time order")
        XCTAssertEqual(chart.skipped, 1, "a row with no date is left out, and said")
    }

    func testACategoryAndNumbersAreBars() throws {
        let result = QueryResult(columns: ["status", "orders", "revenue"], rows: [["open", "3", "10.5"], ["paid", "7", "99"]])
        let chart = try XCTUnwrap(ResultChart.defaultChart(result))
        XCTAssertEqual(chart.axis, .category)
        XCTAssertEqual(chart.mark, .bar)
        XCTAssertEqual(chart.series, ["orders", "revenue"])
        XCTAssertEqual(chart.points.count, 4)
    }

    func testSeriesBySplitsOneColumnByAnothersValues() throws {
        let result = QueryResult(
            columns: ["at", "region", "n"],
            rows: [["2024-01-01 10:00:00", "eu", "1"], ["2024-01-01 10:00:00", "us", "2"], ["2024-01-01T11:00:00Z", "eu", "3"]])
        let chart = try XCTUnwrap(ResultChart.make(result, x: 0, values: [2], split: 1, mark: nil))
        XCTAssertEqual(chart.series, ["eu", "us"])
        XCTAssertEqual(chart.points.filter { $0.series == "eu" }.map(\.value), [1, 3])
    }

    func testWhatCantBeDrawnIsntOffered() {
        XCTAssertFalse(ResultChart.chartable(QueryResult(columns: ["name", "email"], rows: [["a", "b"]])), "no number")
        XCTAssertFalse(ResultChart.chartable(QueryResult(columns: ["n"], rows: [["1"]])), "a number and nothing to put it against")
        XCTAssertFalse(ResultChart.chartable(QueryResult()), "no rows")
        XCTAssertTrue(ResultChart.chartable(QueryResult(columns: ["x", "y"], rows: [["1", "2"], ["2", "4"]])), "two numbers: one along the bottom")
    }

    func testDatesAndNumbersAsDatabasesWriteThem() {
        let reader = ResultChart.DateReader()
        XCTAssertNotNil(reader.date("2024-03-04 05:06:07.123456+00"))
        XCTAssertNotNil(reader.date("2024-03-04T05:06:07.5Z"))
        XCTAssertNotNil(reader.date("2024-03"))
        XCTAssertNil(reader.date("20240304"), "a number isn't a date")
        XCTAssertNil(reader.date("hello"))
        XCTAssertEqual(ResultChart.number("-1.5e3"), -1500)
        XCTAssertNil(ResultChart.number("1,5"))
        XCTAssertNil(ResultChart.number("0x10"))
    }
}
