import XCTest

@testable import OvertermDatabase

/// Kafka Connect's console and its REST API's answers, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseConnectAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static func describe(_ command: ConnectText.Command) -> Any {
        switch command {
        case .info: return "info"
        case .connectors: return "connectors"
        case .plugins: return "plugins"
        case .status(let n): return ["status": n]
        case .config(let n): return ["config": n]
        case .pause(let n): return ["pause": n]
        case .resume(let n): return ["resume": n]
        case .delete(let n): return ["delete": n]
        case .restart(let n, let task, let failed): return ["restart": [n, task.map { $0 as Any } ?? NSNull(), failed]]
        case .create(let n, let config): return ["create": [n, config]]
        case .update(let n, let set, let remove): return ["update": [n, set, remove]]
        case .replace(let n, let config): return ["replace": [n, config]]
        case .diff(let inner): return ["diff": describe(inner)]
        }
    }

    func testTheConsole() {
        let statements = [
            "INFO", "info x", "CONNECTORS", "PLUGINS", "STATUS orders-sink", "STATUS \"my sink\"", "STATUS", "CONFIG s", "PAUSE s", "RESUME s", "DELETE s", "DELETE s now",
            "RESTART s", "RESTART s FAILED", "RESTART s TASK 2", "RESTART s TASK -1", "RESTART s NOW", "CREATE s {\"connector.class\": \"x\", \"tasks.max\": 2, \"on\": true}",
            "CREATE {\"name\": \"s\", \"config\": {\"a\": \"b\"}}", "CREATE {\"name\": \"\"}", "CREATE s {\"name\": \"s\", \"config\": {\"a\": \"1\"}}",
            "CREATE s {\"config\": {\"a\": \"1\"}, \"x\": 1, \"y\": 2}", "CREATE s", "CREATE s [1]", "CREATE s {\"a\": [1]}", "CREATE s {\"a\": {\"b\": 1}}",
            "CREATE s {\"password\": \"••••••\"}", "CREATE s {\"n\": null, \"a\": \"1\"}", "UPDATE s {\"tasks.max\": \"2\", \"old\": null}", "UPDATE s {}",
            "UPDATE s {\"x\": null}", "REPLACE s {\"connector.class\": \"y\"}", "DIFF UPDATE s {\"a\": \"1\"}", "DIFF STATUS s", "DIFF", "SELECT 1", "", "STATUS s{",
            "CREATE s{\"a\": \"1\"}\n", "CREATE s {\n  \"a\": \"1/2\"\n}",
        ]
        SharedAnswers.check(
            "database", "console-connect",
            statements.map { statement in
                let parsed: Any
                do {
                    parsed = Self.describe(try ConnectText.parse(statement))
                } catch let problem as ConnectText.Problem {
                    parsed = ["problem": problem.message]
                } catch {
                    parsed = ["problem": "\(error)"]
                }
                let answer: [String: Any] = [
                    "command": parsed, "spelled": (try? ConnectText.parse(statement)).map { ConnectText.statement($0) as Any } ?? NSNull(),
                    "verb": ConnectText.verb(of: statement), "only-reads": ConnectText.onlyReads(statement), "danger": orNull(ConnectText.danger(of: statement)),
                    "preview": orNull(ConnectText.preview(of: statement)), "note": orNull(ConnectText.previewNote(of: statement)),
                    "typed": orNull(ConnectText.typedName(of: statement)), "subject": orNull(ConnectText.subject(of: statement)),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let texts = ["CONNECTORS\nCREATE s {\n  \"a\": \"b\"\n}\n# c\nSTATUS s\n\nINFO", "", "loose\nPAUSE s", "CREATE{\"name\": \"x\"}"]
        SharedAnswers.check(
            "database", "connect-statements", texts.map { SharedAnswers.Case(["text": $0], ConnectText.statements(in: $0).map { [$0.location, $0.length] }) })
        let names = ["orders", "my sink", "", "a{b", "a\"b\\c"]
        SharedAnswers.check(
            "database", "connect-names",
            names.map {
                SharedAnswers.Case(
                    ["name": $0],
                    [
                        "quoted": ConnectText.quoted($0), "browse": orNull(ConnectText.browse(CatalogTable(schema: "connectors", name: $0))),
                        "other": orNull(ConnectText.browse(CatalogTable(schema: "plugins", name: $0))),
                    ])
            })
    }

    func testChangesAndValues() {
        let old = ["a": "1", "password": "x", "url": "http://u:p@h", "gone": "g", "secret.key": "s1"]
        let new = ConnectText.merged(old, set: ["a": "2", "secret.key": "s2", "fresh": "f"], remove: ["gone", "missing"])
        let diff = ConnectText.changes(from: old, to: new, connector: "s")
        let same = ConnectText.changes(from: old, to: old, connector: "s")
        let one = ConnectText.changes(from: ["a": "1"], to: ["a": "2"], connector: "s")
        var rows: [SharedAnswers.Case] = []
        for (name, result) in [("diff", diff), ("same", same), ("one", one)] {
            rows.append(
                SharedAnswers.Case(
                    ["changes": name],
                    [
                        "columns": result.columns, "rows": result.rows.map { $0.map(orNull) }, "message": orNull(result.message),
                        "preview": ConnectText.previewText(result), "merged": name == "diff" ? new : [:],
                    ]))
        }
        let many = QueryResult(columns: ["key", "old", "new"], rows: (0..<52).map { ["k\($0)", $0 == 0 ? nil : "o", $0 == 1 ? nil : "n"] })
        rows.append(SharedAnswers.Case(["changes": "many"], ["preview": ConnectText.previewText(many)]))
        rows.append(SharedAnswers.Case(["changes": "other"], ["preview": ConnectText.previewText(QueryResult(message: "said"))]))
        SharedAnswers.check("database", "connect-changes", rows)
        let values = [
            ("password", "hunter"), ("database.password", "${file:/x:p}"), ("sasl.jaas.config", "x"), ("connection.url", "jdbc:postgresql://u:pw@h/db"), ("plain", "v"),
            ("api.key", ""),
        ]
        SharedAnswers.check("database", "connect-shown", values.map { SharedAnswers.Case(["key": $0.0, "value": $0.1], ConnectText.shown($0.0, $0.1)) })
    }

    func testTheAnswers() {
        func check(_ name: String, _ texts: [String], _ read: (Data) throws -> QueryResult) {
            SharedAnswers.check(
                "database", name,
                texts.map { text in
                    let answer: Any
                    do {
                        let r = try read(Data(text.utf8))
                        answer = ["columns": r.columns, "types": r.types, "rows": r.rows.map { $0.map(orNull) }, "message": orNull(r.message)]
                    } catch let problem as ConnectText.Problem {
                        answer = ["problem": problem.message]
                    } catch {
                        answer = ["problem": "\(error)"]
                    }
                    return SharedAnswers.Case(["data": text], answer)
                })
        }
        check("connect-info", [#"{"version": "3.8.0", "commit": "abc", "kafka_cluster_id": "k", "extra": 1}"#, "[]", "x"], ConnectText.info)
        let statuses = [
            #"{"name": "s", "type": "sink", "connector": {"state": "RUNNING", "worker_id": "w:8083"}, "tasks": [{"id": 1, "state": "FAILED", "worker_id": "w", "trace": "boom\nat x http://u:pw@h"}, {"id": 0, "state": "RUNNING"}]}"#,
            #"{"name": "s", "connector": {"state": "FAILED", "trace": "bad"}, "tasks": []}"#, #"{"nope": 1}"#, "x",
        ]
        check("connect-status", statuses, ConnectText.status)
        check("connect-config", [#"{"connector.class": "x", "connection.password": "pw", "topics": "a", "url": "http://u:p@h", "n": 3}"#, "{}", "[1]"], ConnectText.config)
        check("connect-plugins", [#"[{"class": "z.Sink", "type": "sink", "version": "1.0"}, {"class": "a.Source", "type": "source", "version": 2}]"#, "{}"], ConnectText.plugins)
        let lists = [
            #"{"s2": {"status": {"type": "source", "connector": {"state": "PAUSED", "worker_id": "w"}, "tasks": [{"id": 0, "state": "RUNNING"}, {"id": 1, "state": "FAILED", "trace": "first\nsecond"}]}, "info": {"config": {"connector.class": "C"}, "type": "source"}}, "s1": {"info": {"type": "sink"}}}"#,
            #"["b", "a"]"#, #"[1]"#, "x",
        ]
        SharedAnswers.check(
            "database", "connect-connectors",
            lists.map { text in
                let answer: Any
                do {
                    let list = try ConnectText.connectors(Data(text.utf8))
                    let r = ConnectText.connectorRows(list)
                    answer = ["rows": r.rows.map { $0.map(orNull) }, "details": list.map(\.detail)]
                } catch let problem as ConnectText.Problem {
                    answer = ["problem": problem.message]
                } catch {
                    answer = ["problem": "\(error)"]
                }
                return SharedAnswers.Case(["data": text], answer)
            })
        let starting = ConnectText.starting("my sink")
        SharedAnswers.check("database", "connect-starting", [SharedAnswers.Case(["name": "my sink"], ["rows": starting.rows.map { $0.map(orNull) }, "message": orNull(starting.message)])])
    }
}
