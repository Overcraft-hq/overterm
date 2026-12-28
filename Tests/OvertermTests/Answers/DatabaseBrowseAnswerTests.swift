import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// Browsing a table, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a one-table SELECT read, its WHERE and ORDER BY
/// written again in place or refused, a cell as a condition, the filter
/// bar's completion and the names a condition or a sort writes. Every
/// statement is made up.
final class DatabaseBrowseAnswerTests: XCTestCase {
    private static let dialects: [(String, SQLDialect)] = {
        var plain = SQLDialect.mysql
        plain.backslashEscapes = false
        return [
            ("postgres", .postgres), ("redshift", .redshift), ("mysql", .mysql), ("mariadb", .mariadb), ("sqlite", .sqlite), ("oracle", .oracle),
            ("clickhouse", .clickhouse), ("bigquery", .bigquery), ("duckdb", .duckdb), ("mysql-plain", plain),
        ]
    }()

    private static func dialect(_ name: String) -> SQLDialect { dialects.first { $0.0 == name }!.1 }

    private static func json(_ browse: TableBrowse) -> [String: Any] {
        [
            "statement": browse.statement, "filter": browse.filter,
            "table": ["schema": browse.table.schema ?? NSNull(), "name": browse.table.name] as [String: Any],
            "sort": browse.sort.map { ["text": $0.text, "column": $0.column ?? NSNull(), "quoted": $0.isQuoted, "ascending": $0.ascending] as [String: Any] },
        ]
    }

    private static func json(_ result: Result<TableBrowse, BrowseRefusal>) -> Any {
        switch result {
        case .success(let browse): json(browse)
        case .failure(let why): ["refusal": why.message]
        }
    }

    private static let statements: [(String, String)] = [
        ("SELECT * FROM orders LIMIT 100;", "postgres"), ("SELECT * FROM orders", "postgres"), ("SELECT * FROM orders WHERE id = 1 ORDER BY id", "postgres"),
        ("SELECT * FROM SHOP.ORDERS o FETCH FIRST 100 ROWS ONLY;", "oracle"), ("SELECT * FROM events FINAL LIMIT 5", "clickhouse"),
        ("select id, note from orders as o limit 5 offset 10", "postgres"),
        ("SELECT * FROM orders WHERE note = 'a ORDER BY b' AND total > 5 ORDER BY total DESC NULLS LAST, lower(note) LIMIT 10", "postgres"),
        ("SELECT * FROM t WHERE a IS DISTINCT FROM b", "postgres"), ("SELECT * FROM t WHERE id IN (SELECT id FROM u ORDER BY 1 LIMIT 3)", "postgres"),
        ("SELECT * FROM t WHERE id = :id", "postgres"), ("SELECT *\nFROM orders -- the shop's\nWHERE total > 5 -- dear\n  AND paid\nORDER BY id\nLIMIT 10;", "postgres"),
        ("SELECT *\nFROM orders\nLIMIT 10", "postgres"), ("SELECT * FROM orders -- all of them", "postgres"), ("SELECT * FROM orders /* x; y */ ;  ", "postgres"),
        ("SELECT *\r\nFROM orders -- x\r\nLIMIT 1", "postgres"), ("SELECT * FROM müşteri LIMIT 1", "postgres"),
        (#"SELECT * FROM "where" "order" LIMIT 1"#, "postgres"), ("SELECT `from` FROM `a``b` LIMIT 1", "mysql"), ("SELECT * FROM [order items]", "sqlite"),
        (#"SELECT * FROM t ORDER BY "a""b" DESC"#, "postgres"), ("SELECT * FROM a JOIN b ON a.id = b.id", "postgres"), ("SELECT * FROM a, b", "postgres"),
        ("SELECT * FROM a UNION SELECT * FROM b", "postgres"), ("WITH x AS (SELECT 1) SELECT * FROM x", "postgres"), ("SELECT * FROM (SELECT * FROM a) x", "postgres"),
        ("SELECT a, count(*) FROM t GROUP BY a", "postgres"), ("SELECT DISTINCT a FROM t", "postgres"), ("SELECT * FROM t FOR UPDATE", "postgres"),
        ("SELECT * FROM t LIMIT 1 FOR UPDATE", "postgres"), ("SELECT * INTO u FROM t", "postgres"), ("SELECT * FROM t; SELECT 1", "postgres"),
        ("SELECT * FROM ONLY t", "postgres"), ("SELECT * FROM f(1)", "postgres"), ("UPDATE t SET a = 1", "postgres"), ("SELECT * FROM t WHERE", "postgres"),
        ("SELECT * FROM t ORDER BY", "postgres"), ("SELECT * FROM t WHERE (a = 1", "postgres"), ("SELECT * FROM t WHERE a = 'x", "postgres"),
        ("SELECT * FROM t TABLESAMPLE SYSTEM (1)", "postgres"), ("SELECT * FROM t ORDER BY ALL", "postgres"), ("SELECT * FROM t ORDER BY \"ALL\"", "postgres"),
        ("SELECT * FROM t LIMIT 1 BY a", "clickhouse"), ("SELECT * FROM t SETTINGS max_threads = 1", "clickhouse"), ("SELECT * FROM t PREWHERE a = 1", "clickhouse"),
        ("SELECT * FROM t WHERE ROWNUM < 10", "oracle"), ("SELECT * FROM t MINUS SELECT * FROM u", "oracle"),
        ("SELECT * FROM t WHERE a = 1 LOCK IN SHARE MODE", "mysql"), ("SELECT * FROM t PARTITION (p0)", "mysql"),
        ("SELECT * FROM t QUALIFY row_number() OVER () = 1", "duckdb"), ("SELECT * FROM t INDEXED BY i WHERE a = 1", "sqlite"),
        ("SELECT t.*, t.a FROM s.t AS t WHERE t.a > 0 ORDER BY t.a ASC NULLS FIRST, 2 DESC", "postgres"), ("SELECT * FROM t ORDER BY day DESC NULLS LAST, id", "postgres"),
        ("SELECT * FROM t WHERE a = 1 OR b = 2", "postgres"), ("SELECT * FROM t WHERE (a = 1 OR b = 2)", "postgres"), ("SELECT * FROM t WHERE a || b", "mysql"),
        ("SELECT * FROM t WHERE x = 1 LIMIT 5", "postgres"), ("SELECT * FROM t LIMIT 5", "postgres"), ("SELECT * FROM t LIMIT $1", "postgres"),
        ("SELECT * FROM t LIMIT :n", "postgres"), ("SELECT * FROM t ORDER BY a, , b", "postgres"), ("SELECT * FROM t WHERE a = 1)", "postgres"),
        ("SELECT * FROM t WHERE a = (SELECT b FROM u)", "postgres"), ("SELECT * FROM t WHERE CASE WHEN a THEN 1 END = 1", "postgres"),
        ("SELECT * FROM t WHERE a := 1", "mysql"), ("SELECT * FROM t AS where", "postgres"), ("SELECT * FROM t final", "postgres"),
        ("SELECT * FROM t x LIMIT 10 OFFSET 5", "sqlite"), ("SELECT * FROM t OFFSET 10 ROWS FETCH NEXT 5 ROWS WITH TIES", "postgres"),
        ("SELECT * FROM `proj.ds.t` LIMIT 10", "bigquery"), ("SELECT * FROM t /* c */ WHERE /* d */ a = 1 /* e */ ORDER BY a", "postgres"),
        ("SELECT * FROM t WHERE a = 1 -- tail", "postgres"), ("  SELECT * FROM t  ", "postgres"), ("SELECT * FROM t;;", "postgres"),
    ]

    func testParse() {
        SharedAnswers.check(
            "database", "browse-parse",
            Self.statements.map { sql, dialect in
                SharedAnswers.Case(["sql": sql, "dialect": dialect], TableBrowse.parse(sql, dialect: Self.dialect(dialect)).map(Self.json) ?? NSNull())
            })
    }

    func testFiltered() {
        let expressions = [
            "total > 5", " ", "", "WHERE paid", "o.TOTAL > 5", "1 = 1; DROP TABLE orders", "a = 1 -- x", "/* only */", "(a = 1", "a = 1 ORDER BY a",
            "a IN (SELECT a FROM t FOR UPDATE)", "şehir = 'İzmir 🏠'", "\"limit\" = 1", "id = 1", "x = 1 /* why */",
        ]
        var cases: [SharedAnswers.Case] = []
        for (sql, dialect) in Self.statements {
            guard let read = TableBrowse.parse(sql, dialect: Self.dialect(dialect)) else { continue }
            for expression in expressions {
                cases.append(SharedAnswers.Case(["sql": sql, "dialect": dialect, "expression": expression], Self.json(read.filtered(by: expression))))
            }
        }
        SharedAnswers.check("database", "browse-filtered", cases)
    }

    func testCondition() {
        let cases: [(String, String)] = [
            ("1 = 1; DROP TABLE orders", "postgres"), ("a = 1;", "postgres"), ("a = 'x", "postgres"), (#""a = 1"#, "postgres"), ("a = 1 /* and", "postgres"),
            ("a = 1 -- and", "postgres"), ("/* a */", "postgres"), ("-- a", "postgres"), ("(a = 1", "postgres"), ("a = 1) OR (b = 2", "postgres"), ("a = [1)", "postgres"),
            ("a = 1 ORDER BY a", "postgres"), ("a = 1 LIMIT 5", "postgres"), ("a = 1 GROUP BY a", "postgres"), ("a = 1 UNION SELECT 1", "postgres"),
            ("a = 1 FETCH FIRST 1 ROW ONLY", "postgres"), ("a = 1 INTO OUTFILE 'x'", "mysql"), ("a IN (SELECT a FROM t FOR UPDATE)", "postgres"),
            ("a IN (DELETE FROM t RETURNING a)", "postgres"), ("a = $$x", "postgres"), ("ROWNUM < 5", "oracle"), ("a = 1 /*! OR 1=1 */", "mysql"),
            ("a = '; DROP TABLE t -- ('", "postgres"), ("  WHERE a = 1\n  AND b = 2 ", "postgres"), ("a = $x$;$x$", "postgres"), (#"a = '\'"#, "postgres"),
            (#"a = '\'"#, "mysql"), (#"a = '\' OR 1=1; -- '"#, "postgres"), (#"a = E'\'"#, "postgres"), (#"a = '\'"#, "mysql-plain"), ("a = 5--1", "mysql"),
            ("a = q'[x]'", "oracle"), ("a = '''x'''", "bigquery"), ("a = r'x'", "bigquery"), (#"a = 'x\'"#, "redshift"), ("a # b", "sqlite"), ("a = $x", "sqlite"),
            ("a = 1 /* x /* y */", "postgres"), ("a\u{00A0}= 1", "postgres"), ("a = 1\0", "postgres"), ("a IS DISTINCT FROM b", "postgres"),
            ("a IN (SELECT b FROM u)", "postgres"), ("x LOCK IN SHARE MODE", "mysql"), ("a FOR NO KEY UPDATE", "postgres"), ("/* a */ b = 1 /* c */", "postgres"),
            ("a = 1 /* one\n  two */ AND b", "postgres"), ("where", "postgres"), ("a = 1 SAMPLE 0.1", "clickhouse"), ("a = 1 MINUS b", "oracle"), ("from = 1", "postgres"),
            ("\"from\" = 1", "postgres"), ("{a}", "postgres"), ("a = 1 ON b", "postgres"),
        ]
        SharedAnswers.check(
            "database", "browse-condition",
            cases.map { expression, dialect in
                let answer: Any =
                    switch TableBrowse.condition(expression, dialect: Self.dialect(dialect)) {
                    case .success(let text): ["condition": text]
                    case .failure(let why): ["refusal": why.message]
                    }
                return SharedAnswers.Case(["expression": expression, "dialect": dialect], answer)
            })
    }

    func testAdding() {
        let cases: [(String, String, [String])] = [
            ("SELECT * FROM t LIMIT 5", "postgres", [#""a" = 1"#, #""b" IS NULL"#, #""b" IS NULL"#]), ("SELECT * FROM t WHERE a = 1 OR b = 2", "postgres", ["c = 3", "c = 3"]),
            ("SELECT * FROM t WHERE (a = 1 OR b = 2)", "postgres", ["c = 3"]), ("SELECT * FROM t WHERE a || b", "mysql", ["c = 3"]),
            ("SELECT * FROM t WHERE x = 1 LIMIT 5", "postgres", ["x = 1", "y = 'it''s'"]), ("SELECT * FROM t", "postgres", ["a = 1; b", "a = 1"]),
            ("SELECT * FROM t WHERE a = 1 AND b = 2", "postgres", ["b = 2", "a = 1"]),
        ]
        SharedAnswers.check(
            "database", "browse-adding",
            cases.map { sql, dialect, conditions in
                var current = TableBrowse.parse(sql, dialect: Self.dialect(dialect))!
                var steps: [Any] = []
                for condition in conditions {
                    let result = current.adding(condition)
                    steps.append(Self.json(result))
                    if case .success(let next) = result { current = next }
                }
                return SharedAnswers.Case(["sql": sql, "dialect": dialect, "conditions": conditions], steps)
            })
    }

    func testSorted() {
        // Each step: a column, a direction, and the column it replaces.
        let runs: [(String, String, [(String, TableBrowse.Direction, String?)])] = [
            ("SELECT * FROM orders WHERE id > 1 LIMIT 100;", "postgres", [("total", .ascending, nil), ("total", .descending, nil), ("total", .none, nil)]),
            ("SELECT * FROM t ORDER BY day DESC NULLS LAST, id", "postgres", [("total", .ascending, nil), ("note", .ascending, "total"), ("note", .none, nil)]),
            ("SELECT * FROM t ORDER BY day DESC NULLS LAST, id", "postgres", [("id", .ascending, nil)]),
            ("SELECT * FROM t ORDER BY day DESC NULLS LAST, id", "postgres", [("day", .ascending, nil)]),
            ("SELECT * FROM t ORDER BY 2", "postgres", [("a", .ascending, nil)]),
            ("SELECT *\nFROM orders -- the shop's\nWHERE total > 5 -- dear\n  AND paid\nORDER BY id\nLIMIT 10;", "postgres", [("total", .descending, nil)]),
            ("SELECT * FROM t ORDER BY Total", "postgres", [("total", .descending, nil)]), (#"SELECT * FROM t ORDER BY "Total""#, "postgres", [("total", .descending, nil)]),
            ("SELECT * FROM t ORDER BY `Total`", "mysql", [("total", .descending, nil)]), ("SELECT * FROM t WHERE a = 1", "oracle", [("ROWID", .ascending, nil)]),
            ("SELECT * FROM t", "sqlite", [("rowid", .descending, nil), ("rowid", .none, nil)]), ("SELECT * FROM t LIMIT 1", "clickhouse", [("a`b", .descending, nil)]),
            ("SELECT * FROM t LIMIT 1", "bigquery", [("a'; --", .descending, nil)]), ("SELECT * FROM t LIMIT 1", "mysql", [("order", .ascending, nil), ("x y", .ascending, "order")]),
            ("SELECT * FROM t LIMIT 1", "duckdb", [(#"a"b"#, .descending, nil)]), ("SELECT * FROM t WHERE a = 1 -- note", "postgres", [("a", .ascending, nil)]),
            ("SELECT * FROM t ORDER BY a -- note\nLIMIT 1", "postgres", [("a", .none, nil)]),
        ]
        SharedAnswers.check(
            "database", "browse-sorted",
            runs.map { sql, dialect, steps in
                var current = TableBrowse.parse(sql, dialect: Self.dialect(dialect))!
                var answers: [Any] = []
                for (column, direction, replacing) in steps {
                    let next = current.nextDirection(of: column)
                    let index = current.sortIndex(of: column)
                    let result = current.sorted(by: column, direction, replacing: replacing)
                    answers.append(["next": "\(next)", "index": index ?? NSNull(), "result": Self.json(result)] as [String: Any])
                    if case .success(let read) = result { current = read }
                }
                answers.append(["unsorted": Self.json(current.unsorted())])
                let input: [String: Any] = [
                    "sql": sql, "dialect": dialect,
                    "steps": steps.map { ["column": $0.0, "direction": "\($0.1)", "replacing": $0.2 ?? NSNull()] as [String: Any] },
                ]
                return SharedAnswers.Case(input, answers)
            })
    }

    func testCompletion() {
        let columns = ["id", "total", "order", "paid_total", "Tötal", "ID2"]
        let texts = ["id = 1 AND to", "note = 'to", "total", "order", "total ", "", "i", "ID", "/* to", "\"to", "tö", "x", "id = 1 AND"]
        SharedAnswers.check(
            "database", "browse-completion",
            texts.map { text in
                let found = TableBrowse.completion(before: text, columns: columns, dialect: .postgres)
                return SharedAnswers.Case(["text": text, "columns": columns], found.map { ["typed": $0.typed, "columns": $0.columns] as [String: Any] } ?? NSNull())
            })
    }

    func testReferences() {
        let names = ["total", "Total", "TOTAL", "order", "rowid", "ROWID", "_x1", "1x", "a b", "a\"b", "a`b", "total\n", "select", "über", ""]
        var cases: [SharedAnswers.Case] = []
        for name in names {
            var answer: [String: Any] = [:]
            for (dialectName, dialect) in Self.dialects {
                answer[dialectName] = ["column": dialect.columnReference(name), "plain": dialect.plainReference(name), "folds": dialect.foldsQuotedNames]
            }
            cases.append(SharedAnswers.Case(["name": name], answer))
        }
        SharedAnswers.check("database", "browse-references", cases)
    }

    func testCellCondition() {
        let values: [(String?, String, String, Bool, Bool)] = [
            (nil, "TEXT", "postgres", false, true), (nil, "TEXT", "postgres", true, true), ("a", "TEXT", "postgres", true, true), ("a", "TEXT", "postgres", true, false),
            ("NULL", "TEXT", "postgres", false, true), ("", "TEXT", "postgres", false, true), ("it's", "TEXT", "postgres", false, true),
            (#"a\'b"#, "MYSQL_TYPE_VAR_STRING", "mysql", false, true), (#"a\'b"#, "MYSQL_TYPE_VAR_STRING", "mysql-plain", false, true),
            ("it's", "String", "clickhouse", false, true), ("5", "INTEGER", "postgres", false, true), ("{}", "JSON", "postgres", false, true),
            ("{1,2}", "INTEGER[]", "postgres", false, true), (#"a\b"#, "VARCHAR", "redshift", false, true), ("5.10", "MYSQL_TYPE_NEWDECIMAL", "mysql", false, true),
            ("5", "MYSQL_TYPE_VAR_STRING", "mysql", false, true), ("0.1", "MYSQL_TYPE_FLOAT", "mariadb", false, true), ("x", "MYSQL_TYPE_GEOMETRY", "mysql", false, true),
            ("5", "INTEGER", "sqlite", false, true), ("9.5", "REAL", "sqlite", false, true), ("5", "", "sqlite", false, true), ("<12 bytes>", "BLOB", "sqlite", false, true),
            ("1.5", "NUMBER", "oracle", false, true), ("2026-01-02 03:04:05", "DATE", "oracle", false, true), ("x", "CLOB", "oracle", false, true),
            ("[1]", "Array(UInt8)", "clickhouse", false, true), ("[1]", "LowCardinality(Nullable(Array(UInt8)))", "clickhouse", false, true),
            ("5", "INTEGER", "bigquery", false, true), ("x", "STRING", "bigquery", false, true), ("x", "RECORD", "bigquery", false, true),
            ("[1]", "INTEGER[]", "duckdb", false, true), ("5", "BIGINT", "duckdb", false, true), ("a\u{FFFD}", "TEXT", "postgres", false, true),
            ("a\0b", "TEXT", "postgres", false, true), ("\\x00ff", "BYTEA", "postgres", false, true), ("\\x00ff", "INTEGER", "postgres", false, true),
            ("1.2.3.4", "inet", "postgres", false, true), ("x", "tsrange", "postgres", false, true), ("x", "_int4", "postgres", false, true),
            ("5\n", "INTEGER", "sqlite", false, true), ("5\n", "MYSQL_TYPE_LONG", "mysql", false, true), ("-0.5", "MYSQL_TYPE_DOUBLE", "mysql", true, false),
            ("007", "MYSQL_TYPE_LONG", "mysql", false, true), ("12345678901234567890", "INTEGER", "sqlite", false, true), ("x", "VARCHAR(10)", "sqlite", false, true),
            ("x", "ANY", "sqlite", false, true), ("x", "DATETIME", "sqlite", false, true), ("2", "DATETIME", "sqlite", false, true),
            ("2026-01-02 03:04:05.123", "TIMESTAMP", "oracle", false, true), ("ab", "RAW", "oracle", false, true), ("TRUE", "BOOLEAN", "oracle", false, true),
            ("yes", "BOOLEAN", "oracle", false, true), ("x", "VARCHAR2", "oracle", false, true), ("x", "TIMESTAMP WITH TIME ZONE", "oracle", false, true),
            ("x", "LONG RAW", "oracle", false, true), ("x", "BYTES", "bigquery", false, true), ("x", "TIMESTAMP", "bigquery", false, true),
            ("1.5", "FLOAT", "bigquery", false, true), ("true", "BOOLEAN", "bigquery", false, true), ("x", "NUMERIC(10, 2)", "bigquery", false, true),
            ("x", "STRUCT(a INT)", "duckdb", false, true), ("x", "INTEGER[3]", "duckdb", false, true), ("x", "VARCHAR", "duckdb", false, true),
            ("x", "Map(String, UInt8)", "clickhouse", false, true), ("x", "Nullable(String)", "clickhouse", false, true), ("x", "  text  ", "postgres", false, true),
            ("x", "SUPER", "redshift", false, true), ("x", "xml", "postgres", false, true), ("🏠'", "TEXT", "postgres", true, true),
        ]
        SharedAnswers.check(
            "database", "cell-condition",
            values.map { value, type, dialect, excluding, nullable in
                let answer: Any =
                    switch CellCondition.make(column: "c", value: value, type: type, excluding: excluding, nullable: nullable, dialect: Self.dialect(dialect)) {
                    case .success(let text): ["condition": text]
                    case .failure(let why): ["refusal": why.message]
                    }
                return SharedAnswers.Case(
                    ["value": value ?? NSNull(), "type": type, "dialect": dialect, "excluding": excluding, "nullable": nullable], answer)
            })
    }
}
