import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// Ask an Agent on a failed or slow statement, a slow query and a lock (DB-N1).
final class DatabaseAgentBriefTests: XCTestCase {
    private let connection = DatabaseConnection(name: "Shop", kind: .postgres)
    private let users = DatabaseAgentBrief.Table(
        schema: "public", name: "users",
        columns: [CatalogColumn(table: "users", name: "id", type: "int4", nullable: false), CatalogColumn(table: "users", name: "email", type: "text")],
        structure: TableStructure(columns: ["id": .init(primary: true)], indexes: [.init(name: "users_pkey", columns: "id", unique: true, primary: true)]))

    func testAFailedStatementGoesWithItsEngineErrorAndTables() {
        let brief = DatabaseAgentBrief.make(
            .failed(sql: "ALTER USER app PASSWORD 'hunter2'; SELECT emial FROM users", error: "column \"emial\" does not exist"), connection: connection,
            version: "16.2", tables: [users])
        XCTAssertTrue(brief.text.hasPrefix("Database: PostgreSQL 16.2 — the saved connection “Shop”."), brief.text)
        XCTAssertFalse(brief.text.contains("hunter2"), "a password literal is masked")
        XCTAssertTrue(brief.text.contains("column \"emial\" does not exist"))
        XCTAssertEqual(brief.message, "Why did this statement fail, and how should it be written?")
        XCTAssertEqual(brief.parts.map(\.title), ["Its table"])
        XCTAssertTrue(brief.parts[0].text.contains("- id int4 NOT NULL [PK]"), brief.parts[0].text)
        XCTAssertTrue(brief.parts[0].text.contains("users_pkey (id) primary"))
    }

    func testRowsGoOnlyWhenTicked() {
        let rows = QueryResult(columns: ["id", "password_hash", "note"], rows: [["1", "abc", "a|b"], ["2", nil, "x"]])
        let brief = DatabaseAgentBrief.make(.ran(sql: "SELECT * FROM users", duration: 3.2, rows: 2), connection: connection, version: nil, tables: [], rows: rows)
        let part = brief.parts.first { $0.title == "Selected rows" }
        XCTAssertEqual(part?.on, false, "the rows' values go only when the person ticks them")
        XCTAssertFalse(part?.text.contains("abc") ?? true, "a secret-named column is masked even then")
        XCTAssertTrue(part?.text.contains("a\\|b") == true)
        XCTAssertTrue(part?.text.contains("| 2 | NULL | x |") == true, part?.text ?? "")
    }

    func testASlowQueryAndALockSayWhatTheServerSaid() {
        let slow = DatabaseAgentBrief.make(
            .slow(SlowQuery(id: "1", statement: "SELECT * FROM orders WHERE note LIKE $1", calls: 40, total: 80, mean: 2, rows: 10, database: "shop")),
            connection: connection, version: nil, tables: [])
        XCTAssertTrue(slow.text.contains("Called 40 times"), slow.text)
        XCTAssertEqual(slow.message, "Why is this query slow, and what would make it faster?")
        let lock = DatabaseAgentBrief.make(
            .lock(
                LockWait(
                    waiting: "12", waitingUser: "app", waitingStatement: "UPDATE t SET a = 1", blocking: "9", blockingUser: nil, blockingStatement: nil, lock: "RowExclusiveLock on t", seconds: 30)),
            connection: connection, version: nil, tables: [])
        XCTAssertTrue(lock.text.contains("Session 12 (app) waits on session 9 for RowExclusiveLock on t"), lock.text)
        XCTAssertFalse(lock.text.contains("UPDATE t SET a = 1"), "another session's statement only when ticked")
        XCTAssertEqual(lock.parts.map(\.title), ["The waiting session's statement"], "an idle blocker has none")
        XCTAssertEqual(lock.parts.first?.on, false)
    }

    func testEachSQLKindAsksItsVersion() {
        XCTAssertEqual(DatabaseAgentBrief.versionQuery(.postgres), "SHOW server_version")
        XCTAssertEqual(DatabaseAgentBrief.versionQuery(.sqlite), "SELECT sqlite_version()")
        XCTAssertNil(DatabaseAgentBrief.versionQuery(.redis))
        XCTAssertEqual(DatabaseAgentBrief.fenced("a ``` b", info: "sql"), "````sql\na ``` b\n````")
    }

    func testAFailedStatementsRowValuesGoOnlyWhenTicked() {
        let connection = DatabaseConnection(name: "Shop", kind: .postgres)
        let error = "new row for relation \"users\" violates check constraint \"age\"\nDETAIL: Failing row contains (7, alice@example.com, -1)."
        let brief = DatabaseAgentBrief.make(.failed(sql: "INSERT INTO users VALUES (7, 'a', -1)", error: error), connection: connection, version: nil, tables: [])
        XCTAssertFalse(brief.text.contains("alice@example.com"), brief.text)
        XCTAssertTrue(brief.text.contains("Failing row contains (…)"), brief.text)
        let detail = brief.parts.first { $0.title == "The server's detail, with the row's values" }
        XCTAssertEqual(detail?.on, false)
        XCTAssertEqual(detail?.text.contains("alice@example.com"), true)
        XCTAssertEqual(
            DatabaseAgentBrief.rowValuesRedacted("Key (email)=(bob@example.com) already exists."), "Key (email)=(…)")
        XCTAssertEqual(
            DatabaseAgentBrief.rowValuesRedacted("Duplicate entry 'bob@example.com' for key 'users.email'"), "Duplicate entry '…' for key 'users.email'")
        let plain = DatabaseAgentBrief.make(.failed(sql: "SELECT x", error: "column \"x\" does not exist"), connection: connection, version: nil, tables: [])
        XCTAssertTrue(plain.parts.isEmpty, "nothing to leave out")
    }
}
