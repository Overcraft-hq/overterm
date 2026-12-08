import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// What a statement changes of the catalog, per engine.
final class SQLSchemaChangeTests: XCTestCase {
    private typealias Change = SQLSchemaChange

    private func of(_ sql: String, _ engine: SQLDialect.Engine) -> Change { Change.of(sql, engine: engine) }
    private func table(_ name: String, in schema: String? = nil) -> Change.Target { .table(schema: schema, name: name) }

    func testTokensSkipCommentsAndStrings() {
        let tokens = SQLText.tokens(in: "/* DROP TABLE x */ SELECT 'DROP TABLE y', \"My Table\" -- ALTER\n FROM `t`.[u] $$ CREATE $$")
        XCTAssertEqual(
            tokens,
            [.word("SELECT"), .string, .symbol(","), .quoted("My Table"), .word("FROM"), .quoted("t"), .symbol("."), .quoted("u"), .string])
    }

    func testReadsAndRowWritesChangeNothing() {
        for engine: SQLDialect.Engine in [.postgres, .mysql, .sqlite, .clickhouse, .duckdb, .oracle] {
            for sql in [
                "SELECT * FROM orders", "INSERT INTO orders VALUES (1)", "UPDATE orders SET a = 1", "DELETE FROM orders",
                "SELECT 'CREATE TABLE x (a int)'", "-- DROP TABLE orders\nSELECT 1", "/* ALTER TABLE t ADD c int */ UPDATE t SET a = 2",
                "WITH x AS (SELECT 1) SELECT * FROM x", "SET search_path = app", "COMMIT", "GRANT SELECT ON t TO bob", "SHOW TABLES",
                "EXPLAIN SELECT 1",
            ] {
                XCTAssertTrue(of(sql, engine).isNone, "\(engine): \(sql)")
            }
        }
    }

    func testPostgres() {
        XCTAssertEqual(of("CREATE TABLE app.users (id int)", .postgres).targets, [table("users", in: "app")])
        XCTAssertEqual(of("create unlogged table if not exists Users (id int)", .postgres).targets, [table("Users")])
        XCTAssertEqual(of(#"CREATE TABLE "Odd ""Name""" (id int)"#, .postgres).targets, [table(#"Odd "Name""#)])
        XCTAssertEqual(of("CREATE OR REPLACE VIEW v AS SELECT 1", .postgres).targets, [table("v")])
        XCTAssertEqual(of("CREATE MATERIALIZED VIEW s.mv AS SELECT 1", .postgres).targets, [table("mv", in: "s")])
        XCTAssertEqual(of("DROP TABLE IF EXISTS a, s.b CASCADE", .postgres).targets, [table("a"), table("b", in: "s")])
        XCTAssertEqual(of("ALTER TABLE a ADD COLUMN c text", .postgres).targets, [table("a")])
        XCTAssertEqual(of("ALTER TABLE s.a RENAME TO b", .postgres).targets, [table("a", in: "s"), table("b", in: "s")])
        XCTAssertEqual(of("ALTER TABLE a RENAME COLUMN x TO y", .postgres).targets, [table("a")])
        XCTAssertEqual(of("ALTER TABLE a RENAME x TO y", .postgres).targets, [table("a")])
        XCTAssertEqual(of("ALTER TABLE a SET SCHEMA archive", .postgres).targets, [table("a"), .schema("archive")])
        XCTAssertEqual(of("CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS i ON ONLY s.t (a)", .postgres).targets, [table("t", in: "s")])
        XCTAssertEqual(of("DROP INDEX s.i", .postgres).targets, [.schema("s")])
        XCTAssertEqual(of("TRUNCATE TABLE ONLY a, b", .postgres).targets, [table("a"), table("b")])
        XCTAssertEqual(of("COMMENT ON COLUMN s.t.c IS 'x'", .postgres).targets, [table("t", in: "s")])
        XCTAssertEqual(of("COMMENT ON FUNCTION f() IS 'x'", .postgres), .none)
        XCTAssertEqual(of("SELECT * INTO TEMP TABLE copy FROM orders", .postgres).targets, [table("copy")])
        XCTAssertEqual(of("CREATE SCHEMA IF NOT EXISTS reporting", .postgres), Change(schemaList: true, targets: [.schema("reporting")]))
        XCTAssertEqual(of("DROP SCHEMA reporting CASCADE", .postgres), Change(schemaList: true, targets: [.schema("reporting")]))
        XCTAssertEqual(of("CREATE DATABASE other", .postgres), .none)
        XCTAssertEqual(of("CREATE FUNCTION f() RETURNS int AS $$ CREATE TABLE x (a int) $$ LANGUAGE sql", .postgres), .none)
        XCTAssertEqual(of("CREATE ROLE bob", .postgres), .none)
        XCTAssertEqual(of("CREATE EXTENSION postgis", .postgres), .all)
        XCTAssertEqual(of("DO $$ BEGIN EXECUTE 'CREATE TABLE x ()'; END $$", .postgres), .all)
        XCTAssertEqual(of("BEGIN", .postgres), .none)
        XCTAssertEqual(of("ROLLBACK", .postgres), .all)
        XCTAssertEqual(of("ALTER SYSTEM SET work_mem = '1MB'", .postgres), .none)
    }

    func testMySQLAndMariaDB() {
        XCTAssertEqual(of("CREATE TABLE `shop`.`orders` (id int)", .mysql).targets, [table("orders", in: "shop")])
        XCTAssertEqual(of("RENAME TABLE a TO b, shop.c TO archive.c", .mysql).targets, [table("a"), table("b"), table("c", in: "shop"), table("c", in: "archive")])
        XCTAssertEqual(of("ALTER TABLE a RENAME b", .mysql).targets, [table("a"), table("b")])
        XCTAssertEqual(of("ALTER TABLE a RENAME INDEX i TO j", .mysql).targets, [table("a")])
        XCTAssertEqual(of("DROP INDEX i ON shop.t", .mariadb).targets, [table("t", in: "shop")])
        XCTAssertEqual(of("CREATE DATABASE IF NOT EXISTS shop2", .mysql), Change(schemaList: true, targets: [.schema("shop2")]))
        XCTAssertEqual(of("TRUNCATE orders", .mysql).targets, [table("orders")])
        XCTAssertEqual(of("SELECT a INTO @x FROM t", .mysql), .none)
        XCTAssertEqual(of("# CREATE TABLE x (a int)\nSELECT 1", .mysql), .none)
        XCTAssertEqual(of("ROLLBACK", .mysql), .none)
        XCTAssertEqual(of("REPLACE INTO t VALUES (1)", .mysql), .none)
        XCTAssertEqual(of("CALL migrate()", .mysql), .all)
    }

    func testSQLite() {
        XCTAssertEqual(of("CREATE TEMP TABLE IF NOT EXISTS [x y] (a)", .sqlite).targets, [table("x y")])
        XCTAssertEqual(of("ALTER TABLE main.t RENAME TO u", .sqlite).targets, [table("t", in: "main"), table("u", in: "main")])
        XCTAssertEqual(of("ATTACH DATABASE 'other.db' AS other", .sqlite), Change(schemaList: true))
        XCTAssertEqual(of("DETACH other", .sqlite), Change(schemaList: true))
        XCTAssertEqual(of("CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM u; END", .sqlite), .none)
        XCTAssertEqual(of("PRAGMA table_info(t)", .sqlite), .none)
    }

    func testClickHouse() {
        XCTAssertEqual(of("CREATE TABLE IF NOT EXISTS db.events ON CLUSTER c (a UInt8) ENGINE = Log", .clickhouse).targets, [table("events", in: "db")])
        XCTAssertEqual(of("RENAME TABLE a TO b", .clickhouse).targets, [table("a"), table("b")])
        XCTAssertEqual(of("EXCHANGE TABLES a AND db.b", .clickhouse).targets, [table("a"), table("b", in: "db")])
        XCTAssertEqual(of("DETACH TABLE db.a", .clickhouse).targets, [table("a", in: "db")])
        XCTAssertEqual(of("CREATE DATABASE logs", .clickhouse), Change(schemaList: true, targets: [.schema("logs")]))
        XCTAssertEqual(of("CREATE DICTIONARY d (k UInt64) PRIMARY KEY k", .clickhouse).targets, [table("d")])
        XCTAssertEqual(of("OPTIMIZE TABLE a FINAL", .clickhouse), .none)
        XCTAssertEqual(of("SYSTEM FLUSH LOGS", .clickhouse), .none)
        XCTAssertEqual(of("CREATE ROW POLICY p ON t USING 1 TO ALL", .clickhouse), .none)
    }

    func testDuckDB() {
        XCTAssertEqual(of("CREATE OR REPLACE TABLE t AS SELECT * FROM 'data.csv'", .duckdb).targets, [table("t")])
        XCTAssertEqual(of("CREATE MACRO m(a) AS a + 1", .duckdb), .none)
        XCTAssertEqual(of("CREATE SECRET s (TYPE s3)", .duckdb), .none)
        XCTAssertEqual(of("ATTACH 'x.duckdb' AS x", .duckdb), Change(schemaList: true))
        XCTAssertEqual(of("COPY FROM DATABASE a TO b", .duckdb), .all)
        XCTAssertEqual(of("COPY t TO 'out.csv'", .duckdb), .none)
        XCTAssertEqual(of("IMPORT DATABASE 'dump'", .duckdb), .all)
        XCTAssertEqual(of("CREATE TYPE mood AS ENUM ('a')", .duckdb).targets, [.schema(nil)])
    }

    func testOracle() {
        XCTAssertEqual(of("CREATE GLOBAL TEMPORARY TABLE scott.tmp (a NUMBER)", .oracle).targets, [table("tmp", in: "scott")])
        XCTAssertEqual(of("CREATE OR REPLACE FORCE EDITIONABLE VIEW v AS SELECT 1 FROM dual", .oracle).targets, [table("v")])
        XCTAssertEqual(of("RENAME a TO b", .oracle).targets, [table("a"), table("b")])
        XCTAssertEqual(of("FLASHBACK TABLE t TO BEFORE DROP", .oracle).targets, [table("t")])
        XCTAssertEqual(of("ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY'", .oracle), .none)
        XCTAssertEqual(of("CREATE USER app IDENTIFIED BY x", .oracle), Change(schemaList: true))
        XCTAssertEqual(of("CREATE USER app WITH PASSWORD 'x'", .postgres), .none)
        XCTAssertEqual(of("BEGIN EXECUTE IMMEDIATE 'DROP TABLE t'; END;", .oracle), .all)
        XCTAssertEqual(of("CREATE OR REPLACE PROCEDURE p AS BEGIN NULL; END;", .oracle), .none)
        XCTAssertEqual(of("CREATE PUBLIC SYNONYM s FOR t", .oracle), .none)
    }

    func testBigQueryNamesInOneQuote() {
        XCTAssertEqual(of("CREATE TABLE `proj.ds.t` (a INT64)", .bigquery).targets, [table("t", in: "ds")])
        XCTAssertEqual(of("CREATE SCHEMA ds2", .bigquery), Change(schemaList: true, targets: [.schema("ds2")]))
    }

    func testSeveralStatementsTogether() {
        let change = Change.of(["CREATE TABLE a (x int)", "INSERT INTO a VALUES (1)", "CREATE SCHEMA s"], engine: .postgres)
        XCTAssertEqual(change, Change(schemaList: true, targets: [table("a"), .schema("s")]))
        XCTAssertTrue(Change.of(["SELECT 1", "UPDATE t SET a = 1"], engine: .sqlite).isNone)
    }

    func testAnUnknownStatementIsTakenAsChangingEverything() {
        XCTAssertEqual(of("FROBNICATE t", .postgres), .all)
        XCTAssertEqual(of("CREATE", .postgres), .all)
        XCTAssertEqual(of("DROP TABLE", .postgres), .all)
    }

    func testOnlySQLKindsAreRead() {
        XCTAssertEqual(DatabaseKind.redshift.schemaChangeEngine, .redshift)
        XCTAssertEqual(DatabaseKind.mariadb.schemaChangeEngine, .mariadb)
        XCTAssertNil(DatabaseKind.mongodb.schemaChangeEngine)
        XCTAssertNil(DatabaseKind.redis.schemaChangeEngine)
    }
}
