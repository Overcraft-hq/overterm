import XCTest

@testable import OvertermDatabase

/// The server pages' words, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): `OpsText`'s numbers and statements, the SQL
/// engines' session stops, and — through `MonitoringJSON` — each engine's
/// pure reading of its answers into the page's shapes.
final class DatabaseMonitoringAnswerTests: XCTestCase {
    func testOpsText() {
        let seconds: [Double] = [
            0, 0.0004, 0.004, 0.0005, 0.9994, 0.9996, 1, 1.25, 1.35, 59.94, 59.96, 60, 75, 3599.9, 3600, 3661, 86399, 86400, 90061, 1e9, 1e11,
            1e12, 1.5e12, 123_456_789_012_345, -0.5, -5, -1e13, .infinity, -.infinity, .nan,
        ]
        SharedAnswers.check(
            "database", "monitoring-duration", seconds.map { SharedAnswers.Case(["seconds": MonitoringJSON.number($0)], OpsText.duration($0)) })

        let units: [(String, ServerMeasure.Unit)] = [("count", .count), ("ratio", .ratio), ("seconds", .seconds), ("per-second", .perSecond)]
        let values: [Double] = [0, 1, 2.5, 42.04, 99.95, 100, 100.4, 1234.5, 0.425, 0.9999, 1e15, 2.5e16, -3, .infinity, .nan]
        SharedAnswers.check(
            "database", "monitoring-measure",
            units.flatMap { name, unit in
                values.map { SharedAnswers.Case(["unit": name, "value": MonitoringJSON.number($0)], ServerMeasure.format($0, unit: unit)) }
            })

        let statements = [
            "SELECT 1", "  SELECT *\n  FROM t\r\n  WHERE a = 1  ", "a\n  \nb", "\t\u{00A0}x\u{3000}", "ALTER USER bob PASSWORD 'hunter2'",
            "ALTER USER 'a'@'%' IDENTIFIED BY 'p''w\\'x' REQUIRE SSL", "CREATE USER a IDENTIFIED WITH caching_sha2_password BY 'secret'",
            "SET PASSWORD = PASSWORD('old')", "create user x identified by Secret1 default tablespace users", "CREATE USER y IDENTIFIED BY \"Pa ss\"",
            "CREATE ROLE r LOGIN PASSWORD E'it''s'", "CREATE SERVER s OPTIONS (password 'x') USING 'abc'", "AUTH secretpass", "AUTH default secretpass",
            "HELLO 3 AUTH default pass SETNAME x", "MIGRATE host 6379 key 0 5000 AUTH pass", "MIGRATE host 6379 key 0 5000 AUTH2 user pass",
            "CONFIG SET requirepass newpass", "ACL SETUSER alice on >pw1 <pw2 #abcdef ~* +@all", "db.createUser({user: 'a', pwd: 'secret', roles: []})",
            "db.auth('admin', \"pass\\\"word\")", "{\"password\": \"x\", 'newPassword': `y`}", "AUTH\nSELECT 1", String(repeating: "é", count: 210),
            String(repeating: "👍🏽", count: 205), "",
        ]
        SharedAnswers.check(
            "database", "monitoring-statement",
            statements.flatMap { text in
                [200, 10].map { limit in
                    SharedAnswers.Case(
                        ["text": text, "limit": limit], ["statement": OpsText.statement(text, limit: limit), "masked": OpsText.maskSecrets(text)])
                }
            } + [SharedAnswers.Case(["text": NSNull(), "limit": 200], ["statement": OpsText.statement(nil), "masked": NSNull()])])
    }

    func testSQLSessionStops() {
        let sessions = [
            DatabaseActivity(id: "4242", user: "ot", database: "shop", client: "10.0.0.2:5555", statement: "SELECT pg_sleep(60)"),
            DatabaseActivity(id: "17", statement: "ALTER USER a PASSWORD 'x'\n  -- done"),
            DatabaseActivity(id: "9", user: "root", client: "localhost"),
        ]
        SharedAnswers.check(
            "database", "monitoring-sql-stops",
            sessions.flatMap { session in
                [DatabaseKind.postgres, .mysql, .mariadb].map { kind in
                    SharedAnswers.Case(
                        ["session": MonitoringJSON.session(session), "kind": kind.rawValue],
                        ["stops": SessionStop.sql(for: session, kind: kind).map(MonitoringJSON.stop), "active": session.isActive])
                }
            })
    }
}

/// The page's shapes as the shared answers write them: doubles as text with
/// six decimals — JSON's numbers read back as integers or not, by side —
/// and sizes in English, whatever the Mac's locale (`english`).
enum MonitoringJSON {
    static func orNull(_ value: Any?) -> Any { value ?? NSNull() }

    /// `ByteCountFormatter` writes the Mac's separators (Turkish `1.020 bytes`,
    /// `3,13 GB`); the Rust side writes English's. A size's number only —
    /// a version's points are left alone. Once over a shape: twice swaps back.
    static func english(_ value: Any) -> Any {
        switch value {
        case let text as String: return englishSizes(text)
        case let list as [Any]: return list.map(english)
        case let object as [String: Any]: return object.mapValues(english)
        default: return value
        }
    }

    private static func englishSizes(_ text: String) -> String {
        // The formatter's own separators: XCTest's `Locale.current` may not be the one it uses.
        let decimal = String(Array(OpsText.bytes(1_572_864))[1])  // "1.5 MB"
        let grouping = String(Array(OpsText.bytes(1020))[1])  // "1,020 bytes"
        guard decimal != "." || grouping != "," else { return text }
        let pattern = try! NSRegularExpression(pattern: #"[0-9][0-9.,\u00A0\u202F]*(?= (?:bytes?|KB|MB|GB|TB|PB|EB)\b)"#)
        var result = text
        for match in pattern.matches(in: text, range: NSRange(text.startIndex..., in: text)).reversed() {
            guard let range = Range(match.range, in: result) else { continue }
            let number = String(result[range]).map { character -> String in
                let it = String(character)
                return it == decimal ? "." : it == grouping ? "," : it
            }.joined()
            result.replaceSubrange(range, with: number)
        }
        return result
    }

    static func number(_ value: Double) -> Any {
        value.isFinite ? String(format: "%.6f", value) : (value.isNaN ? "nan" : value > 0 ? "inf" : "-inf")
    }

    static func number(_ value: Double?) -> Any { value.map { number($0) as Any } ?? NSNull() }

    static func unit(_ unit: ServerMeasure.Unit) -> String {
        switch unit {
        case .count: "count"
        case .ratio: "ratio"
        case .seconds: "seconds"
        case .perSecond: "per-second"
        }
    }

    static func overview(_ overview: ServerOverview) -> [String: Any] {
        english(
            [
                "facts": overview.facts.map { ["title": $0.title, "value": $0.value, "detail": orNull($0.detail)] },
                "notes": overview.notes,
                "measures": overview.measures.map {
                    ["name": $0.name, "value": number($0.value), "unit": unit($0.unit), "limit": number($0.limit), "cumulative": $0.cumulative] as [String: Any]
                },
            ] as [String: Any]) as! [String: Any]
    }

    static func session(_ session: DatabaseActivity) -> [String: Any] {
        english(
            [
                "id": session.id, "user": orNull(session.user), "database": orNull(session.database), "client": orNull(session.client),
                "application": orNull(session.application), "state": orNull(session.state), "statement": orNull(session.statement),
                "seconds": number(session.seconds), "waiting": orNull(session.waiting), "own": session.isOwn,
            ] as [String: Any]) as! [String: Any]
    }

    static func slow(_ query: SlowQuery) -> [String: Any] {
        english(
            [
                "id": query.id, "statement": query.statement, "calls": query.calls, "total": number(query.total), "mean": number(query.mean),
                "rows": orNull(query.rows), "database": orNull(query.database), "user": orNull(query.user), "detail": orNull(query.detail),
            ] as [String: Any]) as! [String: Any]
    }

    static func lock(_ lock: LockWait) -> [String: Any] {
        [
            "waiting": lock.waiting, "waiting-user": orNull(lock.waitingUser), "waiting-statement": orNull(lock.waitingStatement),
            "blocking": lock.blocking, "blocking-user": orNull(lock.blockingUser), "blocking-statement": orNull(lock.blockingStatement),
            "lock": orNull(lock.lock), "seconds": number(lock.seconds),
        ]
    }

    static func entry(_ entry: SizeEntry) -> [String: Any] {
        ["name": entry.name, "schema": orNull(entry.schema), "bytes": entry.bytes, "detail": orNull(entry.detail), "unit": orNull(entry.unit), "size": entry.size]
    }

    static func sizes(_ sizes: DatabaseSizes) -> [String: Any] {
        english(["databases": sizes.databases.map(entry), "tables": sizes.tables.map(entry), "indexes": sizes.indexes.map(entry), "notes": sizes.notes] as [String: Any])
            as! [String: Any]
    }

    static func gap(_ gap: MonitorGap) -> [String: Any] { ["reason": gap.reason, "fix": orNull(gap.fix)] }

    static func monitored<T>(_ value: Monitored<T>, _ encode: (T) -> Any) -> [String: Any] {
        switch value {
        case .value(let value): ["value": encode(value)]
        case .unavailable(let gap): ["unavailable": self.gap(gap)]
        }
    }

    static func stop(_ stop: SessionStop) -> [String: Any] {
        english(["terminate": stop.terminate, "menu": stop.menu, "title": stop.title, "command": stop.command, "effect": stop.effect, "button": stop.button] as [String: Any])
            as! [String: Any]
    }

    /// A result from its shape: `{"columns": [...], "rows": [[text or null]]}`.
    static func result(_ shape: [String: Any]) -> QueryResult {
        QueryResult(
            columns: shape["columns"] as? [String] ?? [],
            rows: (shape["rows"] as? [[Any]] ?? []).map { row in row.map { $0 as? String } })
    }

    static func result(columns: [String], rows: [[String?]]) -> [String: Any] {
        ["columns": columns, "rows": rows.map { row in row.map { $0.map { $0 as Any } ?? NSNull() } }]
    }

    /// A JSON text as the engines' readers take it.
    static func parse(_ text: String) -> Any? { try? JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed]) }
}
