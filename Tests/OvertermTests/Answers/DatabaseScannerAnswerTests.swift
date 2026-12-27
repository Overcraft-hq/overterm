import XCTest

@testable import OvertermDatabase

/// A statement as each engine reads it, and how each writes names and values,
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseScannerAnswerTests: XCTestCase {
    static let dialects: [(String, SQLDialect)] = [
        ("postgres", .postgres), ("redshift", .redshift), ("mysql", .mysql), ("mysql-no-backslash", SQLDialect(engine: .mysql, backslashEscapes: false)),
        ("mariadb", .mariadb), ("sqlite", .sqlite), ("oracle", .oracle), ("clickhouse", .clickhouse), ("bigquery", .bigquery), ("duckdb", .duckdb),
    ]

    static let statements =
        DatabaseSQLAnswerTests.statements + [
            "SELECT * FROM t WHERE a = E'it\\'s' LIMIT 10", "SELECT r'x', b\"y\", q'[z]', nq'{w}' FROM t", "SELECT 1.5e3, 2e-1, 3E+2x, 4.e, 12abc",
            "SELECT a\u{00A0}b, x\u{200B}y FROM t", "SELECT \"a\\\"b\" FROM t", "SELECT `a\\`b` FROM t", "SELECT $1, $tag$ x $tag$, $9x$ FROM t",
            "SELECT 'a' -- c\r\n FROM t", "SELECT 1 -- c\r FROM t", "SELECT 1 #c\nFROM t", "SELECT [a]]b] FROM t", "SELECT \0", "/* a */ SELECT /* b */ 1",
            "SELECT \"x\" FROM `y` WHERE z = 'w'", "SELECT 'a\\\\' FROM t", "SELECT 'unterminated\\'", "SELECT `open", "SELECT [open",
        ]

    private func kind(_ kind: SQLScanner.Token.Kind) -> String {
        switch kind {
        case .word: "word"
        case .number: "number"
        case .string: "string"
        case .name: "name"
        case .symbol: "symbol"
        case .lineComment: "line-comment"
        case .blockComment: "block-comment"
        }
    }

    private func refusal(_ refusal: SQLScanner.Refusal) -> String {
        switch refusal {
        case .openString: "open string"
        case .openName: "open name"
        case .openComment: "open comment"
        case .versionedComment: "versioned comment"
        case .ambiguous(let what): "ambiguous: \(what)"
        }
    }

    func testAStatementAsEachEngineReadsIt() {
        var cases: [SharedAnswers.Case] = []
        for text in Self.statements {
            var answer: [String: Any] = [:]
            for (name, dialect) in Self.dialects {
                switch SQLScanner.tokens(text, dialect: dialect) {
                case .success(let tokens):
                    answer[name] = tokens.map { token -> [Any] in
                        [kind(token.kind), token.text, [token.range.location, token.range.length], token.name.map { $0 as Any } ?? NSNull()]
                    }
                case .failure(let why): answer[name] = refusal(why)
                }
            }
            cases.append(SharedAnswers.Case(["text": text], answer))
        }
        SharedAnswers.check("database", "scanner", cases)
    }

    func testNamesAndValuesAsEachEngineWritesThem() {
        let texts = ["plain", "it's", "a\"b", "a`b", "back\\slash", "line\nbreak\r\ttab\0nul", "é😀", "", "'\"`\\", "q\u{301}'"]
        var cases: [SharedAnswers.Case] = []
        for text in texts {
            var answer: [String: Any] = [:]
            for (name, dialect) in Self.dialects {
                answer[name] = [
                    "identifier": dialect.identifier(text), "literal": dialect.literal(text),
                    "qualified": dialect.qualified(TableName(schema: text, name: "t")),
                    "unqualified": dialect.qualified(TableName(schema: "", name: text)),
                ]
            }
            cases.append(SharedAnswers.Case(["text": text], answer))
        }
        SharedAnswers.check("database", "dialect", cases)
    }
}
