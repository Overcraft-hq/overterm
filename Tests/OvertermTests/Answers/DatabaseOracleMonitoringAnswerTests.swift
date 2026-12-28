import XCTest

@testable import OvertermDatabase

/// Oracle's Server page (`OracleOps`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class DatabaseOracleMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    func testStatements() {
        let cases: [(String, Any)] = [
            ("overview-full", OracleOps.overviewSQL(fullVersion: true)), ("overview", OracleOps.overviewSQL(fullVersion: false)),
            ("activity", OracleOps.activitySQL), ("slow-total", OracleOps.slowSQL(byMean: false)), ("slow-mean", OracleOps.slowSQL(byMean: true)),
            ("locks", OracleOps.locksSQL), ("schema-sizes", OracleOps.schemaSizesSQL),
            ("dba-tables", OracleOps.segmentSizesSQL(view: "dba_segments", index: false)),
            ("dba-indexes", OracleOps.segmentSizesSQL(view: "dba_segments", index: true)),
            ("user-tables", OracleOps.segmentSizesSQL(view: "user_segments", index: false)),
            ("user-indexes", OracleOps.segmentSizesSQL(view: "user_segments", index: true)), ("program", OracleOps.programName),
        ]
        SharedAnswers.check("database", "monitoring-oracle-statements", cases.map { SharedAnswers.Case($0.0, $0.1) })
        let errors = [
            "ORA-00942: table or view does not exist", "ORA-01031: insufficient privileges",
            "ORA-01039: insufficient privileges on underlying objects of the view", "ORA-00904: \"VERSION_FULL\": invalid identifier",
            "user SCOTT does not exist", "Insufficient Privileges", "ORA-12514: listener does not currently know of service", "",
        ]
        SharedAnswers.check(
            "database", "monitoring-oracle-errors", errors.map { SharedAnswers.Case($0, OracleOps.isPrivilege(DatabaseError.failed($0))) })
        let ids = ["123,4567", "1,1", "1234567890,1234567890", "12345678901,1", "12", "12,", ",3", "12, 3", "1,2,3", "a,b", "12;DROP,1", "１２,3", ""]
        SharedAnswers.check(
            "database", "monitoring-oracle-stop-statements",
            ids.map { id in
                SharedAnswers.Case(
                    id,
                    [
                        "session": OracleOps.isSession(id), "cancel": J.orNull(OracleOps.stopStatement(id, terminate: false)),
                        "kill": J.orNull(OracleOps.stopStatement(id, terminate: true)),
                    ])
            })
    }

    func testStops() {
        let sessions = [
            DatabaseActivity(id: "123,4567", user: "SCOTT", database: "SCOTT", client: "laptop", application: "sqlplus", statement: "SELECT * FROM emp"),
            DatabaseActivity(id: "45,6", user: "OT", client: "mac", application: "Overterm", statement: "ALTER USER a IDENTIFIED BY \"x\""),
            DatabaseActivity(id: "7,8"), DatabaseActivity(id: "12", user: "SYS"),
        ]
        SharedAnswers.check(
            "database", "monitoring-oracle-stops", sessions.map { SharedAnswers.Case(J.session($0), OracleOps.stops(for: $0).map(J.stop)) })
    }

    func testOverview() {
        let columns = [
            "version", "instance_name", "host_name", "uptime", "db_name", "role", "open_mode", "container", "sessions", "active", "max_sessions",
            "processes", "max_processes", "physical_reads", "logical_reads", "commits", "rollbacks",
        ]
        let rows: [[String?]] = [
            [
                "23.5.0.24.07", "FREE", "db.example", "90061", "FREE", "PRIMARY", "READ WRITE", "FREEPDB1", "12", "3", "472", "80", "300", "1500",
                "100000", "4242", "7",
            ],
            ["19.0.0.0.0", "ORCL", nil, "30.5", "ORCL", nil, "MOUNTED", "", "1", nil, "0", "2", "0", "0", "0", "0", nil],
            ["21.3.0.0.0", nil, "h", nil, nil, "PHYSICAL STANDBY", nil, nil, "5.0", nil, "100", nil, "10", "5", nil, nil, nil],
            [nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil, nil],
        ]
        var shapes = rows.map { J.result(columns: columns, rows: [$0]) }
        shapes.append(J.result(columns: columns, rows: []))
        // What every user may read, when v$instance isn't.
        shapes.append(
            J.result(
                columns: ["version", "container", "db_name"],
                rows: [["Oracle Database 23ai Free Release 23.0.0.0.0 - Develop, Learn, and Run for Free", "FREEPDB1", "FREE"]]))
        SharedAnswers.check(
            "database", "monitoring-oracle-overview", shapes.map { SharedAnswers.Case($0, J.overview(OracleOps.overview(J.result($0)))) })
    }

    func testActivityAndSlow() {
        let activity = J.result(
            columns: ["id", "user", "database", "client", "application", "state", "waiting", "seconds", "query", "own"],
            rows: [
                ["123,4567", "SCOTT", "SCOTT", "laptop", "sqlplus", "ACTIVE", "enq: TX - row lock contention", "12", "UPDATE emp SET sal = 1", "0"],
                ["45,6", "OT", "OT", "mac", "Overterm", "INACTIVE", nil, "600", nil, "1"], ["7,8", nil, nil, nil, "", "KILLED", "", nil, "", nil],
                [nil, nil, nil, nil, nil, nil, nil, nil, nil, nil],
            ])
        SharedAnswers.check(
            "database", "monitoring-oracle-activity",
            [activity, J.result(columns: [], rows: [])].map { SharedAnswers.Case($0, OracleOps.activity(J.result($0)).map(J.session)) })
        let columns = ["id", "calls", "total", "mean", "rows", "cpu", "buffer_gets", "query"]
        let byTotal = J.result(
            columns: columns,
            rows: [
                ["a1", "10", "50.5", "5.05", "100", "40.25", "123456", "SELECT * FROM big"], ["b2", "1000", "20", "0.02", nil, nil, nil, "SELECT 1 FROM dual"],
                [nil, "1", "99", "99", "1", "1", "1", "lost"],
            ])
        let byMean = J.result(
            columns: columns,
            rows: [["c3", "1", "30", "30", "1", "0.004", "7", "BEGIN dbms_lock.sleep(30); END;"], ["a1", "10", "50.5", "5.05", "100", "40.25", "123456", "SELECT * FROM big"]])
        let pairs = [[byTotal, byMean], [byMean], [J.result(columns: [], rows: []), J.result(columns: [], rows: [])]]
        SharedAnswers.check(
            "database", "monitoring-oracle-slow",
            pairs.map { pair in SharedAnswers.Case(pair, OracleOps.slowQueries(pair.map { J.result($0) }).map(J.slow)) })
    }
}
