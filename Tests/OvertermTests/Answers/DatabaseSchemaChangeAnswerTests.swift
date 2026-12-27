import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// What a statement changes of the catalog read, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseSchemaChangeAnswerTests: XCTestCase {
    static let statements = [
        "SELECT 1", "", "-- CREATE TABLE x", "CREATE TABLE orders (id int)", "CREATE TABLE IF NOT EXISTS shop.orders (id int)", "CREATE OR REPLACE VIEW v AS SELECT 1",
        "CREATE TEMP TABLE t (a int)", "CREATE UNIQUE INDEX i ON orders (id)", "CREATE INDEX CONCURRENTLY IF NOT EXISTS i ON ONLY shop.orders (id)", "CREATE INDEX i",
        "DROP TABLE a, shop.b", "DROP TABLE IF EXISTS a CASCADE", "DROP VIEW", "DROP INDEX i", "DROP INDEX shop.i, j", "DROP INDEX i ON orders",
        "ALTER TABLE orders ADD COLUMN x int", "ALTER TABLE shop.orders RENAME TO archive", "ALTER TABLE orders RENAME COLUMN a TO b", "ALTER TABLE orders RENAME a TO b",
        "ALTER TABLE orders RENAME AS old", "ALTER TABLE orders SET SCHEMA archive", "ALTER SESSION SET x = 1", "ALTER SYSTEM SET x = 1", "ALTER FUNCTION f() OWNER TO u",
        "CREATE SCHEMA billing", "CREATE SCHEMA", "DROP SCHEMA IF EXISTS billing CASCADE", "CREATE DATABASE d", "DROP DATABASE d", "CREATE NAMESPACE n",
        "CREATE USER u", "CREATE TYPE mood AS ENUM ('a')", "CREATE TYPE shop.mood AS ENUM ('a')", "DROP DOMAIN IF EXISTS shop.d", "CREATE TRIGGER t", "CREATE EXTENSION x",
        "TRUNCATE TABLE a, b", "TRUNCATE", "TRUNCATE ONLY shop.a", "RENAME TABLE a TO b, c TO shop.d", "RENAME DATABASE a TO b", "RENAME", "EXCHANGE TABLES a AND b",
        "COMMENT ON TABLE orders IS 'x'", "COMMENT ON COLUMN shop.orders.total IS 'x'", "COMMENT ON COLUMN total IS 'x'", "COMMENT ON SCHEMA s IS 'x'", "COMMENT ON FUNCTION f IS 'x'",
        "COMMENT 'x'", "ATTACH 'other.db' AS other", "DETACH other", "ATTACH TABLE t", "FLASHBACK TABLE t TO BEFORE DROP", "PURGE RECYCLEBIN", "IMPORT FOREIGN SCHEMA x",
        "SELECT * INTO TEMP TABLE copy FROM orders", "SELECT * INTO copy FROM orders", "SELECT (SELECT 1 INTO x) FROM y", "COPY FROM DATABASE a TO b", "COPY t FROM 'f'",
        "BEGIN", "DECLARE x int", "DO $$ BEGIN END $$", "CALL p()", "EXEC p", "ROLLBACK", "ABORT", "INSERT INTO t VALUES (1)", "VACUUM", "MERGE INTO t", "OPTIMIZE TABLE t",
        "SOMETHING ELSE", "UNDROP TABLE t", "CREATE TABLE `proj.ds.events` (a int)", "WITH x AS (SELECT 1) SELECT * FROM x", "DROP MATERIALIZED VIEW mv",
        "CREATE EDITIONABLE PACKAGE p", "ALTER TABLE a RENAME TO b; DROP TABLE c",
    ]
    static let engines: [SQLDialect.Engine] = [.postgres, .mysql, .clickhouse, .sqlite, .duckdb, .oracle, .bigquery]

    private func json(_ change: SQLSchemaChange) -> [String: Any] {
        let targets: [[Any]] = change.targets.map { target -> [Any] in
            switch target {
            case .table(let schema, let name): ["table", schema.map { $0 as Any } ?? NSNull(), name]
            case .schema(let schema): ["schema", schema.map { $0 as Any } ?? NSNull()]
            }
        }
        .sorted { "\($0)" < "\($1)" }
        return ["everything": change.everything, "schemaList": change.schemaList, "targets": targets]
    }

    func testChanges() {
        var cases: [SharedAnswers.Case] = []
        for statement in Self.statements {
            for engine in Self.engines {
                cases.append(SharedAnswers.Case(["statement": statement, "engine": "\(engine)"], json(SQLSchemaChange.of(statement, engine: engine))))
            }
        }
        cases.append(
            SharedAnswers.Case(
                ["statements": ["DROP TABLE a", "CREATE SCHEMA s", "SELECT 1"], "engine": "postgres"],
                json(SQLSchemaChange.of(["DROP TABLE a", "CREATE SCHEMA s", "SELECT 1"], engine: .postgres))))
        SharedAnswers.check("database", "sql-schema-changes", cases)
        SharedAnswers.check(
            "database", "sql-schema-change-engines",
            DatabaseKind.allCases.map { SharedAnswers.Case(["kind": $0.rawValue], $0.schemaChangeEngine.map { "\($0)" as Any } ?? NSNull()) })
    }
}
