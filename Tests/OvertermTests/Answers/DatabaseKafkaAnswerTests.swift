import XCTest

@testable import OvertermDatabase

/// Kafka's console, for the Rust side (`SharedAnswers`, docs/rust-answers.md).
/// Times here say their zone: one without is local, which differs by machine.
final class DatabaseKafkaAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static func describe(_ command: KafkaText.Command) -> Any {
        func n(_ value: Int32?) -> Any { value.map { $0 as Any } ?? NSNull() }
        switch command {
        case .topics: return ["topics": true]
        case .groups: return ["groups": true]
        case .describe(let t): return ["describe": t]
        case .lag(let g): return ["lag": g]
        case .configs(let t): return ["configs": t]
        case .deleteTopic(let t): return ["delete": t]
        case .peek(let topic, let count, let partition, let from):
            let start: Any =
                switch from {
                case .newest: "newest"
                case .beginning: "beginning"
                case .offset(let o): ["offset": o]
                }
            return ["peek": [topic, count, n(partition), start]]
        case .tail(let topic, let partition, let from): return ["tail": [topic, n(partition), tail(from)]]
        case .publish(let topic, let partition, let key, let value): return ["publish": [topic, n(partition), key.map { $0 as Any } ?? NSNull(), value]]
        case .createTopic(let t): return ["create": [t.name, t.partitions, t.replication, t.configs.map { [$0.0, $0.1] }]]
        case .alterTopic(let topic, let changes):
            return [
                "alter": [
                    topic,
                    changes.map { change -> [String] in
                        switch change {
                        case .set(let k, let v): ["set", k, v]
                        case .reset(let k): ["reset", k]
                        }
                    },
                ]
            ]
        case .resetOffsets(let group, let topic, let to, let execute):
            let target: Any =
                switch to {
                case .earliest: "earliest"
                case .latest: "latest"
                case .timestamp(let ms): ["timestamp": ms]
                case .offset(let o): ["offset": o]
                }
            return ["reset": [group, topic.map { $0 as Any } ?? NSNull(), target, execute]]
        }
    }

    static func tail(_ start: KafkaTail.Start) -> Any {
        switch start {
        case .latest: "latest"
        case .beginning: "beginning"
        case .offset(let o): ["offset": o]
        case .time(let ms): ["time": ms]
        case .ago(let s): ["ago": s]
        }
    }

    func testTheConsole() {
        let statements = [
            "TOPICS", "topics extra", "GROUPS", "DESCRIBE orders", "DESCRIBE \"my topic\"", "DESCRIBE", "LAG billing", "LAG", "CONFIGS orders", "PEEK orders",
            "PEEK orders 5 PARTITION 2 FROM BEGINNING", "PEEK orders PARTITION 0 FROM 42", "PEEK orders FROM 42", "PEEK orders 5000", "PEEK orders 0", "PEEK orders PARTITION -1",
            "PEEK orders FROM x", "TAIL orders", "TAIL orders PARTITION 1 FROM BEGINNING", "TAIL orders FROM -15m", "TAIL orders FROM -2h", "TAIL orders FROM -0m",
            "TAIL orders FROM -400d", "TAIL orders FROM 2026-12-05T10:00Z", "TAIL orders FROM \"2026-12-05 10:00:00+03:00\"", "TAIL orders FROM 42",
            "TAIL orders PARTITION 0 FROM 42", "TAIL orders FROM nope", "TAIL orders LIMIT 5", "PUBLISH orders {\"id\": 1}", "PUBLISH orders PARTITION 2 KEY k1 hello world",
            "PUBLISH orders KEY \"a key\" multi\nline value\n", "PUBLISH orders", "PUBLISH orders KEY", "PUBLISH \"x y\"   value",
            "CREATE TOPIC orders PARTITIONS 3 REPLICATION 1 CONFIG retention.ms=1",
            "CREATE TOPIC bad/name", "CREATE TOPIC ..", "CREATE TABLE x", "CREATE TOPIC t PARTITIONS 0", "CREATE TOPIC t CONFIG novalue", "CREATE TOPIC t WHATEVER",
            "ALTER TOPIC orders SET retention.ms=3600000 RESET cleanup.policy", "ALTER TOPIC orders\nRESET retention.ms", "ALTER TOPIC orders", "ALTER TOPIC orders SET a=1 SET a=2",
            "ALTER TOPIC orders RESET a=1", "ALTER TOPIC orders x", "DELETE TOPIC orders", "DELETE TOPIC orders now", "RESET OFFSETS billing TO EARLIEST",
            "RESET OFFSETS billing TOPIC orders TO LATEST EXECUTE", "RESET OFFSETS billing TO TIMESTAMP 2026-12-01T09:00:00Z", "RESET OFFSETS billing TO TIMESTAMP 1700000000000",
            "RESET OFFSETS billing TO OFFSET 42 EXECUTE", "RESET OFFSETS billing TO OFFSET -1", "RESET OFFSETS billing TO NOWHERE", "RESET OFFSETS TO EARLIEST",
            "RESET OFFSETS billing TO EARLIEST NOW", "RESET GROUPS x", "SELECT 1", "", "DESCRIBE \"unclosed", "DESCRIBE " + String(repeating: "x", count: 250),
            "PUBLISH t PARTITION 1 KEY \"k \\\"q\\\"\" v",
        ]
        SharedAnswers.check(
            "database", "console-kafka",
            statements.map { statement in
                let parsed: Any
                do {
                    parsed = Self.describe(try KafkaText.parse(statement))
                } catch let problem as KafkaText.Problem {
                    parsed = ["problem": problem.message]
                } catch {
                    parsed = ["problem": "\(error)"]
                }
                let spelled = (try? KafkaText.parse(statement)).map { KafkaText.statement($0) as Any } ?? NSNull()
                let answer: [String: Any] = [
                    "command": parsed, "spelled": spelled, "verb": KafkaText.verb(of: statement), "only-reads": KafkaText.onlyReads(statement),
                    "preview": orNull(KafkaText.preview(of: statement)), "note": orNull(KafkaText.previewNote(of: statement)), "danger": orNull(KafkaText.danger(of: statement)),
                    "typed": orNull(KafkaText.typedName(of: statement)), "subject": orNull(KafkaText.subject(of: statement)),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let texts = [
            "TOPICS\nPUBLISH t {\n  \"a\": 1\n}\n# x\nALTER TOPIC t SET a=1\nRESET b\nRESET OFFSETS g TO EARLIEST\n\nGROUPS", "", "  PEEK t  \r\n  more", "loose\nTOPICS",
        ]
        SharedAnswers.check(
            "database", "kafka-statements", texts.map { SharedAnswers.Case(["text": $0], KafkaText.statements(in: $0).map { [$0.location, $0.length] }) })
    }

    func testTimesAndValues() {
        let times = [
            "1700000000000", "-5", "2026-12-01", "2026-12-01T09:00:00", "2026-12-01T09:00:00Z", "2026-12-01T09:00:00.5+03:00", "2026-12-01T09:00:00.123Z",
            "2026-12-01T09:00Z", "2026-02-30T00:00:00Z", "2026-12-01 09:00:00Z", "2026-12-01T09:00:00+0300", "2026-12-01t09:00:00z", "2026-12-01T25:00:00Z", "x", "",
            "2026-13-01",
        ]
        SharedAnswers.check(
            "database", "kafka-milliseconds", times.map { SharedAnswers.Case(["text": $0], KafkaText.milliseconds($0).map { $0 as Any } ?? NSNull()) })
        let zone = TimeZone(secondsFromGMT: 3 * 3600)!
        let words = [
            "BEGINNING", "earliest", "latest", "NOW", "42", "-30s", "-15m", "-2h", "-1d", "-367d", "-0s", "2026-12-05", "2026-12-05T10:00", "2026-12-05 10:00:00",
            "2026-12-05T10:00:00.1234Z", "2026-12-05T10:00-05:30", "2026-02-30", "2026-12-05T10:00+2500", " 7 ", "soon",
        ]
        SharedAnswers.check(
            "database", "kafka-tail-start",
            words.map { word in
                let start = KafkaTail.start(word, timeZone: zone)
                return SharedAnswers.Case(
                    ["word": word],
                    start.map { ["start": Self.tail($0), "spelled": orNull($0.spelled), "said": $0.said] as Any } ?? NSNull())
            })
        let values: [([UInt8]?, Int?, Int)] = [
            (Array("hello".utf8), nil, 50_000), (Array("hello world".utf8), nil, 5), (Array("héllo".utf8).dropLast(1).map { $0 }, 10, 50), ([0, 1, 2], nil, 50),
            (Array(repeating: 0xFF, count: 40), nil, 50), (nil, nil, 50), ([], nil, 50), (Array("tab\tok\n".utf8), nil, 50), (Array("abc".utf8), 100, 50),
            (Array("e\u{301}xyz".utf8), nil, 2),
        ]
        SharedAnswers.check(
            "database", "kafka-values",
            values.map { bytes, size, cut in
                SharedAnswers.Case(
                    ["bytes": bytes.map { $0.map(Int.init) as Any } ?? NSNull(), "size": size.map { $0 as Any } ?? NSNull(), "cut": cut],
                    orNull(KafkaText.text(bytes, size: size, cut: cut)))
            })
        let previews = [
            QueryResult(
                columns: ["topic", "partition", "current", "new"], rows: (0..<52).map { ["t", "\($0)", $0 == 1 ? nil : "\($0)", "\($0 + 10)"] }),
            QueryResult(message: "No partitions."), QueryResult(columns: ["a"], rows: [["x"]]),
        ]
        SharedAnswers.check(
            "database", "kafka-preview",
            previews.enumerated().map { index, result in SharedAnswers.Case(["preview": index], KafkaText.previewText(result)) })
        let names = ["orders", "my topic", "", "a\"b", "back\\slash"]
        SharedAnswers.check(
            "database", "kafka-names",
            names.map { name in
                SharedAnswers.Case(
                    ["name": name],
                    [
                        "quoted": KafkaText.quoted(name), "topic": KafkaText.browse(CatalogTable(schema: "topics", name: name), limit: 5000),
                        "group": KafkaText.browse(CatalogTable(schema: "groups", name: name), limit: 5),
                    ])
            })
    }
}
