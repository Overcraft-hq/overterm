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

    func testOnlyARunsFirstChangeIsCounted() {
        let run = ["UPDATE t SET v = 0 WHERE v = 1", "DELETE FROM t WHERE v = 0"]
        XCTAssertFalse(SQLRowCount.changedEarlier(in: run, before: 0, kind: .postgres))
        XCTAssertTrue(SQLRowCount.changedEarlier(in: run, before: 1, kind: .postgres), "the UPDATE changes what the DELETE matches")
        let opened = ["BEGIN", "SELECT * FROM t", "SAVEPOINT a", "DELETE FROM t WHERE v = 0"]
        XCTAssertFalse(SQLRowCount.changedEarlier(in: opened, before: 3, kind: .postgres), "reads and a transaction's start change nothing")
        XCTAssertFalse(SQLRowCount.changedEarlier(in: ["START TRANSACTION", "UPDATE t SET a = 1"], before: 1, kind: .mysql))
        XCTAssertTrue(SQLRowCount.changedEarlier(in: ["INSERT INTO t VALUES (1)", "UPDATE t SET a = 1"], before: 1, kind: .mysql))
        XCTAssertTrue(SQLRowCount.changedEarlier(in: ["ROLLBACK", "UPDATE t SET a = 1"], before: 1, kind: .postgres), "a rollback may undo rows")
        XCTAssertTrue(SQLRowCount.earlierChange.contains("earlier statement"))
    }

    func testAStatementCutShortIsRefusedNotTrapped() {
        XCTAssertEqual(refusal("UPDATE t AS"), .unreadable, "AS with no alias after it")
        XCTAssertEqual(refusal("DELETE FROM t AS"), .unreadable)
        XCTAssertEqual(refusal("UPDATE t AS", kind: .mysql), .unreadable)
        XCTAssertEqual(refusal("UPDATE t"), .severalTables, "no SET")
        XCTAssertEqual(refusal("DELETE FROM"), .unreadable)
    }

    func testCommentsTheEngineReadsAreNotCountedAndNoWordsAreGlued() {
        XCTAssertEqual(refusal("DELETE /*+ INDEX(t i) */ FROM t WHERE a = 1", kind: .mysql), .hint)
        XCTAssertEqual(refusal("DELETE FROM t WHERE a = 1 /*!50000 OR 1 = 1 */", kind: .mysql), .hint)
        XCTAssertEqual(refusal("DELETE FROM t WHERE a = 1 --x", kind: .mysql), .unreadable, "MySQL's --x isn't a comment")
        XCTAssertEqual(count("DELETE FROM t WHERE a = 1 -- why", kind: .mysql), "SELECT count(*) FROM t WHERE a = 1")
        XCTAssertEqual(count("DELETE FROM t WHERE a/**/=/**/1 AND/**/b = 2"), "SELECT count(*) FROM t WHERE a = 1 AND b = 2", "a space where a comment was")
        let counted = try? SQLRowCount.count(for: "DELETE FROM \"Sales\".\"Order Items\" WHERE a = 1", kind: .postgres).get()
        XCTAssertEqual(counted?.schema, "Sales")
        XCTAssertEqual(counted?.name, "Order Items")
    }

    func testADeleteSaysWhatItMayCascadeTo() {
        let connection = DatabaseConnection(name: "Shop", kind: .postgres)
        XCTAssertEqual(
            SQLRowCount.sentence(.counted(3, table: "orders", deletes: true, cascades: ["public.order_items", "public.payments"]), on: connection),
            "This deletes 3 rows of orders on “Shop”, and may cascade to public.order_items, public.payments.")
        XCTAssertEqual(SQLRowCount.sentence(.counted(0, table: "orders", deletes: true, cascades: ["x"]), on: connection), "This deletes 0 rows of orders on “Shop”.")
        XCTAssertEqual(
            SQLRowCount.cascadeQuery(kind: .postgres, schema: "public", table: "orders")?.contains("confdeltype = 'c' AND c.confrelid = '\"public\".\"orders\"'::regclass"), true)
        XCTAssertEqual(SQLRowCount.cascadeQuery(kind: .mysql, schema: nil, table: "o'rders")?.contains("REFERENCED_TABLE_NAME = 'o''rders'"), true)
        XCTAssertNotNil(SQLRowCount.cascadeQuery(kind: .sqlite, schema: nil, table: "orders"))
        XCTAssertNil(SQLRowCount.cascadeQuery(kind: .clickhouse, schema: nil, table: "orders"))
        XCTAssertEqual(SQLRowCount.cascades(in: QueryResult(columns: ["t"], rows: [["a"], [nil], ["b"]])), ["a", "b"])
    }

    func testAWhereThatLocksOrCallsAnUnknownFunctionIsNotCounted() {
        XCTAssertEqual(refusal("DELETE FROM t WHERE id IN (SELECT id FROM u FOR UPDATE)"), .locks)
        XCTAssertEqual(refusal("DELETE FROM t WHERE id IN (SELECT id FROM u FOR SHARE)"), .locks)
        XCTAssertEqual(refusal("DELETE FROM t WHERE id = nextval('s')"), .function("nextval"))
        XCTAssertEqual(refusal("DELETE FROM t WHERE audit_and_check(id)"), .function("audit_and_check"))
        XCTAssertEqual(refusal("DELETE FROM t WHERE pg_catalog.lower(name) = 'x'"), .function("lower"), "a qualified name may be anyone's")
        XCTAssertEqual(refusal("DELETE FROM t WHERE \"f\"(id)"), .function("f"))
        XCTAssertEqual(
            count("DELETE FROM t WHERE lower(name) = 'x' AND id IN (1, 2) AND created < now() - interval '1 day' AND CAST(a AS numeric(10, 2)) > 1"),
            "SELECT count(*) FROM t WHERE lower(name) = 'x' AND id IN (1, 2) AND created < now() - interval '1 day' AND CAST(a AS numeric(10, 2)) > 1")
        XCTAssertEqual(SQLRowCount.Refusal.function("nextval").words, "its WHERE calls nextval(), which a count would call too")
    }

    func testACountIsSentReadOnlyAndTimed() throws {
        let count = try SQLRowCount.count(for: "DELETE FROM t WHERE a = 1", kind: .postgres).get()
        XCTAssertEqual(
            SQLRowCount.sending(count, kind: .postgres),
            .init(before: ["BEGIN READ ONLY", "SET LOCAL statement_timeout = 5000"], count: "SELECT count(*) FROM t WHERE a = 1", after: ["ROLLBACK"]))
        XCTAssertEqual(
            SQLRowCount.sending(count, kind: .mysql),
            .init(before: ["START TRANSACTION READ ONLY"], count: "SELECT /*+ MAX_EXECUTION_TIME(5000) */ count(*) FROM t WHERE a = 1", after: ["ROLLBACK"]))
        XCTAssertEqual(SQLRowCount.sending(count, kind: .mariadb).count, "SET STATEMENT max_statement_time = 5 FOR SELECT count(*) FROM t WHERE a = 1")
        XCTAssertEqual(SQLRowCount.sending(count, kind: .clickhouse).count, "SELECT count(*) FROM t WHERE a = 1 SETTINGS max_execution_time = 5")
        XCTAssertEqual(SQLRowCount.sending(count, kind: .sqlite), .init(count: "SELECT count(*) FROM t WHERE a = 1"))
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
