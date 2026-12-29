import XCTest

@testable import OvertermDatabase

/// A connection's history: each connection's newest kept, and the search
/// over it (DB-U9, DB-N9), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class DatabaseHistoryAnswerTests: XCTestCase {
    static let shop = UUID(uuidString: "6E1C2D0A-0000-4000-8000-000000000001")!
    static let cache = UUID(uuidString: "6E1C2D0A-0000-4000-8000-000000000002")!

    static let items: [DatabaseModel.HistoryItem] = [
        .init(connection: shop, sql: "SELECT * FROM Orders WHERE id = 1", date: Date(timeIntervalSinceReferenceDate: 9), rows: 1),
        .init(connection: shop, sql: "DELETE FROM orders", date: Date(timeIntervalSinceReferenceDate: 8), error: "permission denied for table orders"),
        .init(connection: cache, sql: "GET session:1", date: Date(timeIntervalSinceReferenceDate: 7), rows: 1),
        .init(connection: shop, sql: "UPDATE users SET name = 'Çağla'", date: Date(timeIntervalSinceReferenceDate: 6), rows: 3, agent: "Claude Code in “shop”"),
        .init(connection: shop, sql: "DROP TABLE users", date: Date(timeIntervalSinceReferenceDate: 5), agent: "Codex in “api”", refused: true),
        .init(connection: shop, sql: "select count(*) from ÜRÜNLER", date: Date(timeIntervalSinceReferenceDate: 4), rows: 1),
    ]

    func testMatching() {
        let searches = ["", "orders", "ORDERS", "denied", "claude", "codex users", "users", "çağla", "ÇAĞLA", "ürünler", "nothing", "  from   orders ", "session"]
        var cases: [SharedAnswers.Case] = []
        for (connectionName, connection) in [("shop", Self.shop), ("cache", Self.cache)] {
            for search in searches {
                for who in DatabaseModel.HistoryWho.allCases {
                    let found = DatabaseModel.history(Self.items, for: connection, matching: search, who: who)
                    cases.append(
                        SharedAnswers.Case(
                            ["connection": connectionName, "search": search, "who": who.title],
                            found.map { $0.sql }))
                }
            }
        }
        SharedAnswers.check("database", "history-matching", cases)
    }

    func testCapped() {
        var cases: [SharedAnswers.Case] = []
        for (name, shop, cache) in [
            ("few", 3, 2), ("shop over", DatabaseModel.historyPerConnection + 4, 1), ("both over", DatabaseModel.historyPerConnection + 1, DatabaseModel.historyPerConnection + 2),
        ] {
            var items: [DatabaseModel.HistoryItem] = []
            for at in 0..<max(shop, cache) {
                if at < shop { items.append(.init(connection: Self.shop, sql: "shop \(at)", date: Date(timeIntervalSinceReferenceDate: 0))) }
                if at < cache { items.append(.init(connection: Self.cache, sql: "cache \(at)", date: Date(timeIntervalSinceReferenceDate: 0))) }
            }
            let kept = DatabaseModel.capped(items)
            let last = { (connection: UUID) in kept.last { $0.connection == connection }?.sql ?? "" }
            cases.append(
                SharedAnswers.Case(
                    ["case": name, "shop": shop, "cache": cache],
                    ["count": kept.count, "lastShop": last(Self.shop), "lastCache": last(Self.cache)]))
        }
        SharedAnswers.check("database", "history-capped", cases)
    }

    func testWords() {
        let now = Date(timeIntervalSinceReferenceDate: 100_000)
        var cases: [SharedAnswers.Case] = []
        for seconds in [0.0, 59.9, 60, 119, 3599, 3600, 7300, 86_399] {
            cases.append(SharedAnswers.Case(["when": seconds], DatabaseHistoryText.when(now.addingTimeInterval(-seconds), now: now)))
        }
        for count in [0, 1, 2, 500] {
            cases.append(SharedAnswers.Case(["count": count], DatabaseHistoryText.count(count)))
        }
        for (at, item) in Self.items.enumerated() {
            cases.append(SharedAnswers.Case(["item": at], ["outcome": DatabaseHistoryText.outcome(item), "who": DatabaseHistoryText.who(item)]))
        }
        let lines: [DatabaseModel.HistoryItem] = [
            .init(connection: Self.shop, sql: "x", date: now, error: "line one\nline two"),
            .init(connection: Self.shop, sql: "x", date: now, rows: 0),
            .init(connection: Self.shop, sql: "x", date: now, agent: "Codex", refused: true),
            .init(connection: Self.shop, sql: "x", date: now, error: "not allowed\nhere", agent: "Codex", refused: true),
        ]
        for (at, item) in lines.enumerated() {
            cases.append(SharedAnswers.Case(["line": at], DatabaseHistoryText.outcome(item)))
        }
        let agents = Self.items.filter { $0.agent != nil }
        let lists: [(String, [DatabaseModel.HistoryItem])] = [("none", []), ("both", agents), ("ran", Array(agents.prefix(1)))]
        for (name, list) in lists {
            cases.append(SharedAnswers.Case(["agents": name], DatabaseHistoryText.agentSummary(list).map { $0 as Any } ?? NSNull()))
        }
        SharedAnswers.check("database", "history-words", cases)
    }
}
