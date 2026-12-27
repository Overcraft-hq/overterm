import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// SQL as text: its statements, what they do, what the caret is writing.
final class SQLTextTests: XCTestCase {
    private func split(_ text: String) -> [String] {
        SQLText.statements(in: text).map { (text as NSString).substring(with: $0) }
    }

    func testStatementsSplitOnSemicolonsOutsideStringsAndComments() {
        XCTAssertEqual(split("select 1;  select 2 ;\n\nselect 3"), ["select 1", "select 2", "select 3"])
        XCTAssertEqual(split("select ';' as a; select \"x;y\" from t"), ["select ';' as a", "select \"x;y\" from t"])
        XCTAssertEqual(split("select 1 -- no; split\n; select 2"), ["select 1 -- no; split", "select 2"])
        XCTAssertEqual(split("/* a; b */ select 1; # mysql; comment\nselect 2"), ["/* a; b */ select 1", "# mysql; comment\nselect 2"])
        XCTAssertEqual(
            split("create function f() returns int as $$ select 1; $$ language sql; select 2"),
            ["create function f() returns int as $$ select 1; $$ language sql", "select 2"])
        XCTAssertEqual(split("select 'it''s; fine'; select 'a\\'b;c'"), ["select 'it''s; fine'", "select 'a\\'b;c'"])
        XCTAssertEqual(split(" ;; \n "), [])
    }

    func testTheStatementAtTheCaret() {
        let text = "select 1;\nselect 2;\n\nselect 3"
        func at(_ caret: Int) -> String? { SQLText.statement(at: caret, in: text).map { (text as NSString).substring(with: $0) } }
        XCTAssertEqual(at(3), "select 1")
        XCTAssertEqual(at(15), "select 2")
        XCTAssertEqual(at(20), "select 2", "between two: the one just left")
        XCTAssertEqual(at((text as NSString).length), "select 3")
    }

    func testWhatAStatementDoes() {
        XCTAssertEqual(SQLText.verb(of: "  -- note\n/* x */ select 1"), "SELECT")
        XCTAssertTrue(SQLText.onlyReads("WITH x AS (select 1) select * from x"))
        XCTAssertFalse(SQLText.onlyReads("insert into t values (1)"))
        XCTAssertNotNil(SQLText.danger(of: "DELETE FROM orders"))
        XCTAssertNil(SQLText.danger(of: "delete from orders where id = 1"))
        XCTAssertNotNil(SQLText.danger(of: "update users set name = 'where'"), "a WHERE in a string isn't one")
        XCTAssertNotNil(SQLText.danger(of: "drop table users"))
        XCTAssertNotNil(SQLText.danger(of: "truncate t"))
        XCTAssertNil(SQLText.danger(of: "select * from t"))
    }

    func testTheCompletionContext() {
        XCTAssertEqual(SQLText.completionContext(before: "select * from ord"), .table(schema: nil, prefix: "ord"))
        XCTAssertEqual(SQLText.completionContext(before: "select * from public.us"), .table(schema: "public", prefix: "us"))
        XCTAssertEqual(SQLText.completionContext(before: "select * from orders o join "), .table(schema: nil, prefix: ""))
        XCTAssertEqual(SQLText.completionContext(before: "select o.to"), .qualifiedColumn(table: "o", prefix: "to"))
        XCTAssertEqual(SQLText.completionContext(before: "select \"Users\"."), .qualifiedColumn(table: "Users", prefix: ""))
        XCTAssertEqual(SQLText.completionContext(before: "select * from orders where sta"), .any(prefix: "sta"))
        XCTAssertEqual(SQLText.completionContext(before: "sel"), .any(prefix: "sel"))
    }

    func testTheTablesAStatementNames() {
        let tables = SQLText.tables(in: "select * from orders o join public.users as u on u.id = o.user_id left join items where x")
        XCTAssertEqual(tables.map(\.name), ["orders", "users", "items"])
        XCTAssertEqual(tables.map(\.alias), ["o", "u", nil])
        XCTAssertEqual(tables.map(\.schema), [nil, "public", nil])
        XCTAssertEqual(SQLText.tables(in: "update `shop`.`orders` set x = 1").first?.schema, "shop")
    }
}

final class AgentSQLTests: XCTestCase {
    func testAnAgentsReadsAreJudgedStrictly() {
        XCTAssertTrue(SQLText.agentReads("SELECT * FROM users WHERE name = 'DELETE me'"))
        XCTAssertTrue(SQLText.agentReads("WITH t AS (SELECT 1) SELECT * FROM t"))
        XCTAssertTrue(SQLText.agentReads("-- a comment saying UPDATE\nSELECT 1"))
        XCTAssertFalse(SQLText.agentReads("WITH gone AS (DELETE FROM users RETURNING id) SELECT * FROM gone"))
        XCTAssertFalse(SQLText.agentReads("SELECT * INTO backup FROM users"))
        XCTAssertFalse(SQLText.agentReads("UPDATE users SET name = 'x'"))
        XCTAssertFalse(SQLText.agentReads("EXPLAIN ANALYZE DELETE FROM users"))
        XCTAssertFalse(SQLText.agentReads("EXPLAIN ANALYZE REFRESH MATERIALIZED VIEW totals"))
        XCTAssertFalse(SQLText.agentReads("WITH t AS (SELECT 1) SELECT * INTO backup FROM t"))
        XCTAssertFalse(SQLText.agentReads("WITH t AS (SELECT 1) REPLACE INTO kept SELECT * FROM t"))
        XCTAssertFalse(SQLText.agentReads("WITH t AS (SELECT 1) DELETE/**/FROM users"), "a comment is a space")
        XCTAssertFalse(SQLText.agentReads("SELECT 1; SET ROLE admin"))
        XCTAssertTrue(SQLText.agentReads("SELECT 1;"))
        XCTAssertTrue(SQLText.agentReads("-- counted\r\nSELECT count(*) FROM users"), "a Windows line's end")
    }

    /// What one engine reads as a string or a comment another runs: an
    /// agent's statement is let through only where all of them read it alike.
    func testAnAgentsWriteIsNotHiddenByAnotherEnginesReading() {
        let hidden = [
            // PostgreSQL ends a string at `\'`, MySQL goes on.
            #"SELECT '\'; DELETE FROM users; --'"#, #"WITH t AS (SELECT '\') DELETE FROM users WHERE name = ''"#,
            // MySQL runs what is in here.
            "SELECT 1 /*! INTO OUTFILE '/tmp/x' */", "/*! DELETE FROM users */ SELECT 1", "SELECT 1 /*M! INTO @x */",
            // PostgreSQL's comments nest, and its lines end at a lone carriage return.
            "SELECT 1 /* /* */ ' */ ; DELETE FROM users --'", "DELETE FROM users --\nSELECT 1", "-- a\rDELETE FROM users --\nSELECT 1",
            "WITH t AS (SELECT 1) -- a\r'\nDELETE FROM users WHERE name = ''",
            // `$$'$$`, `[']` and "`'`" are a string, SQLite's name and MySQL's.
            "WITH t AS (SELECT $$'$$) DELETE FROM users WHERE name = ''", "WITH t AS (SELECT $a$'$a$) DELETE FROM users WHERE name = ''",
            "WITH t AS (SELECT 1 AS [']) DELETE FROM users WHERE name = ''", "WITH t AS (SELECT 1 AS `'`) DELETE FROM users WHERE name = ''",
            // A comment to MySQL only, a sum to MySQL only.
            "WITH t AS (SELECT 1) # '\nDELETE FROM users WHERE name = ''", "WITH t AS (SELECT 5--'\n) DELETE FROM users WHERE name = ''",
            // BigQuery's long string, ClickHouse's quotes.
            "SELECT '''a'b'''; DROP TABLE users; SELECT ''", "SELECT ‘'’; DROP TABLE users; SELECT ''",
        ]
        for statement in hidden { XCTAssertFalse(SQLText.agentReads(statement), statement) }
        // The same marks with nothing behind them stay a read.
        for statement in [
            #"SELECT * FROM users WHERE path LIKE 'C:\\%'"#, "SELECT data #> '{a,b}' FROM t", "SELECT ARRAY['a','b'][1]", "SELECT $1::int",
            "SELECT `select`, `a b` FROM t", "SELECT a -- b's\nFROM t", "SELECT a --b\nFROM t", "SELECT 7 // 2", "SELECT 'it''s'", "SELECT ''",
            "SELECT \"it's\" FROM t /* that's all */",
        ] {
            XCTAssertTrue(SQLText.agentReads(statement), statement)
        }
    }

    /// Each bracket was followed to its end, and there are as many as an
    /// agent writes: 50,000 took more than a billion steps.
    func testManyBracketsAreReadOnce() {
        let started = ContinuousClock.now
        XCTAssertTrue(SQLText.agentReads("SELECT " + String(repeating: "[", count: 200_000) + "1]"))
        XCTAssertTrue(SQLText.agentReads("SELECT [[1, 2], [3]], a[1]"))
        XCTAssertFalse(SQLText.readsAlike("SELECT [[1], [']]"))
        XCTAssertLessThan(ContinuousClock.now - started, .seconds(5))
    }

    func testAnAgentsPragmaOnlyLooksUp() {
        for read in ["PRAGMA table_info(users)", "PRAGMA main.index_list('users')", "PRAGMA user_version", "PRAGMA foreign_key_check;", "pragma journal_mode"] {
            XCTAssertTrue(SQLText.agentReads(read), read)
        }
        for write in [
            "PRAGMA user_version = 5", "PRAGMA user_version(5)", "PRAGMA main.journal_mode=off", "PRAGMA writable_schema = 1", "PRAGMA optimize",
            "PRAGMA wal_checkpoint(TRUNCATE)", "PRAGMA/**/user_version/**/=/**/5", "PRAGMA \"main\".user_version = 5",
            "PRAGMA main.\"user_version\" = 5", "PRAGMA main.\"user_version\"(5)", "PRAGMA main.[user_version] = 5", "PRAGMA main.`user_version` = 5",
        ] {
            XCTAssertFalse(SQLText.agentReads(write), write)
        }
    }
}

@MainActor
final class DatabaseMCPTests: XCTestCase {
    func testAResultIsAMarkdownTableThatSaysWhenThereIsMore() {
        let result = QueryResult(columns: ["id", "name"], types: ["int", "text"], rows: [["1", "Ada"], ["2", nil]], truncated: true)
        let text = DatabaseMCP.report(result)
        XCTAssertTrue(text.contains("| id | name |"), text)
        XCTAssertTrue(text.contains("2 rows — there are more"), text)
        XCTAssertEqual(DatabaseMCP.report(QueryResult(affected: 3)), "3 rows affected.")
    }

    func testConnectionsAreDescribedWithoutTheirSecrets() {
        var connection = DatabaseConnection(name: "Shop", kind: .postgres)
        connection.host = "db.example.com"
        connection.user = "app"
        connection.database = "shop"
        connection.readOnly = true
        let text = DatabaseMCP.describe([connection], storage: false)
        XCTAssertEqual(text, "- Shop: PostgreSQL, shop (read-only)")
    }
}
