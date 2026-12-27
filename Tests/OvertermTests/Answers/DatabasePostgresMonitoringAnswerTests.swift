import XCTest

@testable import OvertermDatabase

/// PostgreSQL's and Redshift's Server page (`PostgresOps`), for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md).
final class DatabasePostgresMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    func testStatements() {
        let cases: [(String, Any)] = [
            ("overview", PostgresOps.overviewSQL), ("redshift-overview", PostgresOps.redshiftOverviewSQL), ("activity", PostgresOps.activitySQL),
            ("redshift-activity", PostgresOps.redshiftActivitySQL), ("slow-0", PostgresOps.slowSQL(version: 0)),
            ("slow-120015", PostgresOps.slowSQL(version: 120015)), ("slow-130000", PostgresOps.slowSQL(version: 130000)),
            ("slow-170002", PostgresOps.slowSQL(version: 170002)), ("redshift-slow", PostgresOps.redshiftSlowSQL), ("locks", PostgresOps.locksSQL),
            ("redshift-locks", PostgresOps.redshiftLocksSQL), ("database-sizes", PostgresOps.databaseSizesSQL), ("table-sizes", PostgresOps.tableSizesSQL),
            ("index-sizes", PostgresOps.indexSizesSQL), ("redshift-tables", PostgresOps.redshiftTablesSQL),
            ("statements-missing-shop", J.gap(PostgresOps.statementsMissing(database: "shop"))),
            ("statements-missing", J.gap(PostgresOps.statementsMissing(database: ""))),
        ]
        SharedAnswers.check("database", "monitoring-postgres-statements", cases.map { SharedAnswers.Case($0.0, $0.1) })
    }

    func testOverview() {
        let columns = [
            "version", "server_version", "uptime", "connections", "max_connections", "cache_hit", "replica", "lag", "replicas", "database",
            "database_size", "commits", "rollbacks", "deadlocks", "waiting",
        ]
        let rows: [[String?]] = [
            [
                "PostgreSQL 16.4 on aarch64-unknown-linux-musl, compiled by gcc", "16.4", "90061.5", "7", "100", "0.99812", "f", nil, "1", "shop",
                "8790016", "12345", "12", "0", "2",
            ],
            ["PostgreSQL 15.2", "15.2", "30", "1", "0", nil, "t", "4.25", nil, "shop", nil, nil, nil, nil, nil],
            ["PostgreSQL 15.2", "15.2", nil, nil, "100", nil, "true", nil, "2", nil, "1", "0", "0", "0", "0"],
            [nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil],
        ]
        var cases: [SharedAnswers.Case] = rows.map { row in
            let shape = J.result(columns: columns, rows: [row])
            return SharedAnswers.Case(["result": shape, "redshift": false], J.overview(PostgresOps.overview(J.result(shape), redshift: false)))
        }
        let redshift = [
            J.result(
                columns: ["version", "database", "connections", "running"],
                rows: [["PostgreSQL 8.0.2 on i686-pc-linux-gnu, compiled by GCC gcc (GCC) 3.4.2 20041017 (Red Hat 3.4.2-6.fc3), Redshift 1.0.77467", "dev", "4", "1"]]),
            J.result(columns: ["version", "database", "connections", "running"], rows: [["PostgreSQL 8.0.2", nil, nil, nil]]),
            J.result(columns: columns, rows: []),
        ]
        cases += redshift.map { shape in
            SharedAnswers.Case(["result": shape, "redshift": true], J.overview(PostgresOps.overview(J.result(shape), redshift: true)))
        }
        cases.append(
            SharedAnswers.Case(
                ["result": J.result(columns: columns, rows: []), "redshift": false],
                J.overview(PostgresOps.overview(J.result(J.result(columns: columns, rows: [])), redshift: false))))
        SharedAnswers.check("database", "monitoring-postgres-overview", cases)
    }

    func testActivitySlowAndLocks() {
        let activity = J.result(
            columns: ["id", "user", "database", "client", "application", "state", "wait_event_type", "wait_event", "query", "seconds", "own"],
            rows: [
                ["4242", "ot", "shop", "10.0.0.2", "psql", "active", "Lock", "relation", "UPDATE t SET a = 1", "12.5", "f"],
                ["17", "ot", "shop", nil, "", "idle", nil, "", "", "3600", "t"], ["9", nil, nil, nil, nil, nil, "IO", nil, nil, nil, nil],
                [nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil],
            ])
        SharedAnswers.check(
            "database", "monitoring-postgres-activity",
            [activity, J.result(columns: [], rows: [])].map { SharedAnswers.Case($0, PostgresOps.activity(J.result($0)).map(J.session)) })
        let slow = J.result(
            columns: ["id", "database", "user", "calls", "total", "mean", "rows", "query"],
            rows: [
                ["111", "shop", "ot", "10", "5.5", "0.55", "100", "SELECT * FROM t WHERE a = $1"], ["111", "shop", "app", "3", "40", "13.3", nil, "SELECT * FROM t WHERE a = $1"],
                ["222", nil, nil, "1", "12.25", "12.25", "1", "VACUUM"], [nil, nil, nil, nil, nil, nil, nil, nil],
            ])
        SharedAnswers.check(
            "database", "monitoring-postgres-slow",
            [slow, J.result(columns: [], rows: [])].map { SharedAnswers.Case($0, PostgresOps.slowQueries(J.result($0)).map(J.slow)) })
        let locks = J.result(
            columns: ["waiting", "waiting_user", "waiting_query", "blocking", "blocking_user", "blocking_query", "lock", "seconds"],
            rows: [
                ["4242", "ot", "UPDATE t SET a = 1", "17", "app", "BEGIN; UPDATE t SET a = 2", "RowExclusiveLock on t", "3.5"],
                [nil, nil, nil, nil, nil, nil, nil, nil],
            ])
        SharedAnswers.check(
            "database", "monitoring-postgres-locks",
            [locks, J.result(columns: [], rows: [])].map { SharedAnswers.Case($0, PostgresOps.locks(J.result($0)).map(J.lock)) })
    }
}
