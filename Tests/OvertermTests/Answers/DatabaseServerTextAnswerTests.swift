import XCTest

@testable import OvertermDatabase

/// What an agent reads of a server's page (`ServerText`: db_server,
/// db_activity, db_slow_queries, db_locks) and of a bucket's page
/// (`DatabaseMCP.describe(_:bucket:prefix:)`: storage_list), for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md). Every name and statement
/// here is made up; every size is said with no decimal separator, which
/// follows the Mac's locale.
final class DatabaseServerTextAnswerTests: XCTestCase {
    private static func text(_ value: Any?) -> String? { value as? String }

    private static func session(_ it: [String: Any]) -> DatabaseActivity {
        DatabaseActivity(
            id: it["id"] as! String, user: text(it["user"]), database: text(it["database"]), client: text(it["client"]),
            state: text(it["state"]), statement: text(it["statement"]), seconds: it["seconds"] as? Double,
            waiting: text(it["waiting"]), isOwn: it["own"] as? Bool ?? false)
    }

    private static func query(_ it: [String: Any]) -> SlowQuery {
        SlowQuery(
            id: it["statement"] as! String, statement: it["statement"] as! String, calls: it["calls"] as! Int, total: it["total"] as! Double,
            mean: it["mean"] as! Double, rows: it["rows"] as? Int, database: text(it["database"]), user: nil, detail: text(it["detail"]))
    }

    private static func wait(_ it: [String: Any]) -> LockWait {
        LockWait(
            waiting: it["waiting"] as! String, waitingUser: text(it["waitingUser"]), waitingStatement: text(it["waitingStatement"]),
            blocking: it["blocking"] as! String, blockingUser: text(it["blockingUser"]), blockingStatement: text(it["blockingStatement"]),
            lock: text(it["lock"]), seconds: it["seconds"] as? Double)
    }

    private static func entry(_ it: [String: Any]) -> SizeEntry {
        SizeEntry(name: it["name"] as! String, schema: text(it["schema"]), bytes: Int64(it["bytes"] as! Int), detail: text(it["detail"]), unit: text(it["unit"]))
    }

    func testServerText() {
        let long = "SELECT " + String(repeating: "a, ", count: 120) + "b\nFROM t\n  WHERE x = 1"
        var cases: [SharedAnswers.Case] = []
        for gap in [["reason": "pg_stat_statements isn't installed."], ["reason": "Off.", "fix": "CREATE EXTENSION pg_stat_statements;"]] {
            cases.append(SharedAnswers.Case(["gap": gap], ServerText.gap(MonitorGap(reason: gap["reason"]!, fix: gap["fix"]))))
        }
        let overviews: [[String: Any]] = [
            ["facts": [], "notes": []],
            [
                "facts": [["title": "Version", "value": "16.2"], ["title": "Connections", "value": "12 of 100", "detail": "3 active"]],
                "notes": ["Replication isn't readable by this user."],
            ],
            ["facts": [["title": "Pipe | in it", "value": "a\nb"]], "notes": ["one", "two"]],
        ]
        for overview in overviews {
            let facts = (overview["facts"] as! [[String: String]]).map { ServerFact(title: $0["title"]!, value: $0["value"]!, detail: $0["detail"]) }
            cases.append(
                SharedAnswers.Case(["overview": overview], ServerText.overview(ServerOverview(facts: facts, notes: overview["notes"] as! [String]))))
        }
        let sizes: [[String: Any]] = [
            ["databases": [], "tables": [], "indexes": [], "notes": []],
            [
                "databases": [["name": "shop", "bytes": 12_582_912], ["name": "empty", "bytes": 0]],
                "tables": [
                    ["name": "orders", "schema": "public", "bytes": 4096, "detail": "1,200 rows"], ["name": "users", "schema": "public", "bytes": 2048],
                    ["name": "events", "bytes": 2_147_483_648],
                ],
                "indexes": [["name": "orders_pkey", "schema": "public", "bytes": 1024, "detail": "on orders"]],
                "notes": ["Sizes of other databases need CONNECT."],
            ],
            ["databases": [["name": "graph", "bytes": 42, "unit": "nodes"]], "tables": [], "indexes": [], "notes": []],
        ]
        for size in sizes {
            for limit in [1, 50] {
                let read = DatabaseSizes(
                    databases: (size["databases"] as! [[String: Any]]).map(Self.entry), tables: (size["tables"] as! [[String: Any]]).map(Self.entry),
                    indexes: (size["indexes"] as! [[String: Any]]).map(Self.entry), notes: size["notes"] as! [String])
                cases.append(SharedAnswers.Case(["sizes": size, "limit": limit], ServerText.sizes(read, limit: limit)))
            }
        }
        let sessions: [[String: Any]] = [
            ["id": "101", "user": "app", "database": "shop", "client": "10.0.0.5:5555", "state": "active", "statement": long, "seconds": 75.5],
            ["id": "102", "user": "app", "state": "idle in transaction", "statement": "UPDATE t SET p = PASSWORD 'made-up'", "seconds": 0.004, "waiting": "Lock: relation"],
            ["id": "103", "state": "active", "statement": "SELECT 1", "own": true],
        ]
        for (shown, total, limit) in [(0, 4, 50), (0, 1, 50), (3, 5, 50), (3, 3, 2)] {
            let list = Array(sessions.prefix(shown))
            cases.append(
                SharedAnswers.Case(["activity": list, "total": total, "limit": limit], ServerText.activity(list.map(Self.session), of: total, limit: limit)))
        }
        let queries: [[String: Any]] = [
            ["statement": "SELECT * FROM orders WHERE id = $1", "calls": 1200, "total": 34.5, "mean": 0.02875, "rows": 1200, "database": "shop"],
            ["statement": long, "calls": 3, "total": 90.0, "mean": 30.0],
            ["statement": "DELETE FROM sessions", "calls": 10, "total": 5.0, "mean": 0.5, "rows": 0],
        ]
        let billed = queries + [["statement": "SELECT x FROM big", "calls": 1, "total": 2.0, "mean": 2.0, "detail": "1.2 GB processed"]]
        for (list, byMean, limit) in [([], false, 50), (queries, false, 50), (queries, true, 50), (queries, false, 2), (billed, false, 50)] as [([[String: Any]], Bool, Int)] {
            cases.append(
                SharedAnswers.Case(
                    ["slow": list, "byMean": byMean, "limit": limit], ServerText.slowQueries(list.map(Self.query), byMean: byMean, limit: limit)))
        }
        let waits: [[String: Any]] = [
            [
                "waiting": "201", "waitingUser": "app", "waitingStatement": "UPDATE orders SET s = 1\nWHERE id = 2", "blocking": "202",
                "blockingUser": "admin", "blockingStatement": "LOCK TABLE orders", "lock": "AccessExclusiveLock on orders", "seconds": 12.0,
            ],
            ["waiting": "301", "blocking": "302"],
        ]
        for list in [[], waits] {
            cases.append(SharedAnswers.Case(["locks": list], ServerText.locks(list.map(Self.wait))))
        }
        SharedAnswers.check("database", "server-text", cases)
    }

    @MainActor
    func testStorageListing() {
        let listings: [([String: Any], String, String)] = [
            (["folders": [], "objects": []], "logs", ""),
            (["folders": ["2026/", "2027/"], "objects": [["key": "readme.txt", "size": 1234]]], "logs", ""),
            (["folders": [], "objects": [["key": "2026/a.json", "size": 0], ["key": "2026/b.bin", "size": 5_000_000_000]], "next": "token=="], "logs", "2026/"),
        ]
        SharedAnswers.check(
            "database", "storage-listing",
            listings.map { listing, bucket, prefix in
                let page = StorageListing(
                    folders: listing["folders"] as! [String],
                    objects: (listing["objects"] as! [[String: Any]]).map { StorageObject(key: $0["key"] as! String, size: Int64($0["size"] as! Int)) },
                    next: listing["next"] as? String)
                return SharedAnswers.Case(
                    ["listing": listing, "bucket": bucket, "prefix": prefix], DatabaseMCP.describe(page, bucket: bucket, prefix: prefix))
            })
    }
}
