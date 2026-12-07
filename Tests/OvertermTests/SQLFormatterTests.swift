import XCTest

@testable import OvertermDatabase

/// Format Statement and the table's statements (DB-N10).
final class SQLFormatterTests: XCTestCase {
    func testAStatementIsLaidOutAClauseALine() {
        let formatted = SQLFormatter.format(
            "select a, b, count(*) from orders o left join users u on u.id = o.user_id and u.active where o.total > 10 and o.at between '2024-01-01' and '2024-02-01' group by a, b order by 3 desc limit 10;",
            kind: .postgres)
        XCTAssertEqual(
            formatted,
            """
            select a,
                b,
                count(*)
            from orders o
            left join users u on u.id = o.user_id
                and u.active
            where o.total > 10
                and o.at between '2024-01-01' and '2024-02-01'
            group by a, b
            order by 3 desc
            limit 10;
            """)
    }

    func testASubqueryIsIndentedInsideItsParentheses() {
        XCTAssertEqual(
            SQLFormatter.format("SELECT * FROM t WHERE id IN (SELECT user_id FROM orders WHERE total > 100) AND x::int = :value", kind: .postgres),
            """
            SELECT *
            FROM t
            WHERE id IN (
                SELECT user_id
                FROM orders
                WHERE total > 100
            )
                AND x::int = :value
            """)
        XCTAssertEqual(SQLFormatter.format("insert into t (a, b) values (1, 'two')", kind: .sqlite), "insert into t (a, b)\nvalues (1, 'two')", "a list in parentheses stays on its line")
    }

    func testOnlyWhitespaceChanges() {
        let statements = [
            "select 'it''s  a  from where', \"Odd  Name\", $$ from $$ from t -- where\nwhere x = 1",
            "SELECT E'\\' from', b FROM t",
            "update users set name = 'x', email = $1 where id = 3",
        ]
        for statement in statements {
            guard let formatted = SQLFormatter.format(statement, kind: .postgres) else { return XCTFail("\(statement) not formatted") }
            XCTAssertEqual(
                SQLFormatter.tokens(formatted, dialect: SQLFormatter.dialect(.postgres)!)?.map(\.text),
                SQLFormatter.tokens(statement, dialect: SQLFormatter.dialect(.postgres)!)?.map(\.text), statement)
        }
        XCTAssertTrue(SQLFormatter.format("select 'a\\'b' # c\nfrom t", kind: .mysql)?.contains("'a\\'b' # c\nfrom t") == true, "MySQL's # comment and backslash")
    }

    func testWhatItCantReadIsLeftAlone() {
        XCTAssertNil(SQLFormatter.format("select 'open", kind: .postgres), "an unclosed string")
        XCTAssertNil(SQLFormatter.format("select 1 /* open", kind: .postgres), "an unclosed comment")
        XCTAssertNil(SQLFormatter.format("GET /_search", kind: .elasticsearch), "not SQL")
        XCTAssertNil(SQLFormatter.format("   ", kind: .postgres))
    }

    func testTheTablesStatementsNameItsColumns() {
        let quote: (String) -> String = { $0.contains(" ") ? "\"\($0)\"" : $0 }
        XCTAssertEqual(
            SQLTemplates.make(.select, table: "public.users", columns: ["id", "name"], key: [], quote: quote), "SELECT id,\n    name\nFROM public.users\nLIMIT 100;")
        XCTAssertEqual(
            SQLTemplates.make(.insert, table: "public.users", columns: ["id", "Email Addr"], key: [], quote: quote),
            "INSERT INTO public.users (id, \"Email Addr\")\nVALUES (:id, :column_2);")
        XCTAssertEqual(
            SQLTemplates.make(.update, table: "public.users", columns: ["id", "name"], key: ["id"], quote: quote),
            "UPDATE public.users\nSET name = :name\nWHERE id = :id;")
        XCTAssertEqual(
            SQLTemplates.make(.delete, table: "t", columns: ["a"], key: [], quote: quote), "DELETE FROM t\nWHERE <condition>;", "no key known: a condition to write")
    }
}
