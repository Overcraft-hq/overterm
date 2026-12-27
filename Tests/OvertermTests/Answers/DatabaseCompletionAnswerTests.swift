import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// What a console completes, and Redis as the client reads it, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseCompletionAnswerTests: XCTestCase {
    static let catalog = SQLCompletion.Catalog(
        schemas: ["public", "billing", "Odd"], defaultSchema: "public",
        tables: [
            "public": [
                CatalogTable(schema: "public", name: "orders"), CatalogTable(schema: "public", name: "order_items", isView: true),
                CatalogTable(schema: "public", name: "Users"), CatalogTable(schema: "public", name: "sélection"),
            ],
            "billing": [CatalogTable(schema: "billing", name: "invoices")],
        ],
        columns: [
            "public": [
                CatalogColumn(table: "orders", name: "id", type: "int4"), CatalogColumn(table: "orders", name: "total", type: "numeric"),
                CatalogColumn(table: "orders", name: "status", type: "text"), CatalogColumn(table: "order_items", name: "order_id", type: "int4"),
                CatalogColumn(table: "Users", name: "Name", type: "text"), CatalogColumn(table: "users", name: "lower", type: "text"),
            ],
            "billing": [CatalogColumn(table: "invoices", name: "amount", type: "numeric"), CatalogColumn(table: "invoices", name: "id", type: "int8")],
        ])

    static func catalogJSON(_ catalog: SQLCompletion.Catalog) -> [String: Any] {
        [
            "schemas": catalog.schemas, "default-schema": catalog.defaultSchema.map { $0 as Any } ?? NSNull(),
            "tables": catalog.tables.mapValues { $0.map { ["name": $0.name, "view": $0.isView] } },
            "columns": catalog.columns.mapValues { $0.map { ["table": $0.table, "name": $0.name, "type": $0.type] } },
        ]
    }

    private func kind(_ kind: SQLCompletion.Candidate.Kind) -> String {
        switch kind {
        case .table: "table"
        case .view: "view"
        case .column: "column"
        case .schema: "schema"
        case .keyword: "keyword"
        }
    }

    private func candidate(_ it: SQLCompletion.Candidate) -> [String] { [it.label, it.insert, kind(it.kind), it.detail] }

    func testWhatACompletionOffers() {
        let asks: [(String, String?)] = [
            ("select * from ord", nil), ("select * from billing.in", nil), ("select * from ", nil),
            ("select o.", "select o.  from orders o join billing.invoices i on true"), ("select i.am", "select i.am from orders o join billing.invoices i"),
            ("select orders.to", nil), ("select * from x where billing.", nil), ("select to", "select to from orders"),
            ("select * from orders wh", nil), ("SELECT * FROM orders WH", nil), ("select ", nil), ("select st", "select st from orders, billing.invoices"),
            ("select u.n", "select u.n from Users u"), ("select USERS.", nil), ("select * from odd.", nil), ("select * from public.us", nil),
            ("select sel", nil), ("select * from séle", nil), ("select ID", "select ID from orders"), ("select id", "select id from orders"),
            ("select * from orders where total", nil), ("select x.", nil), ("Sel", nil), ("select coun", nil), ("select on", nil),
            ("select * from nowhere.", nil), ("select i.", "select i. from billing.invoices i join billing.invoices j"),
        ]
        var cases: [SharedAnswers.Case] = []
        for (before, statement) in asks {
            let statement = statement ?? before
            let context = SQLText.completionContext(before: before)
            var empty = Self.catalog
            empty.columns = [:]
            var noTables = Self.catalog
            noTables.tables = [:]
            let answer: [String: Any] = [
                "candidates": SQLCompletion.candidates(context, statement: statement, catalog: Self.catalog).map(candidate),
                "missing": SQLCompletion.missing(context, statement: statement, catalog: Self.catalog).sorted(),
                "missing-columns": SQLCompletion.missing(context, statement: statement, catalog: empty).sorted(),
                "missing-tables": SQLCompletion.missing(context, statement: statement, catalog: noTables).sorted(),
            ]
            cases.append(SharedAnswers.Case(["before": before, "statement": statement, "catalog": Self.catalogJSON(Self.catalog)], answer))
        }
        SharedAnswers.check("database", "completion", cases)
    }

    func testAFilterOfCandidates() {
        let labels = ["orders", "Order_Items", "reorder", "ORDERS", "ord", "sélection", "SÉLECTION", "x"]
        let candidates = labels.map { SQLCompletion.Candidate(label: $0, insert: $0, kind: .table, detail: "") }
        let prefixes = ["", "ord", "ORD", "order", "der", "sél", "SEL", "sel", "é", "x", "orders", "zz"]
        SharedAnswers.check(
            "database", "completion-filter",
            prefixes.map { SharedAnswers.Case(["labels": labels, "prefix": $0], SQLCompletion.filter(candidates, $0).map(\.label)) })
    }

    // MARK: Redis

    static let redisLines = [
        #"SET "user:1" "a \"b\"\n" 'it\'s'"#, "  GET   k  ", #"GET "k"#, #"GET "k"x"#, #"GET 'k'x"#, #"SET k "\x41\x7a\xff\x0""#, #"SET k "\q\r\t""#,
        "SET k 'a\\nb'", "", "   ", "HGETALL user:1", "config get maxmemory", "CONFIG SET maxmemory 1", "client list", "OBJECT ENCODING user:1",
        "DEL a b", "DEL a", "UNLINK a b c", "FLUSHALL", "flushdb", "keys *", "SHUTDOWN NOSAVE", "SWAPDB 0 1", "config rewrite", "SCRIPT FLUSH",
        "function flush", "REPLICAOF host 6379", "SLAVEOF no one", "DEBUG SLEEP 0", "MIGRATE h 1 k 0 0", "CLUSTER RESET", "cluster failover",
        "VIEW user:1", "SET a 1", "XINFO STREAM s", "JSON.GET k $", "PING", "  # comment", "GET\tk", "GET k\u{00A0}v", "SET \"\" ''", "CONFIG",
        "GET é😀", "\"unbalanced", "SET k 'unbalanced",
    ]

    func testARedisLine() {
        SharedAnswers.check(
            "database", "redis-line",
            Self.redisLines.map { line in
                let words: Any
                do {
                    words = try RedisProtocol.words(line)
                } catch {
                    words = ["error": "\(error)"]
                }
                let answer: [String: Any] = [
                    "words": words, "verb": RedisText.verb(of: line), "only-reads": RedisText.onlyReads(line),
                    "danger": RedisText.danger(of: line).map { $0 as Any } ?? NSNull(),
                    "subject": DatabaseKind.redis.subject(of: line).map { $0 as Any } ?? NSNull(),
                ]
                return SharedAnswers.Case(["line": line], answer)
            })
    }

    func testAKeyAsALineWritesIt() {
        let keys = ["user:1", "a b", "", "it's", "a\"b", "back\\slash", "tab\tx", "nbsp\u{00A0}x", "é😀", "line\nx"]
        SharedAnswers.check("database", "redis-quoted", keys.map { SharedAnswers.Case(["key": $0], RedisProtocol.quoted($0)) })
    }

    func testAConsolesCommands() {
        let texts = ["GET a\n\n# a note\nHGETALL b\n", "", "\n\n", "  GET a  \r\nSET b 1\rDEL c\u{2028}PING", "# only\n  #also", "GET é\nGET 😀"]
        var cases: [SharedAnswers.Case] = []
        for text in texts {
            let ns = text as NSString
            var at: [Any] = []
            for caret in 0...(ns.length + 1) {
                at.append(RedisText.statement(at: caret, in: text).map { [$0.location, $0.length] as Any } ?? NSNull())
            }
            cases.append(
                SharedAnswers.Case(["text": text], ["statements": RedisText.statements(in: text).map { [$0.location, $0.length] }, "at": at]))
        }
        SharedAnswers.check("database", "redis-statements", cases)
    }

    func testRESP() {
        let replies = [
            "+OK\r\n", "-ERR nope\r\n", ":42\r\n", ":-7\r\n", ":x\r\n", "$5\r\nhello\r\n", "$5\r\nhel", "$-1\r\n", "$0\r\n\r\n", "*2\r\n:1\r\n",
            "*2\r\n$1\r\na\r\n:2\r\n", "*-1\r\n", "*0\r\n", "?x\r\n", "", "+OK", "*1\r\n*1\r\n+deep\r\n", "$2\r\n\u{FF}a\r\n", "$x\r\n", "*x\r\n",
            "+OK\r\n+NEXT\r\n", "$3\r\nab\r\n\r\n", ":9223372036854775808\r\n", "+caf\u{E9}\r\n",
        ]
        SharedAnswers.check(
            "database", "redis-resp",
            replies.map { reply in
                let bytes = Array(reply.utf8)
                let answer: Any
                do {
                    if let (value, used) = try RedisProtocol.decode(bytes) {
                        answer = ["value": Self.json(value), "used": used, "text": value.text.map { $0 as Any } ?? NSNull()]
                    } else {
                        answer = NSNull()
                    }
                } catch {
                    answer = ["error": "\(error)"]
                }
                return SharedAnswers.Case(["bytes": bytes.map(Int.init)], answer)
            })
        let commands = [["SET", "k", "a b"], [], ["GET", "é"], ["", "x\r\ny"]]
        SharedAnswers.check(
            "database", "redis-encode",
            commands.map { SharedAnswers.Case(["arguments": $0], Array(RedisProtocol.encode($0)).map(Int.init)) })
    }

    static func json(_ value: RedisValue) -> Any {
        switch value {
        case .simple(let text): ["simple": text]
        case .error(let text): ["error": text]
        case .integer(let n): ["integer": n]
        case .bulk(let data): ["bulk": data.map { Array($0).map(Int.init) as Any } ?? NSNull()]
        case .array(let items): ["array": items.map { $0.map(json) as Any } ?? NSNull()]
        }
    }

    static func value(_ json: Any) -> RedisValue {
        guard let object = json as? [String: Any], let (key, inner) = object.first else { return .simple("") }
        switch key {
        case "simple": return .simple(inner as? String ?? "")
        case "error": return .error(inner as? String ?? "")
        case "integer": return .integer(inner as? Int ?? 0)
        case "bulk": return .bulk((inner as? [Int]).map { Data($0.map(UInt8.init)) })
        default: return .array((inner as? [Any]).map { $0.map(value) })
        }
    }

    func testARepliesRows() {
        func bulk(_ text: String) -> Any { ["bulk": Array(text.utf8).map(Int.init)] }
        let asks: [([String], Any)] = [
            (["HGETALL", "u"], ["array": [bulk("name"), bulk("Ada"), bulk("age"), bulk("36")]]),
            (["HGETALL", "u"], ["array": [bulk("odd")]]),
            (["ZRANGE", "z", "0", "-1", "withscores"], ["array": [bulk("a"), bulk("1"), bulk("b"), bulk("2")]]),
            (["SCAN", "0"], ["array": [bulk("17"), ["array": [bulk("k"), bulk("l")]]]]),
            (["SCAN", "0"], ["array": [bulk("0"), ["array": [bulk("k")]]]]),
            (["HSCAN", "h", "0"], ["array": [bulk("0"), ["array": [bulk("f"), bulk("v")]]]]),
            (["ZSCAN", "z", "0"], ["array": [bulk("3"), ["array": [bulk("m"), bulk("1.5")]]]]),
            (["LRANGE", "l", "0", "-1"], ["array": [bulk("x"), bulk("y"), bulk("z")]]),
            (["GET", "k"], ["error": "ERR wrong number"]), (["SET", "k", "v"], ["simple": "OK"]), (["INCR", "k"], ["integer": 5]),
            (["GET", "k"], ["bulk": NSNull()]), (["GET", "k"], ["bulk": [0x61, 0xFF, 0x5C, 0x0A]]), (["KEYS", "*"], ["array": NSNull()]),
            (["INFO"], ["bulk": Array("# Server\r\nredis_version:7.2.4\r\nos:Linux\r\n\r\n# Keyspace\r\ndb0:keys=3,expires=1\r\nodd line\r\n".utf8).map(Int.init)]),
            (["XRANGE", "s", "-", "+"], ["array": [["array": [bulk("1-0"), ["array": [bulk("f"), bulk("v"), bulk("g"), bulk("w")]]]], bulk("odd")]]),
            (["HRANDFIELD", "h", "2", "WITHVALUES"], ["array": [bulk("f"), bulk("v")]]), (["CONFIG", "GET", "max*"], ["array": [bulk("a"), bulk("b")]]),
            (["MGET", "a", "b"], ["array": [bulk("1"), ["bulk": NSNull()], ["integer": 3], ["array": [bulk("in")]]]]),
        ]
        var cases: [SharedAnswers.Case] = []
        for (command, reply) in asks {
            for limit in [1, 10] {
                let answer: Any
                do {
                    let result = try RedisResult.result(of: command, reply: Self.value(reply), limit: limit)
                    answer = [
                        "columns": result.columns, "types": result.types, "rows": result.rows.map { $0.map { $0.map { $0 as Any } ?? NSNull() } },
                        "truncated": result.truncated, "message": result.message.map { $0 as Any } ?? NSNull(),
                    ]
                } catch {
                    answer = ["error": error.localizedDescription]
                }
                cases.append(SharedAnswers.Case(["command": command, "reply": reply, "limit": limit], answer))
            }
        }
        SharedAnswers.check("database", "redis-result", cases)
        let infos = ["# Keyspace\r\ndb0:keys=3,expires=1,avg_ttl=0\r\ndb4:keys=1,expires=0\r\n", "db1:expires=0\ndbx:keys=1\ndb2:keys=x\n", ""]
        SharedAnswers.check(
            "database", "redis-keyspace",
            infos.map { info in SharedAnswers.Case(["info": info], RedisResult.keyspace(info).map { [$0.db, $0.keys] }) })
    }

    func testRedisCompletion() {
        let keys = ["user:1", "user:2", "orders", "a b", "user:10"]
        let befores = [
            "hge", "HGETALL us", "SELECT ", "HSET user:1 na", "", "G", "GET ", "GET user:1", "get user", "# GET", "GET \"us", "SCAN ", "x", "GET\nHGE",
            "UNKNOWN us", "GET a", "VIEW ", "GET  us",
        ]
        SharedAnswers.check(
            "database", "redis-completion",
            befores.map { before in
                let answer = RedisCompletion.complete(before, keys: keys).map {
                    ["typed": $0.typed, "candidates": $0.candidates.map(candidate)] as Any
                }
                return SharedAnswers.Case(["before": before, "keys": keys], answer ?? NSNull())
            })
    }
}
