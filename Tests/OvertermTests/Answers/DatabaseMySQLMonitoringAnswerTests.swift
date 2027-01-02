import XCTest

@testable import OvertermDatabase

/// MySQL's and MariaDB's Server page (`MySQLOps`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseMySQLMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    func testStatements() {
        let cases: [(String, Any)] = [
            ("status", MySQLOps.statusSQL), ("variables", MySQLOps.variablesSQL), ("activity", MySQLOps.activitySQL), ("digest", MySQLOps.digestSQL),
            ("slow-log", MySQLOps.slowLogSQL), ("mysql-locks", MySQLOps.mysqlLocksSQL), ("maria-locks", MySQLOps.mariaLocksSQL),
            ("database-sizes", MySQLOps.databaseSizesSQL), ("table-sizes", MySQLOps.tableSizesSQL), ("index-sizes", MySQLOps.indexSizesSQL),
            ("off-mysql", J.gap(MySQLOps.performanceSchemaOff(mariadb: false))), ("off-mariadb", J.gap(MySQLOps.performanceSchemaOff(mariadb: true))),
        ]
        SharedAnswers.check("database", "monitoring-mysql-statements", cases.map { SharedAnswers.Case($0.0, $0.1) })
        let errors = [
            "SELECT command denied to user 'ot'@'%' for table 'slow_log'", "Access denied; you need (at least one of) the PROCESS privilege(s)",
            "Unknown column", "",
        ]
        SharedAnswers.check(
            "database", "monitoring-mysql-errors",
            errors.map { SharedAnswers.Case($0, MySQLDriver.isPrivilege(DatabaseError.failed($0))) })
    }

    func testOverview() {
        let status = [
            J.result(
                columns: ["Variable_name", "Value"],
                rows: [
                    ["Uptime", "90061"], ["Threads_connected", "7"], ["Threads_running", "2"], ["Max_used_connections", "12"], ["Questions", "123456"],
                    ["Slow_queries", "3"], ["Innodb_buffer_pool_read_requests", "10000"], ["Innodb_buffer_pool_reads", "25"], ["Innodb_row_lock_waits", "4"],
                    ["Aborted_connects", "1"], [nil, "x"], ["Short"],
                ]),
            J.result(columns: ["Variable_name", "Value"], rows: [["UPTIME", "12"], ["Innodb_buffer_pool_read_requests", "0"], ["Innodb_buffer_pool_reads", "0"]]),
            J.result(columns: [], rows: []),
        ]
        let variables = [
            J.result(
                columns: ["version", "comment", "max_connections", "read_only", "pool", "db"],
                rows: [["8.4.3", "MySQL Community Server - GPL", "151", "0", "134217728", "shop"]]),
            J.result(columns: ["version", "comment", "max_connections", "read_only", "pool", "db"], rows: [["11.4.2-MariaDB", nil, nil, "1", nil, nil]]),
            J.result(columns: [], rows: []),
        ]
        let replicas: [[String: Any]?] = [
            J.result(columns: ["Source_Host", "Seconds_Behind_Source"], rows: [["primary.db", "75"]]),
            J.result(columns: ["Master_Host", "Seconds_Behind_Master"], rows: [["old.db", nil]]), J.result(columns: [], rows: []), nil,
        ]
        var cases: [SharedAnswers.Case] = []
        for (index, shape) in status.enumerated() {
            for (variable, replica) in zip(variables, replicas.dropFirst(index % 2)) {
                let answer = MySQLOps.overview(status: J.result(shape), variables: J.result(variable), replica: replica.map(J.result))
                cases.append(SharedAnswers.Case(["status": shape, "variables": variable, "replica": replica.map { $0 as Any } ?? NSNull()], J.overview(answer)))
            }
        }
        SharedAnswers.check("database", "monitoring-mysql-overview", cases)
    }

    func testActivity() {
        let activity = J.result(
            columns: ["id", "user", "client", "database", "state", "seconds", "waiting", "query", "own"],
            rows: [
                ["12", "ot", "10.0.0.2:5555", "shop", "Query", "3", "Sending data", "SELECT SLEEP(10)", "0"],
                ["13", "root", "localhost", nil, "Sleep", "600", "", "", "1"], [nil, nil, nil, nil, nil, nil, nil, nil, nil],
            ])
        SharedAnswers.check(
            "database", "monitoring-mysql-activity",
            [activity, J.result(columns: [], rows: [])].map { SharedAnswers.Case($0, MySQLOps.activity(J.result($0)).map(J.session)) })
    }
}
