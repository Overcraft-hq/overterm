import XCTest

@testable import OvertermDatabase

/// What a console's text is to each kind of connection — the routing every
/// console, history and agent path asks — for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseKindConsoleAnswerTests: XCTestCase {
    static let texts = [
        "SELECT * FROM orders;\nDELETE FROM orders;", "DROP TABLE users", "GET key\nDEL a b", "FLUSHALL", "CONFIG SET maxmemory 1",
        "db.orders.find({})\ndb.orders.deleteMany({})", "GET /orders/_search\n{}\n\nDELETE /orders", "rate(http_requests_total[5m])", "{app=\"a\"}",
        "TOPICS\nDELETE TOPIC orders", "RESET OFFSETS g TO EARLIEST EXECUTE", "DELETE c1", "STATUS c1", "MATCH (n) DETACH DELETE n", "SHOW MEASUREMENTS",
        "PURGE q", "PEEK q 5", "BEGIN\n  NULL;\nEND;\n/", "SELECT * FROM 'data.csv'", "", "   ", "SHOW STREAMS;\nDROP STREAM s;", "PUBLISH t hello",
    ]

    func testRouting() {
        var cases: [SharedAnswers.Case] = []
        for kind in DatabaseKind.allCases {
            for text in Self.texts {
                let ranges = kind.statements(in: text)
                let first = ranges.first.map { (text as NSString).substring(with: $0) } ?? text
                let length = (text as NSString).length
                let answer: [String: Any] = [
                    "statements": ranges.map { [$0.location, $0.length] },
                    "at": [0, length / 2, length].map { caret in kind.statement(at: caret, in: text).map { [$0.location, $0.length] as Any } ?? NSNull() },
                    "verb": kind.verb(of: first), "reads": kind.onlyReads(first), "agent": kind.agentReads(first),
                    "danger": kind.danger(of: first).map { $0 as Any } ?? NSNull(), "subject": kind.subject(of: first).map { $0 as Any } ?? NSNull(),
                    "typed": kind.typedName(of: first).map { $0 as Any } ?? NSNull(), "preview": kind.preview(of: first).map { $0 as Any } ?? NSNull(),
                    "note": kind.previewNote(of: first).map { $0 as Any } ?? NSNull(),
                ]
                cases.append(SharedAnswers.Case(["kind": kind.rawValue, "text": text], answer))
            }
        }
        SharedAnswers.check("database", "kind-console", cases)
        SharedAnswers.check(
            "database", "kind-console-settings",
            DatabaseKind.allCases.map { kind in
                SharedAnswers.Case(
                    ["kind": kind.rawValue],
                    [
                        "terminator": kind.consoleText?.terminator ?? (kind.isRedis || kind.isMongo || kind.isSearch ? "" : ";"),
                        "completesSQL": !(kind.isSearch || kind.consoleText?.completesSQL == false), "help": kind.consoleText?.help ?? "",
                        "previewText": kind.previewText(QueryResult(columns: [], types: [], rows: [], truncated: false)),
                    ])
            })
    }
}
