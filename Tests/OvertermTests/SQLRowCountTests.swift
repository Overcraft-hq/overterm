import XCTest

@testable import Overterm
@testable import OvertermDatabase

/// An UPDATE's or a DELETE's rows counted before it is sent (DB-N8).
@MainActor
final class SQLRowCountTests: XCTestCase {
    private func count(_ sql: String, kind: DatabaseKind = .postgres) -> String? {
        try? SQLRowCount.count(for: sql, kind: kind).get().sql
    }

    private func refusal(_ sql: String, kind: DatabaseKind = .postgres) -> SQLRowCount.Refusal? {
        if case .failure(let refusal) = SQLRowCount.count(for: sql, kind: kind) { return refusal }
        return nil
    }

    func testTheSameTableAndWhereAreCounted() {
        XCTAssertEqual(
            count("UPDATE public.users SET name = 'x', a = (SELECT 1 FROM t) WHERE id > 3 AND x = 'it''s' RETURNING id;"),
            "SELECT count(*) FROM public.users WHERE id > 3 AND x = 'it''s'", "RETURNING and the SET list left out; a subquery's FROM isn't the statement's")
        XCTAssertEqual(count("DELETE FROM \"Order Items\" AS oi WHERE oi.qty = 0"), "SELECT count(*) FROM \"Order Items\" AS oi WHERE oi.qty = 0")
        XCTAssertEqual(count("update users u set name = 'x'"), "SELECT count(*) FROM users u", "no WHERE: the whole table")
        XCTAssertEqual(count("DELETE FROM ONLY t -- why\nWHERE a = 1"), "SELECT count(*) FROM ONLY t WHERE a = 1")
        XCTAssertEqual(count("DELETE FROM `orders` WHERE note = 'a\\'b'", kind: .mysql), "SELECT count(*) FROM `orders` WHERE note = 'a\\'b'")
        XCTAssertEqual(try SQLRowCount.count(for: "DELETE FROM t WHERE a = 1", kind: .sqlite).get().deletes, true)
    }

    func testWhatCantBeCountedSaysWhy() {
        XCTAssertEqual(refusal("DELETE FROM t USING u WHERE t.id = u.id"), .severalTables)
        XCTAssertEqual(refusal("UPDATE t1, t2 SET t1.a = 1 WHERE t1.id = t2.id", kind: .mysql), .severalTables)
        XCTAssertEqual(refusal("UPDATE t SET a = 1 FROM u WHERE t.id = u.id"), .severalTables)
        XCTAssertEqual(refusal("DELETE t1 FROM t1 JOIN t2 ON t1.id = t2.id", kind: .mysql), .severalTables)
        XCTAssertEqual(refusal("DELETE FROM t WHERE a = 1 ORDER BY id LIMIT 10", kind: .mysql), .orderOrLimit)
        XCTAssertEqual(refusal("WITH old AS (SELECT id FROM t) DELETE FROM t WHERE id IN (SELECT id FROM old)"), .with)
        XCTAssertEqual(refusal("UPDATE t SET a = 1 WHERE CURRENT OF c"), .cursor)
        XCTAssertEqual(refusal("UPDATE t SET a = 'open"), .unreadable)
        XCTAssertEqual(refusal("db.orders.deleteMany({})", kind: .mongodb), .notSQL)
    }

    func testOnlyAChangeOnASQLConnectionIsCounted() {
        XCTAssertTrue(SQLRowCount.applies(to: "update t set a = 1", kind: .postgres))
        XCTAssertTrue(SQLRowCount.applies(to: "WITH x AS (SELECT 1) DELETE FROM t", kind: .postgres), "said it couldn't be counted, not skipped")
        XCTAssertFalse(SQLRowCount.applies(to: "SELECT * FROM t", kind: .postgres))
        XCTAssertFalse(SQLRowCount.applies(to: "DEL key", kind: .redis))
    }

    func testTheQuestionSaysHowManyRowsOfWhichTableOnWhichConnection() {
        let connection = DatabaseConnection(name: "Shop", kind: .postgres)
        XCTAssertEqual(
            SQLRowCount.sentence(.counted(12, table: "public.users", deletes: false), on: connection), "This changes 12 rows of public.users on “Shop”.")
        XCTAssertEqual(SQLRowCount.sentence(.counted(1, table: "t", deletes: true), on: connection), "This deletes 1 row of t on “Shop”.")
        let question = SQLRowCount.question("DELETE FROM t", outcome: .notCounted(SQLRowCount.Refusal.severalTables.words), why: "It has no WHERE.", on: connection)
        XCTAssertTrue(question.detail.hasPrefix("Overterm couldn't count the rows this changes: it names more than one table"), question.detail)
        XCTAssertTrue(question.detail.hasSuffix("It has no WHERE."))
        XCTAssertEqual(SQLRowCount.rows(in: QueryResult(columns: ["count"], rows: [["42"]])), 42)
    }
}
