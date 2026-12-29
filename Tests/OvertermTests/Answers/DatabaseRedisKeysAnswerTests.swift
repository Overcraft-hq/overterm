import XCTest

@testable import OvertermDatabase

/// A Redis database's keys as folders, Redis Insight's way, and what each
/// type's badge says (`RedisKeyTree`, `RedisKeyType`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseRedisKeysAnswerTests: XCTestCase {
    private static func folder(_ folder: RedisKeyTree.Folder) -> [String: Any] {
        [
            "name": folder.name, "prefix": folder.prefix, "count": folder.count,
            "keys": folder.keys.map { [$0.name, $0.type] },
            "folders": folder.folders.map { Self.folder($0) },
        ]
    }

    func testTree() {
        let lists: [(String, [String], String)] = [
            ("folders", ["user:1:profile", "user:1:cart", "user:2", "session", "cache:a", "orders:"], ":"),
            ("one key a folder", ["a:b", "c:d:e", "c:d:f"], ":"),
            ("numbers in order", ["job:10", "job:9", "job:1", "Job:2", "job:x"], ":"),
            ("a leading delimiter", [":a", ":b", "::c", "a::b", "a::c"], ":"),
            ("another delimiter", ["a/b/c", "a/b/d", "a:x", "a:y", "a/e"], "/"),
            ("no delimiter", ["a:b", "a:c"], ""),
            ("a longer delimiter", ["app::cfg::x", "app::cfg::y", "app::z"], "::"),
            ("accents and case", ["çay:1", "Çay:2", "çay:3", "zebra:1", "Zebra:2", "élan", "Elan"], ":"),
            ("empty", [], ":"),
            ("a key and its folder", ["user", "user:1", "user:2"], ":"),
        ]
        SharedAnswers.check(
            "database", "redis-key-tree",
            lists.map { name, keys, delimiter in
                let entries = keys.enumerated().map { RedisKeyEntry(name: $1, type: ["string", "hash", "list"][$0 % 3]) }
                return SharedAnswers.Case(
                    ["list": name, "keys": keys, "delimiter": delimiter], Self.folder(RedisKeyTree(entries, delimiter: delimiter).root))
            })
    }

    func testTypeLabels() {
        let types = ["string", "hash", "list", "set", "zset", "stream", "ReJSON-RL", "TSDB-TYPE", "MBbloom--", "none", "vectorset", ""]
        SharedAnswers.check("database", "redis-key-type", types.map { SharedAnswers.Case($0, RedisKeyType.label($0)) })
    }
}
