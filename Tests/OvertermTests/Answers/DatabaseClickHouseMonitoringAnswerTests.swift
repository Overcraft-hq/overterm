import XCTest

@testable import OvertermDatabase

/// ClickHouse's Server page read from its `system` tables (`ClickHouseOps`,
/// and `PostgresOps.sizes` that its Sizes uses), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseClickHouseMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    func testStatements() {
        SharedAnswers.check(
            "database", "monitoring-clickhouse-statements",
            [
                SharedAnswers.Case("marker", ClickHouseOps.marker), SharedAnswers.Case("overview", ClickHouseOps.overviewSQL),
                SharedAnswers.Case("activity", ClickHouseOps.activitySQL), SharedAnswers.Case("slow-total", ClickHouseOps.slowSQL(byMean: false)),
                SharedAnswers.Case("slow-mean", ClickHouseOps.slowSQL(byMean: true)), SharedAnswers.Case("database-sizes", ClickHouseOps.databaseSizesSQL),
                SharedAnswers.Case("table-sizes", ClickHouseOps.tableSizesSQL), SharedAnswers.Case("index-sizes", ClickHouseOps.skipIndexSizesSQL),
                SharedAnswers.Case("query-log-missing", J.gap(ClickHouseOps.queryLogMissing)),
            ])
        let errors = [
            "Code: 497. DB::Exception: ot: Not enough privileges. (ACCESS_DENIED)", "Code: 60. DB::Exception: Table system.query_log does not exist. (UNKNOWN_TABLE)",
            "Database x doesn't exist", "Syntax error", "",
        ]
        SharedAnswers.check(
            "database", "monitoring-clickhouse-errors",
            errors.map { text in
                let error = DatabaseError.failed(text)
                return SharedAnswers.Case(text, ["privilege": ClickHouseOps.isPrivilege(error), "missing": ClickHouseOps.isMissing(error)])
            })
    }

    func testOverview() {
        let columns = [
            "version", "uptime", "host", "db", "running", "connections", "memory", "memory_total", "mark_hits", "mark_misses", "queries", "failed",
            "merges", "mutations", "total_rows", "total_bytes",
        ]
        let rows: [[String?]] = [
            ["24.8.4.13", "90061", "ch-1", "default", "3", "12", "524288000", "17179869184", "900", "100", "12345", "7", "2", "1", "1000000", "1073741824"],
            ["24.8", "12.5", nil, "default", "1", nil, nil, nil, "0", "0", nil, nil, nil, nil, nil, nil],
        ]
        let maxes: [[String: Any]?] = [J.result(columns: ["value"], rows: [["4096"]]), J.result(columns: ["value"], rows: [["many"]]), nil]
        let replicas: [[String: Any]?] = [
            J.result(columns: ["replicas", "delay"], rows: [["4", "75"]]), J.result(columns: ["replicas", "delay"], rows: [["0", "0"]]),
            J.result(columns: ["replicas", "delay"], rows: [["2", nil]]), nil,
        ]
        var cases: [SharedAnswers.Case] = []
        for row in rows {
            for (max, replica) in zip(maxes + [nil], replicas) {
                for readOnly in [false, true] {
                    let result = J.result(columns: columns, rows: [row])
                    let answer = ClickHouseOps.overview(
                        J.result(result), maxConnections: max.map(J.result), replicas: replica.map(J.result), readOnly: readOnly)
                    cases.append(
                        SharedAnswers.Case(
                            ["result": result, "max": max ?? NSNull(), "replicas": replica ?? NSNull(), "read-only": readOnly], J.overview(answer)))
                }
            }
        }
        let empty = J.result(columns: columns, rows: [])
        cases.append(
            SharedAnswers.Case(
                ["result": empty, "max": NSNull(), "replicas": NSNull(), "read-only": false],
                J.overview(ClickHouseOps.overview(J.result(empty), maxConnections: nil, replicas: nil, readOnly: false))))
        SharedAnswers.check("database", "monitoring-clickhouse-overview", cases)
    }

    func testActivityAndSlowQueries() {
        let activity = J.result(
            columns: ["id", "user", "db", "client", "client_name", "http_user_agent", "seconds", "query", "is_cancelled", "read_rows", "memory", "own"],
            rows: [
                ["q-1", "ot", "shop", "::ffff:10.0.0.2", "", "curl/8.4", "12.5", "SELECT sleep(3)", "0", "1000", "1.00 MiB", "0"],
                ["q-2", "default", "", "::1", "clickhouse-client", nil, "0.01", "\(ClickHouseOps.marker)SELECT 1", "1", nil, nil, "1"],
                [nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil],
            ])
        SharedAnswers.check(
            "database", "monitoring-clickhouse-activity",
            [activity, J.result(columns: [], rows: [])].map { shape in
                SharedAnswers.Case(shape, ClickHouseOps.activity(J.result(shape)).map(J.session))
            })
        let slowColumns = ["hash", "db", "who", "calls", "total", "mean", "result_count", "read_size", "text"]
        let byTotal = J.result(
            columns: slowColumns,
            rows: [
                ["111", "shop", "ot", "10", "50.5", "5.05", "100", "1.00 GiB", "SELECT * FROM t"],
                ["222", "", "default", "1000", "20", "0.02", nil, nil, "INSERT INTO t VALUES"], [nil, "x", "y", "1", "1", "1", "1", "1 B", "z"],
            ])
        let byMean = J.result(
            columns: slowColumns,
            rows: [["333", "shop", "ot", "1", "30", "30", "1", "10.00 KiB", "OPTIMIZE TABLE t"], ["111", "shop", "ot", "10", "50.5", "5.05", "100", "1.00 GiB", "SELECT * FROM t"]])
        SharedAnswers.check(
            "database", "monitoring-clickhouse-slow",
            [[byTotal, byMean], [byMean], []].map { shapes in
                SharedAnswers.Case(shapes, ClickHouseOps.slowQueries(shapes.map(J.result)).map(J.slow))
            })
        let sessions = [
            DatabaseActivity(id: "q-1", user: "ot", database: "shop", client: "10.0.0.2", statement: "SELECT sleep(3)"), DatabaseActivity(id: "it's"),
            DatabaseActivity(id: ""),
        ]
        SharedAnswers.check(
            "database", "monitoring-clickhouse-stops",
            sessions.map { session in
                SharedAnswers.Case(J.session(session), (ClickHouseDriver.sessionStops(for: session, kind: .clickhouse) ?? []).map(J.stop))
            })
    }

    /// `PostgresOps.sizes`, which every SQL engine's Sizes reads its rows with.
    func testSizeRows() {
        let shapes = [
            J.result(
                columns: ["schema", "name", "bytes", "detail"],
                rows: [["public", "orders", "8192", "rows ≈ 10"], [nil, "shop", "1.5e9", nil], ["x", nil, "1", "no name"], ["y", "z", nil, nil]]),
            J.result(columns: ["NAME", "Bytes"], rows: [["upper", "2048"]]), J.result(columns: [], rows: []),
            // ClickHouse's size queries name the column `size`: Swift reads `bytes` alone.
            J.result(columns: ["schema", "name", "size", "detail"], rows: [["shop", "events", "4096", "rows 10, 1 parts"]]),
        ]
        SharedAnswers.check(
            "database", "monitoring-size-rows",
            shapes.map { shape in
                SharedAnswers.Case(shape, J.sizes(DatabaseSizes(tables: PostgresOps.sizes(J.result(shape)))))
            })
    }
}
