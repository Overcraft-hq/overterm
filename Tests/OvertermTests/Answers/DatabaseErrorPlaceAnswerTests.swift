import XCTest

@testable import OvertermDatabase

/// Where a statement failed, as each engine says it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseErrorPlaceAnswerTests: XCTestCase {
    private func range(_ range: NSRange?) -> Any { range.map { [$0.location, $0.length] as Any } ?? NSNull() }

    func testEachEnginesWords() {
        let sqls = [
            "SELECT 'ığ👍', nope FROM t", "SELECT 1,\r\n\r\n  nope", "SELECT * FROM \n", "SELECT (1", "  \n", #"SELECT * FROM "no such" WHERE 1"#,
            "SELECT 'it''s é👍',\n  id\nFORM orders WHERE note = 'x'", "SELECT 1\nx y, x y, z", "SELECT 'é', 1 FORM t", "SELECT '👍é',\n\tnope\nFROM t",
            "SELECT id,\n  nope\nFROM orders", "", "x", "'unclosed\nnext", "SELECT `a b` FROM t",
        ]
        let postgres = [nil, "", "0", "-3", "x", "1", "8", "9", "15", "16", "20", "99"]
        let sqlite: [(Int, String)] = [
            (-1, "incomplete input"), (0, "x"), (7, "no such column: nope"), (9, "x"), (15, "near \"FORM\": syntax error"),
            (7, "no such column: elsewhere"), (100, "x"),
        ]
        let mysql =
            ["orders WHERE note = 'x'", "", "x y", "other", "FORM orders"].flatMap { near in
                [1, 2, 3, 9].map {
                    "You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near '\(near)' at line \($0)"
                }
            } + ["Unknown column 'nope' in 'field list'"]
        let clickhouse = [
            "Syntax error: failed at position 16 ('FORM') (line 1, col 16): FORM t.", "Syntax error: failed at position 16: FORM t.",
            "Syntax error: failed at position 16 ('WHERE')", "Syntax error: failed at position 9 (end of query): .", "failed at position 3 (''')",
            "Unknown expression identifier `nope`",
        ]
        let bigquery = [
            "Unrecognized name: nope at [2:9]", "Syntax error: Unexpected string at [1:8]", "Unrecognized name: nope at [2:3]", "x at [7:1]",
            "Invalid view v: x at [1:8]", "x at [1:1].", "x at [0:1]",
        ]
        let duckdb = [
            "Binder Error: Referenced column \"nope\" not found\n\nLINE 2:   nope\n          ^", "Parser Error: syntax error at or near \"FORM\"\n\nLINE 1: SELECT * FORM orders\n                 ^",
            "LINE 2:   'é👍', nope\n                ^", "LINE 1: ...x ...\n        ^", "Catalog Error: no such table", "LINE 9: x\n        ^",
            "LINE 1: SELECT\t1\n               ^",
        ]
        var cases: [SharedAnswers.Case] = []
        for sql in sqls {
            let answer: [String: Any] = [
                "postgres": postgres.map { range(SQLErrorPlace.postgres(position: $0, in: sql)) },
                "sqlite": sqlite.map { range(SQLErrorPlace.sqlite(offset: $0.0, message: $0.1, in: sql)) },
                "mysql": mysql.map { range(SQLErrorPlace.mysql(message: $0, in: sql)) },
                "clickhouse": clickhouse.map { range(SQLErrorPlace.clickhouse(message: $0, in: sql)) },
                "bigquery": bigquery.map { range(SQLErrorPlace.bigquery(message: $0, in: sql)) },
                "duckdb": duckdb.map { range(SQLErrorPlace.duckdb(message: $0, in: sql)) },
                "token": (0...((sql as NSString).length + 1)).map { range(SQLErrorPlace.token(at: $0, in: sql)) },
            ]
            cases.append(
                SharedAnswers.Case(
                    [
                        "sql": sql, "postgres": postgres.map { $0.map { $0 as Any } ?? NSNull() }, "sqlite": sqlite.map { [$0.0, $0.1] },
                        "mysql": mysql, "clickhouse": clickhouse, "bigquery": bigquery, "duckdb": duckdb,
                    ], answer))
        }
        SharedAnswers.check("database", "error-place", cases)
    }
}
