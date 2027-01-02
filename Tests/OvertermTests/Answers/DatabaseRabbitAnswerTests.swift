import XCTest

@testable import OvertermDatabase

/// RabbitMQ's console and the management API's answers, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseRabbitAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private func command(_ statement: String) -> Any {
        do {
            switch try RabbitText.parse(statement) {
            case .use(let vhost): return ["use": vhost]
            case .peek(let queue, let count): return ["peek": [queue, count.map { $0 as Any } ?? NSNull()]]
            case .publish(let exchange, let key, let payload): return ["publish": [exchange, key, payload]]
            case .purge(let queue): return ["purge": queue]
            case .api(let method, let path, let body): return ["api": [method, path, orNull(body)]]
            }
        } catch let problem as RabbitText.Problem {
            return ["problem": problem.message]
        } catch {
            return ["problem": "\(error)"]
        }
    }

    func testTheConsole() {
        let statements = [
            "USE /", "use \"my vhost\"", "USE", "USE a b", "PEEK orders", "PEEK orders 5", "PEEK \"a \\\"q\\\" b\" 3", "PEEK orders 0", "PEEK orders x",
            "PEEK orders 5 6", "PEEK", "PUBLISH amq.default orders {\"id\": 1}", "PUBLISH \"\" key  two  spaces", "PUBLISH ex", "PUBLISH ex key", "PUBLISH ex key\tpayload",
            "PURGE orders", "PURGE", "PURGE a b", "GET /api/queues/%2F?columns=name", "get /api/overview", "GET /queues", "GET /api/a b", "GET /api",
            "PUT /api/queues/%2F/q\n{\"durable\": true}", "POST /api/exchanges/%2F/x/publish\n  {}  \n", "DELETE /api/queues/%2F/q", "GET /api/users",
            "GET /api/users/guest", "GET /api/definitions?x=1", "GET /api/parameters/shovel", "GET /api/usersx", "LIST", "", "  # comment",
            "PEEK \"open", "USE \"\"", "PUBLISH ex key payload\nsecond line", "GET /api/x\r\nbody",
        ]
        SharedAnswers.check(
            "database", "console-rabbit",
            statements.map { statement in
                let answer: [String: Any] = [
                    "command": command(statement), "verb": RabbitText.verb(of: statement), "only-reads": RabbitText.onlyReads(statement),
                    "agent-reads": RabbitText.agentReads(statement), "danger": orNull(RabbitText.danger(of: statement)),
                    "subject": orNull(RabbitText.subject(of: statement)),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let texts = [
            "USE /\nPEEK q\n\nPUBLISH ex key {\n  \"a\": 1\n}\n# note\nGET /api/x\nmore\n", "", "  \n\t\n", "PUBLISH a b c\r\nnext\r\nPEEK q",
            "loose line\nanother\nPURGE q", "GET /api/x\u{2028}PEEK q",
        ]
        SharedAnswers.check(
            "database", "rabbit-statements",
            texts.map { SharedAnswers.Case(["text": $0], RabbitText.statements(in: $0).map { [$0.location, $0.length] }) })
        let names = ["orders", "my queue", "", "#hash", "a\"b", "back\\slash", "é", "/", "tab\tx"]
        SharedAnswers.check(
            "database", "rabbit-names",
            names.map { name in
                SharedAnswers.Case(
                    ["name": name],
                    [
                        "quoted": RabbitText.quoted(name), "segment": RabbitText.segment(name), "exchange": RabbitText.exchangeName(name),
                        "browse-queue": RabbitText.browse(CatalogTable(schema: "/", name: name), limit: 500),
                        "browse-exchange": RabbitText.browse(CatalogTable(schema: name, name: "exchange:" + name), limit: 5),
                    ])
            })
    }

    func testTheAnswers() {
        let queues = [
            #"{"name": "q", "type": "quorum", "messages_ready": 3, "messages_unacknowledged": 2, "consumers": 1, "state": "flow"}"#,
            #"{"name": "q", "type": "classic", "messages_ready": 0, "consumers": 2, "state": "running"}"#, "{}",
        ]
        SharedAnswers.check(
            "database", "rabbit-queues",
            queues.map { text in
                SharedAnswers.Case(["queue": text], RabbitText.queueDetail((try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any] ?? [:]))
            })
        let bindings =
            #"[{"source": "ex", "destination": "q", "destination_type": "queue", "routing_key": "k"}, {"source": "", "destination": "q"}, {"source": "ex", "destination": "ex2", "destination_type": "exchange", "routing_key": ""}, {"destination": "x"}]"#
        let parsed = (try? JSONSerialization.jsonObject(with: Data(bindings.utf8))) as? [[String: Any]] ?? []
        SharedAnswers.check(
            "database", "rabbit-bindings",
            [SharedAnswers.Case(["bindings": bindings], RabbitText.bindingColumns(parsed).map { [$0.table, $0.name, $0.type] })])
        let peeks = [
            #"[{"payload": "hello", "payload_encoding": "string", "routing_key": "k", "exchange": "", "redelivered": true, "payload_bytes": 5, "properties": {"headers": {"a": 1}, "content_type": "text/plain"}, "message_count": 7}, {"payload": "AAE=", "payload_encoding": "base64", "properties": {"headers": {}}, "message_count": 6}]"#,
            "[]", #"{"not": "a list"}"#, "[1]",
        ]
        var cases: [SharedAnswers.Case] = []
        for text in peeks {
            for limit in [1, 10] {
                let answer: Any
                do {
                    let result = try RabbitText.messages(Data(text.utf8), limit: limit)
                    answer = ["columns": result.columns, "types": result.types, "rows": result.rows.map { $0.map(orNull) }, "truncated": result.truncated]
                } catch let problem as RabbitText.Problem {
                    answer = ["problem": problem.message]
                } catch {
                    answer = ["problem": "not JSON"]
                }
                cases.append(SharedAnswers.Case(["data": text, "limit": limit], ["messages": answer, "ready": RabbitText.readyCount(Data(text.utf8)).map { $0 as Any } ?? NSNull()]))
            }
        }
        SharedAnswers.check("database", "rabbit-messages", cases)
        let answers = [
            #"[{"zeta": 1, "name": "q", "vhost": "/", "messages": 3, "extra": {"b": 2, "a": [1, "x"]}}, {"name": "r", "node": "n@h"}]"#,
            #"{"items": [{"name": "a"}], "page": 1, "page_count": 4}"#, #"{"rabbitmq_version": "3.13.0", "cluster_name": "c", "nested": {"x": null}}"#,
            #"["a", 1, true]"#, #"[{"a": 1}, 2]"#, "42", "\"text\"", "", "[]", "not json",
        ]
        var rows: [SharedAnswers.Case] = []
        for text in answers {
            for limit in [1, 10] {
                let answer: Any
                do {
                    let result = try RabbitText.rows(Data(text.utf8), limit: limit)
                    answer = [
                        "columns": result.columns, "types": result.types, "rows": result.rows.map { $0.map(orNull) }, "truncated": result.truncated,
                        "message": orNull(result.message),
                    ]
                } catch {
                    answer = ["error": true]
                }
                rows.append(SharedAnswers.Case(["data": text, "limit": limit], answer))
            }
        }
        SharedAnswers.check("database", "rabbit-rows", rows)
        let refusals = [
            (#"{"error": "not_found", "reason": "Object Not Found"}"#, 404), (#"{"error": "same", "reason": "same"}"#, 400), (#"{"message": "m"}"#, 500),
            ("plain text\n", 502), ("", 503), (#"{"reason": ""}"#, 400),
        ]
        SharedAnswers.check(
            "database", "rabbit-said",
            refusals.map { SharedAnswers.Case(["data": $0.0, "status": $0.1], RabbitText.said(Data($0.0.utf8), status: $0.1)) })
    }
}
