import XCTest

@testable import OvertermDatabase

/// Format Statement, a table's statements written out, and a console's
/// transaction, for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseFormatAnswerTests: XCTestCase {
    static let kinds: [(String, DatabaseKind)] = [
        ("postgres", .postgres), ("mysql", .mysql), ("sqlite", .sqlite), ("clickhouse", .clickhouse), ("oracle", .oracle), ("redis", .redis),
    ]

    func testAStatementLaidOut() {
        let statements =
            DatabaseSQLAnswerTests.statements + [
                "select a, b, count(*) from orders o left join users u on u.id = o.user_id and u.active where o.total > 10 and o.at between '2024-01-01' and '2024-02-01' group by a, b order by 3 desc limit 10;",
                "SELECT * FROM t WHERE id IN (SELECT user_id FROM orders WHERE total > 100) AND x::int = :value", "insert into t (a, b) values (1, 'two')",
                "select 'a\\'b' # c\nfrom t", "select 'open", "select 1 /* open", "GET /_search", "   ",
                "with x as (select 1) select * from x union all select 2", "update t set a = 1, b = 2 where c = 3 returning *", "delete from t where a is distinct from b",
                "select percentile_cont(0.5) within group (order by x) from t", "select a -- note\nfrom t -- other\nwhere a = 1 and b = 2",
                "select e'it\\'s', E'x', $$a;b$$, $q$z$q$ from t", "select a->>'k', b#>>'{x}', c <=> d, e::text, f || g from t", "select .5, 1.e3, 1_000, 2e-3x from t",
                "select @v, ?1, $2, :name, a::b::c from t", "SELECT a FROM t CROSS JOIN u NATURAL JOIN v INNER JOIN w ON w.id = t.id",
                "select (select max(x) from (select x from y) z) as m from t", "select * from t window w as (partition by a) qualify row_number() over w = 1",
                "SELECT `a`, \"b\" FROM t", "select\t*\r\nfrom\tt", "select a from t order by a fetch first 5 rows only offset 2",
            ]
        SharedAnswers.check(
            "database", "format",
            statements.map { statement in
                var answer: [String: Any] = [:]
                for (name, kind) in Self.kinds { answer[name] = SQLFormatter.format(statement, kind: kind).map { $0 as Any } ?? NSNull() }
                return SharedAnswers.Case(["statement": statement], answer)
            })
    }

    func testATablesStatements() {
        let tables: [([String], [String])] = [
            (["id", "name", "Odd Name", "2x"], ["id"]), ([], []), (["a", "b"], ["a", "b"]), (["a"], ["nope"]), (["k", "v"], ["k", "v", "w"]),
        ]
        var cases: [SharedAnswers.Case] = []
        for (columns, key) in tables {
            var answer: [String: Any] = [:]
            for statement in SQLTemplates.Statement.allCases {
                answer[statement.rawValue] = SQLTemplates.make(statement, table: "\"s\".\"t\"", columns: columns, key: key, limit: 50) { "\"\($0)\"" }
            }
            cases.append(SharedAnswers.Case(["columns": columns, "key": key], answer))
        }
        SharedAnswers.check("database", "templates", cases)
    }

    func testAConsolesTransaction() {
        let runs: [[String]] = [
            ["BEGIN"], ["begin;", "select 1"], ["START TRANSACTION"], ["START"], ["BEGIN", "COMMIT"], ["BEGIN", "END"], ["BEGIN", "ROLLBACK TO SAVEPOINT a"],
            ["BEGIN", "rollback to a"], ["BEGIN", "ROLLBACK"], ["BEGIN", "abort"], ["BEGIN", "CREATE TABLE t (a int)"], ["SET autocommit = 0", "SELECT 1"],
            ["SELECT 'autocommit'", "SELECT 1"], ["set @@AUTOCOMMIT=1", "COMMIT", "UPDATE t SET a = 1"], ["-- BEGIN", "SELECT 1"], ["/* x */ BEGIN"],
            ["BEGIN;", "LOCK TABLES t WRITE"], ["", "  "], ["COMMIT;"],
        ]
        let kinds: [(String, DatabaseKind)] = [("postgres", .postgres), ("mysql", .mysql), ("mariadb", .mariadb), ("sqlite", .sqlite), ("oracle", .oracle)]
        var cases: [SharedAnswers.Case] = []
        for run in runs {
            for open in [false, true] {
                var answer: [String: Any] = [:]
                for (name, kind) in kinds {
                    let after = SQLTransactions.after(run, from: SQLTransactions.State(open: open), kind: kind)
                    let partial = SQLTransactions.after(ran: Array(run.dropLast()), uncertain: run.last, from: SQLTransactions.State(open: open), kind: kind)
                    answer[name] = [
                        "open": after.open, "autocommit": after.autocommitTouched, "partial-open": partial.open, "partial-autocommit": partial.autocommitTouched,
                    ]
                }
                cases.append(SharedAnswers.Case(["run": run, "open": open], answer))
            }
        }
        SharedAnswers.check("database", "transactions", cases)
    }
}
