import XCTest

@testable import OvertermDatabase

/// The rows an UPDATE or a DELETE changes, counted first (DB-N8), for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseRowCountAnswerTests: XCTestCase {
    static let statements = [
        "UPDATE public.users SET name = 'x', a = (SELECT 1 FROM t) WHERE id > 3 AND x = 'it''s' RETURNING id;", #"DELETE FROM "Order Items" WHERE "a""b" = 1"#,
        "update users u set name = 'x'", "DELETE FROM ONLY t -- why\nWHERE a = 1", "DELETE FROM `orders` WHERE note = 'a\\'b'", "DELETE FROM t WHERE a = 1",
        "DELETE FROM t USING u WHERE t.id = u.id", "UPDATE t1, t2 SET t1.a = 1 WHERE t1.id = t2.id", "UPDATE t SET a = 1 FROM u WHERE t.id = u.id",
        "DELETE t1 FROM t1 JOIN t2 ON t1.id = t2.id", "DELETE FROM t WHERE a = 1 ORDER BY id LIMIT 10",
        "WITH old AS (SELECT id FROM t) DELETE FROM t WHERE id IN (SELECT id FROM old)", "UPDATE t SET a = 1 WHERE CURRENT OF c", "UPDATE t SET a = 'open",
        "UPDATE t SET a = 1", "UPDATE t AS", "DELETE FROM t AS", "UPDATE t", "DELETE FROM", "DELETE /*+ INDEX(t i) */ FROM t WHERE a = 1",
        "DELETE FROM t WHERE a = 1 /*!50000 OR 1 = 1 */", "DELETE FROM t WHERE a = 1 --x", "DELETE FROM t WHERE a = 1 -- why",
        "DELETE FROM t WHERE a/**/=/**/1 AND/**/b = 2", "DELETE FROM t WHERE id IN (SELECT id FROM u FOR UPDATE)",
        "DELETE FROM t WHERE id IN (SELECT id FROM u FOR SHARE)", "DELETE FROM t WHERE id = nextval('s')", "DELETE FROM t WHERE audit_and_check(id)",
        "DELETE FROM t WHERE pg_catalog.lower(name) = 'x'", #"DELETE FROM t WHERE "lower"(name) = 'x'"#,
        "DELETE FROM t WHERE lower(name) = 'x' AND id IN (1, 2) AND created < now() - interval '1 day' AND CAST(a AS numeric(10, 2)) > 1",
        "SELECT 1", "INSERT INTO t VALUES (1)", "DELETE FROM t; DELETE FROM u", "DELETE FROM t WHERE", "DELETE FROM s.t x WHERE x.a = 1 RETURNING *",
        "UPDATE LOW_PRIORITY IGNORE t SET a = 1 WHERE b LOCK IN SHARE MODE", "DELETE QUICK FROM t", "DELETE FROM t, u WHERE 1",
        "UPDATE t SET a = 1 OUTPUT inserted.a WHERE b = 2", "", "WITH x AS (SELECT 1) SELECT * FROM x",
    ]

    func testACount() {
        let kinds: [(String, DatabaseKind)] = [("postgres", .postgres), ("mysql", .mysql), ("mariadb", .mariadb), ("sqlite", .sqlite), ("clickhouse", .clickhouse), ("redis", .redis)]
        var cases: [SharedAnswers.Case] = []
        for statement in Self.statements {
            var answer: [String: Any] = [:]
            for (name, kind) in kinds {
                var one: [String: Any] = ["applies": SQLRowCount.applies(to: statement, kind: kind)]
                switch SQLRowCount.count(for: statement, kind: kind) {
                case .success(let count):
                    let sending = SQLRowCount.sending(count, kind: kind)
                    one["count"] = [
                        "table": count.table, "sql": count.sql, "deletes": count.deletes, "schema": count.schema.map { $0 as Any } ?? NSNull(),
                        "name": count.name, "before": sending.before, "send": sending.count, "after": sending.after,
                        "cascade": SQLRowCount.cascadeQuery(kind: kind, schema: count.schema, table: count.name).map { $0 as Any } ?? NSNull(),
                    ]
                case .failure(let why): one["refused"] = why.words
                }
                answer[name] = one
            }
            cases.append(SharedAnswers.Case(["statement": statement], answer))
        }
        SharedAnswers.check("database", "row-count", cases)
    }

    func testTheSentence() {
        var connection = DatabaseConnection(name: "Shop", kind: .postgres)
        connection.host = "db"
        let outcomes: [(String, SQLRowCount.Outcome)] = [
            ("one", .counted(1, table: "public.users", deletes: false)), ("none", .counted(0, table: "t", deletes: true, cascades: ["a"])),
            ("cascades", .counted(12, table: "t", deletes: true, cascades: ["a", "b", "c", "d", "e", "f", "g"])),
            ("not", .notCounted("it starts with WITH")),
        ]
        SharedAnswers.check(
            "database", "row-count-sentence",
            outcomes.map { name, outcome in SharedAnswers.Case(["outcome": name], SQLRowCount.sentence(outcome, on: connection)) })
        let answers = ["12", " 7 ", "3.0", "x", "", "-2", "+5"]
        SharedAnswers.check(
            "database", "row-count-rows",
            answers.map { cell in
                SharedAnswers.Case(["cell": cell], SQLRowCount.rows(in: QueryResult(columns: ["count"], rows: [[cell]])).map { $0 as Any } ?? NSNull())
            })
    }
}
