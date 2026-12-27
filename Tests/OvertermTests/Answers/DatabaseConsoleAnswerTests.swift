import XCTest

@testable import OvertermDatabase

/// The console languages a kind has of its own (`KindConsoleText`), for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseConsoleAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    func testDuckDB() {
        let statements =
            DatabaseSQLAnswerTests.statements + [
                "FROM orders", "FROM 'orders.csv'", "SELECT * FROM read_parquet('s3://b/x.parquet')", "SELECT * FROM \"read_text\"('x')",
                "SELECT * FROM 'data/x'", "SELECT * FROM t WHERE a = '~/x'", "SELECT * FROM t WHERE a = 'name.CSV'", "SELECT * FROM t WHERE a = '.csv'",
                "SELECT * FROM t WHERE a = 'a.b c'", "SUMMARIZE orders", "PIVOT orders ON status USING count(*)", "UNPIVOT t ON a, b INTO NAME k VALUE v",
                "PRAGMA table_info('orders')", "PRAGMA show_tables", "PRAGMA version;", "PRAGMA threads=4", "PRAGMA enable_profiling",
                "SELECT query('SELECT 1')", "SELECT getenv('HOME')", "SELECT $$/etc/passwd$$", "SELECT $tag$x.parquet$tag$", "SELECT $1",
                "SELECT glob ('*')", "SELECT * FROM t -- read_csv('x')", "SELECT * FROM t /* 'x.csv' */", "SELECT \"x.json\" FROM t",
                "FROM orders; DROP TABLE orders", "SELECT * FROM t WHERE a = 'C:\\\\x'", "SELECT * FROM t WHERE u = 'http://x'",
            ]
        SharedAnswers.check(
            "database", "console-duck",
            statements.map { statement in
                let answer: [String: Any] = [
                    "only-reads": DuckText.onlyReads(statement), "agent-reads": DuckText.agentReads(statement),
                    "outside": orNull(DuckText.outside(statement)), "subject": orNull(DuckText.subject(of: statement)),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
    }
}
