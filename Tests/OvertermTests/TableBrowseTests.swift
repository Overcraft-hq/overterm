import XCTest

@testable import OvertermDatabase

/// A one-table statement's WHERE and ORDER BY written again in place — or
/// refused where it can't be done safely.
final class TableBrowseTests: XCTestCase {
    private let all: [SQLDialect] = [.postgres, .redshift, .mysql, .mariadb, .sqlite, .oracle, .clickhouse, .bigquery, .duckdb]

    private func browse(_ sql: String, _ dialect: SQLDialect = .postgres, file: StaticString = #filePath, line: UInt = #line) throws -> TableBrowse {
        try XCTUnwrap(TableBrowse.parse(sql, dialect: dialect), sql, file: file, line: line)
    }

    private func filtered(_ sql: String, _ expression: String, _ dialect: SQLDialect = .postgres) throws -> String {
        try browse(sql, dialect).filtered(by: expression).get().statement
    }

    private func refusal(_ expression: String, _ dialect: SQLDialect = .postgres) -> BrowseRefusal? {
        if case .failure(let why) = TableBrowse.condition(expression, dialect: dialect) { return why }
        return nil
    }

    // MARK: The filter

    func testAFilterGoesWhereTheEngineWantsIt() throws {
        for dialect in all {
            XCTAssertEqual(try filtered("SELECT * FROM orders LIMIT 100;", "total > 5", dialect), "SELECT * FROM orders WHERE total > 5 LIMIT 100;", "\(dialect.engine)")
            XCTAssertEqual(try filtered("SELECT * FROM orders", "total > 5", dialect), "SELECT * FROM orders WHERE total > 5", "\(dialect.engine)")
            XCTAssertEqual(
                try filtered("SELECT * FROM orders WHERE id = 1 ORDER BY id", "total > 5", dialect), "SELECT * FROM orders WHERE total > 5 ORDER BY id", "\(dialect.engine)")
            XCTAssertEqual(try filtered("SELECT * FROM orders WHERE id = 1 ORDER BY id", " ", dialect), "SELECT * FROM orders ORDER BY id", "\(dialect.engine)")
        }
        XCTAssertEqual(
            try filtered("SELECT * FROM SHOP.ORDERS o FETCH FIRST 100 ROWS ONLY;", "o.TOTAL > 5", .oracle),
            "SELECT * FROM SHOP.ORDERS o WHERE o.TOTAL > 5 FETCH FIRST 100 ROWS ONLY;")
        XCTAssertEqual(try filtered("SELECT * FROM events FINAL LIMIT 5", "id = 1", .clickhouse), "SELECT * FROM events FINAL WHERE id = 1 LIMIT 5")
        XCTAssertEqual(try filtered("select id, note from orders as o limit 5 offset 10", "o.id = 1"), "select id, note from orders as o WHERE o.id = 1 limit 5 offset 10")
    }

    func testTheirOwnClausesAreReadAndKept() throws {
        let sql = "SELECT * FROM orders WHERE note = 'a ORDER BY b' AND total > 5 ORDER BY total DESC NULLS LAST, lower(note) LIMIT 10"
        let read = try browse(sql)
        XCTAssertEqual(read.filter, "note = 'a ORDER BY b' AND total > 5", "a keyword in a string is text")
        XCTAssertEqual(read.sort.map(\.text), ["total DESC NULLS LAST", "lower(note)"])
        XCTAssertEqual(read.sort.map(\.column), ["total", nil])
        XCTAssertEqual(try read.filtered(by: read.filter).get().statement, sql, "the same filter changes nothing")
        XCTAssertEqual(try browse("SELECT * FROM t WHERE a IS DISTINCT FROM b").filter, "a IS DISTINCT FROM b")
        XCTAssertEqual(try browse("SELECT * FROM t WHERE id IN (SELECT id FROM u ORDER BY 1 LIMIT 3)").filter, "id IN (SELECT id FROM u ORDER BY 1 LIMIT 3)")
        XCTAssertEqual(try browse("SELECT * FROM t WHERE id = :id").filter, "id = :id")
    }

    func testAStatementOverLinesStaysOverLines() throws {
        let sql = "SELECT *\nFROM orders -- the shop's\nWHERE total > 5 -- dear\n  AND paid\nORDER BY id\nLIMIT 10;"
        let read = try browse(sql)
        XCTAssertEqual(read.filter, "total > 5 /* dear */ AND paid", "one line, its comment closed")
        XCTAssertEqual(try read.sorted(by: "total", .descending).get().statement, sql.replacingOccurrences(of: "ORDER BY id", with: "ORDER BY \"total\" DESC, id"))
        XCTAssertEqual(try read.filtered(by: "").get().statement, "SELECT *\nFROM orders -- the shop's\nORDER BY id\nLIMIT 10;", "the comment doesn't swallow the next clause")
        XCTAssertEqual(try browse("SELECT *\nFROM orders\nLIMIT 10").filtered(by: "paid").get().statement, "SELECT *\nFROM orders\nWHERE paid\nLIMIT 10")
        XCTAssertEqual(try filtered("SELECT * FROM orders -- all of them", "paid"), "SELECT * FROM orders WHERE paid -- all of them", "before the comment, not in it")
        XCTAssertEqual(try filtered("SELECT * FROM orders /* x; y */ ;  ", "paid"), "SELECT * FROM orders WHERE paid /* x; y */ ;  ")
        XCTAssertEqual(try filtered("SELECT *\r\nFROM orders -- x\r\nLIMIT 1", "paid"), "SELECT *\r\nFROM orders\nWHERE paid -- x\r\nLIMIT 1")
        XCTAssertEqual(try filtered("SELECT * FROM müşteri LIMIT 1", "şehir = 'İzmir 🏠'"), "SELECT * FROM müşteri WHERE şehir = 'İzmir 🏠' LIMIT 1")
    }

    func testQuotedNames() throws {
        XCTAssertEqual(try filtered(#"SELECT * FROM "where" "order" LIMIT 1"#, #""limit" = 1"#), #"SELECT * FROM "where" "order" WHERE "limit" = 1 LIMIT 1"#)
        XCTAssertEqual(try filtered("SELECT `from` FROM `a``b` LIMIT 1", "`x` = 1", .mysql), "SELECT `from` FROM `a``b` WHERE `x` = 1 LIMIT 1")
        XCTAssertEqual(try filtered("SELECT * FROM [order items]", "[a b] = 1", .sqlite), "SELECT * FROM [order items] WHERE [a b] = 1")
        XCTAssertEqual(try browse(#"SELECT * FROM t ORDER BY "a""b" DESC"#).sort.first?.column, #"a"b"#)
    }

    func testNoBarOverWhatIsntOneTables() {
        for sql in [
            "SELECT * FROM a JOIN b ON a.id = b.id", "SELECT * FROM a, b", "SELECT * FROM a UNION SELECT * FROM b", "WITH x AS (SELECT 1) SELECT * FROM x",
            "SELECT * FROM (SELECT * FROM a) x", "SELECT a, count(*) FROM t GROUP BY a", "SELECT a FROM t GROUP BY a", "SELECT * FROM t HAVING a > 1",
            "SELECT DISTINCT a FROM t", "SELECT id, row_number() OVER (ORDER BY id) FROM t", "SELECT * FROM t WINDOW w AS (ORDER BY id)", "SELECT * FROM t FOR UPDATE",
            "SELECT * FROM t WHERE a = 1 FOR UPDATE", "SELECT * FROM t ORDER BY a FOR SHARE", "SELECT * FROM t LIMIT 1 FOR UPDATE", "SELECT * INTO u FROM t",
            "SELECT * FROM t WHERE a = 1 EXCEPT SELECT * FROM u", "SELECT * FROM t; SELECT 1", "SELECT * FROM ONLY t", "SELECT * FROM f(1)", "UPDATE t SET a = 1",
            "SELECT * FROM t WHERE", "SELECT * FROM t ORDER BY", "SELECT * FROM t WHERE (a = 1", "SELECT * FROM t WHERE a = 'x", "SELECT * FROM t TABLESAMPLE SYSTEM (1)",
            "SELECT * FROM t ORDER BY ALL",
        ] {
            XCTAssertNil(TableBrowse.parse(sql, dialect: .postgres), sql)
        }
        for sql in [
            "SELECT * FROM t LIMIT 1 BY a", "SELECT * FROM t SETTINGS max_threads = 1", "SELECT * FROM t WHERE a = 1 FORMAT JSON", "SELECT * FROM t PREWHERE a = 1",
        ] {
            XCTAssertNil(TableBrowse.parse(sql, dialect: .clickhouse), sql)
        }
        XCTAssertNil(TableBrowse.parse("SELECT * FROM t WHERE ROWNUM < 10", dialect: .oracle), "ROWNUM is counted before a sort")
        XCTAssertNil(TableBrowse.parse("SELECT * FROM t MINUS SELECT * FROM u", dialect: .oracle))
        XCTAssertNil(TableBrowse.parse("SELECT * FROM t WHERE a = 1 LOCK IN SHARE MODE", dialect: .mysql))
        XCTAssertNil(TableBrowse.parse("SELECT * FROM t PARTITION (p0)", dialect: .mysql))
        XCTAssertNil(TableBrowse.parse("SELECT * FROM t QUALIFY row_number() OVER () = 1", dialect: .duckdb))
        XCTAssertNil(TableBrowse.parse("SELECT * FROM t INDEXED BY i WHERE a = 1", dialect: .sqlite))
    }

    // MARK: Only a condition

    func testMoreThanAConditionIsRefused() {
        XCTAssertEqual(refusal("1 = 1; DROP TABLE orders"), .semicolon)
        XCTAssertEqual(refusal("a = 1;"), .semicolon)
        XCTAssertEqual(refusal("a = 'x"), .scan(.openString))
        XCTAssertEqual(refusal(#""a = 1"#), .scan(.openName))
        XCTAssertEqual(refusal("a = 1 /* and"), .scan(.openComment))
        XCTAssertEqual(refusal("a = 1 -- and"), .lineComment)
        XCTAssertEqual(refusal("/* a */"), .onlyAComment)
        XCTAssertEqual(refusal("(a = 1"), .parenthesis)
        XCTAssertEqual(refusal("a = 1) OR (b = 2"), .parenthesis)
        XCTAssertEqual(refusal("a = [1)"), .parenthesis)
        for word in ["ORDER BY a", "LIMIT 5", "GROUP BY a", "UNION SELECT 1", "FETCH FIRST 1 ROW ONLY", "INTO OUTFILE 'x'"] {
            guard case .clause = refusal("a = 1 " + word) else { return XCTFail(word) }
        }
        XCTAssertEqual(refusal("a IN (SELECT a FROM t FOR UPDATE)"), .locks)
        XCTAssertEqual(refusal("a IN (DELETE FROM t RETURNING a)"), .writes)
        XCTAssertEqual(refusal("a = $$x"), .scan(.openString))
        XCTAssertEqual(refusal("ROWNUM < 5", .oracle), .rownum)
        XCTAssertEqual(refusal("a = 1 /*! OR 1=1 */", .mysql), .scan(.versionedComment))
        for why in [BrowseRefusal.semicolon, .scan(.openString), .clause("order"), .scan(.ambiguous("$"))] { XCTAssertFalse(why.message.isEmpty) }
    }

    func testAStringHoldingAnythingIsAString() throws {
        XCTAssertEqual(try TableBrowse.condition("a = '; DROP TABLE t -- ('", dialect: .postgres).get(), "a = '; DROP TABLE t -- ('")
        XCTAssertEqual(try TableBrowse.condition("  WHERE a = 1\n  AND b = 2 ", dialect: .postgres).get(), "a = 1 AND b = 2")
        XCTAssertEqual(try TableBrowse.condition("a = $x$;$x$", dialect: .postgres).get(), "a = $x$;$x$")
        // The same text, read two ways: after a backslash the quote is still open in MySQL, closed in PostgreSQL.
        XCTAssertNil(refusal(#"a = '\'"#, .postgres))
        XCTAssertEqual(refusal(#"a = '\'"#, .mysql), .scan(.openString))
        XCTAssertEqual(refusal(#"a = '\' OR 1=1; -- '"#, .postgres), .semicolon)
        XCTAssertEqual(refusal(#"a = E'\'"#, .postgres), .scan(.openString))
        var plain = SQLDialect.mysql
        plain.backslashEscapes = false
        XCTAssertNil(refusal(#"a = '\'"#, plain))
    }

    func testWhatEnginesReadDifferentlyIsRefused() {
        let doubtful: [(String, SQLDialect)] = [
            ("a = 5--1", .mysql), ("a = q'[x]'", .oracle), ("a = '''x'''", .bigquery), ("a = r'x'", .bigquery), (#"a = 'x\'"#, .redshift), ("a # b", .sqlite), ("a = $x", .sqlite),
            ("a = 1 /* x /* y */", .postgres), ("a\u{00A0}= 1", .postgres), ("a = 1\0", .postgres),
        ]
        for (text, dialect) in doubtful {
            guard case .scan(.ambiguous)? = refusal(text, dialect) else {
                XCTFail("\(dialect.engine): \(text)")
                continue
            }
        }
    }

    // MARK: Conditions joined

    func testAConditionJoinsWhatIsThere() throws {
        let one = try browse("SELECT * FROM t LIMIT 5").adding(#""a" = 1"#).get()
        XCTAssertEqual(one.statement, #"SELECT * FROM t WHERE "a" = 1 LIMIT 5"#)
        let two = try one.adding(#""b" IS NULL"#).get()
        XCTAssertEqual(two.filter, #""a" = 1 AND "b" IS NULL"#)
        XCTAssertEqual(try two.adding(#""b" IS NULL"#).get(), two, "asked twice, there once")
        XCTAssertEqual(try browse("SELECT * FROM t WHERE a = 1 OR b = 2").adding("c = 3").get().filter, "(a = 1 OR b = 2) AND c = 3", "an OR keeps its reach")
        XCTAssertEqual(try browse("SELECT * FROM t WHERE (a = 1 OR b = 2)").adding("c = 3").get().filter, "(a = 1 OR b = 2) AND c = 3")
        XCTAssertEqual(try browse("SELECT * FROM t WHERE a || b", .mysql).adding("c = 3").get().filter, "(a || b) AND c = 3")
    }

    // MARK: The sort

    func testAHeaderSortsOnTheServer() throws {
        for dialect in all {
            let name = dialect.identifier("total")
            var read = try browse("SELECT * FROM orders WHERE id > 1 LIMIT 100;", dialect)
            XCTAssertEqual(read.nextDirection(of: "total"), .ascending)
            read = try read.sorted(by: "total", .ascending).get()
            XCTAssertEqual(read.statement, "SELECT * FROM orders WHERE id > 1 ORDER BY \(name) LIMIT 100;", "\(dialect.engine)")
            XCTAssertEqual(read.nextDirection(of: "total"), .descending)
            read = try read.sorted(by: "total", .descending).get()
            XCTAssertEqual(read.statement, "SELECT * FROM orders WHERE id > 1 ORDER BY \(name) DESC LIMIT 100;", "\(dialect.engine)")
            XCTAssertEqual(read.nextDirection(of: "total"), .none)
            read = try read.sorted(by: "total", .none).get()
            XCTAssertEqual(read.statement, "SELECT * FROM orders WHERE id > 1 LIMIT 100;", "\(dialect.engine)")
        }
    }

    func testTheirOrderByStaysAfterIt() throws {
        let read = try browse("SELECT * FROM t ORDER BY day DESC NULLS LAST, id")
        let sorted = try read.sorted(by: "total", .ascending).get()
        XCTAssertEqual(sorted.sort.map(\.text), [#""total""#, "day DESC NULLS LAST", "id"])
        XCTAssertEqual(try sorted.sorted(by: "note", .ascending, replacing: "total").get().sort.map(\.text), [#""note""#, "day DESC NULLS LAST", "id"], "the header's last goes")
        XCTAssertEqual(try sorted.sorted(by: "total", .none).get().statement, read.statement, "and gives theirs back")
        XCTAssertEqual(try read.sorted(by: "id", .ascending).get().sort.map(\.text), ["id", "day DESC NULLS LAST"], "never named twice")
        XCTAssertEqual(try read.sorted(by: "day", .ascending).get().sort.map(\.text), ["day NULLS LAST", "id"], "NULLS LAST kept")
        XCTAssertEqual(try read.unsorted().get().statement, "SELECT * FROM t")
        XCTAssertEqual(try browse("SELECT * FROM t ORDER BY 2").sorted(by: "a", .ascending).get().sort.map(\.text), [#""a""#, "2"])
    }

    func testAColumnNamedAnythingIsAName() throws {
        for dialect in all {
            for name in ["order", #"a"b"#, "a`b", "a'; --", "x y", "a;b"] {
                let read = try browse("SELECT * FROM t LIMIT 1", dialect).sorted(by: name, .descending).get()
                XCTAssertEqual(read.sort.first?.column, name, "\(dialect.engine)")
                XCTAssertTrue(read.statement.hasSuffix(" DESC LIMIT 1"), read.statement)
            }
        }
        XCTAssertEqual(SQLDialect.postgres.plainReference("total"), "total")
        XCTAssertEqual(SQLDialect.postgres.plainReference("Total"), #""Total""#)
        XCTAssertEqual(SQLDialect.mysql.plainReference("order"), "`order`")
        XCTAssertEqual(SQLDialect.oracle.plainReference("total"), #""total""#)
        XCTAssertEqual(SQLDialect.sqlite.columnReference("rowid"), "rowid")
    }

    // MARK: Values

    private func condition(_ value: String?, _ type: String, _ dialect: SQLDialect, excluding: Bool = false, nullable: Bool = true) -> String? {
        try? CellCondition.make(column: "c", value: value, type: type, excluding: excluding, nullable: nullable, dialect: dialect).get()
    }

    func testNull() {
        for dialect in all {
            let name = dialect.identifier("c")
            XCTAssertEqual(condition(nil, "TEXT", dialect), "\(name) IS NULL")
            XCTAssertEqual(condition(nil, "TEXT", dialect, excluding: true), "\(name) IS NOT NULL")
        }
        XCTAssertEqual(condition("a", "TEXT", .postgres, excluding: true), #"("c" <> 'a' OR "c" IS NULL)"#, "rows with no value aren't the excluded one")
        XCTAssertEqual(condition("a", "TEXT", .postgres, excluding: true, nullable: false), #""c" <> 'a'"#)
        XCTAssertEqual(condition("NULL", "TEXT", .postgres), #""c" = 'NULL'"#, "the word isn't the value")
        XCTAssertEqual(condition("", "TEXT", .postgres), #""c" = ''"#)
    }

    func testAValueByEngineAndType() {
        XCTAssertEqual(condition("it's", "TEXT", .postgres), #""c" = 'it''s'"#)
        XCTAssertEqual(condition(#"a\'b"#, "MYSQL_TYPE_VAR_STRING", .mysql), #"`c` = 'a\\''b'"#)
        XCTAssertEqual(condition("it's", "String", .clickhouse), #"`c` = 'it\'s'"#)
        XCTAssertEqual(condition("5", "INTEGER", .postgres), #""c" = '5'"#)
        XCTAssertEqual(condition("{}", "JSON", .postgres), #"CAST("c" AS text) = '{}'"#)
        XCTAssertNil(condition("{1,2}", "INTEGER[]", .postgres))
        XCTAssertNil(condition(#"a\b"#, "VARCHAR", .redshift))
        XCTAssertEqual(condition("5.10", "MYSQL_TYPE_NEWDECIMAL", .mysql), "`c` = 5.10")
        XCTAssertEqual(condition("5", "MYSQL_TYPE_VAR_STRING", .mysql), "`c` = '5'", "text that looks like a number")
        XCTAssertEqual(condition("0.1", "MYSQL_TYPE_FLOAT", .mariadb), "CAST(`c` AS CHAR) = '0.1'")
        XCTAssertNil(condition("x", "MYSQL_TYPE_GEOMETRY", .mysql))
        XCTAssertEqual(condition("5", "INTEGER", .sqlite), #""c" = 5"#)
        XCTAssertEqual(condition("9.5", "REAL", .sqlite), #"CAST("c" AS TEXT) = '9.5'"#)
        XCTAssertEqual(condition("5", "", .sqlite), #"CAST("c" AS TEXT) = '5'"#)
        XCTAssertNil(condition("<12 bytes>", "BLOB", .sqlite))
        XCTAssertEqual(condition("1.5", "NUMBER", .oracle), #""c" = 1.5"#)
        XCTAssertEqual(condition("2026-01-02 03:04:05", "DATE", .oracle), #""c" = TO_DATE('2026-01-02 03:04:05', 'YYYY-MM-DD HH24:MI:SS')"#)
        XCTAssertNil(condition("x", "CLOB", .oracle))
        XCTAssertNil(condition("[1]", "Array(UInt8)", .clickhouse))
        XCTAssertNil(condition("[1]", "LowCardinality(Nullable(Array(UInt8)))", .clickhouse))
        XCTAssertEqual(condition("5", "INTEGER", .bigquery), "`c` = CAST('5' AS INT64)")
        XCTAssertEqual(condition("x", "STRING", .bigquery), "`c` = 'x'")
        XCTAssertNil(condition("x", "RECORD", .bigquery))
        XCTAssertNil(condition("[1]", "INTEGER[]", .duckdb))
        XCTAssertEqual(condition("5", "BIGINT", .duckdb), #""c" = '5'"#)
        XCTAssertNil(condition("a\u{FFFD}", "TEXT", .postgres), "bytes that weren't text")
    }

    /// Whatever the value holds, its condition is one condition.
    func testNoValueEndsItsString() throws {
        for dialect in all {
            for value in ["'", "''", "\\", "\\'", "'; DROP TABLE t; --", "/*", "*/", "\"", "`", "$$", "a\nb", "🏠'"] {
                guard let made = condition(value, dialect.engine == .oracle ? "VARCHAR2" : dialect.isMySQL ? "MYSQL_TYPE_VAR_STRING" : "TEXT", dialect) else {
                    XCTAssertEqual(dialect.engine, .redshift, value)
                    continue
                }
                let read = try browse("SELECT * FROM t WHERE x = 1 LIMIT 5", dialect).adding(made).get()
                guard case .success(let tokens) = SQLScanner.tokens(read.filter, dialect: dialect) else { return XCTFail(read.filter) }
                XCTAssertEqual(tokens.filter { $0.kind == .string }.count, 1, "\(dialect.engine): \(read.filter)")
                XCTAssertTrue(read.statement.hasSuffix(" LIMIT 5"), read.statement)
            }
        }
    }
}
