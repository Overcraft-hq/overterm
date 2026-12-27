import XCTest

@testable import OvertermDatabase

/// ksqlDB's console and its REST API's answers, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseKsqlAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    func testTheConsole() {
        let statements = [
            "SHOW STREAMS;", "show tables", "LIST TOPICS;", "DESCRIBE orders;", "DESCRIBE EXTENDED orders;", "EXPLAIN CTAS_X_1;", "SELECT * FROM t WHERE id = 1;",
            "SELECT * FROM s EMIT CHANGES LIMIT 5;", "select * from s emit\n changes", "PRINT 'orders' FROM BEGINNING LIMIT 3;", "TERMINATE CSAS_Y_2;", "TERMINATE ALL;",
            "TERMINATE", "DROP STREAM s;", "DROP TABLE t DELETE TOPIC;", "CREATE STREAM s (id INT) WITH (kafka_topic='t');", "CREATE OR REPLACE TABLE t AS SELECT 1;",
            "INSERT INTO s VALUES (1);", "-- a note\n\n  -- another\nSHOW QUERIES;", "SHOW STREAMS; DROP STREAM s;", "", ";;", "SELECT `odd name` FROM `My Table`;",
            "PRINT \"quoted\";", "SELECT * FROM t, u",
        ]
        SharedAnswers.check(
            "database", "console-ksql",
            statements.map { statement in
                let answer: [String: Any] = [
                    "body": KsqlText.body(statement), "verb": KsqlText.verb(of: statement), "only-reads": KsqlText.onlyReads(statement),
                    "agent-reads": KsqlText.agentReads(statement), "query": KsqlText.isQuery(statement), "push": KsqlText.isPush(statement),
                    "danger": orNull(KsqlText.danger(of: statement)), "subject": orNull(KsqlText.subject(of: statement)),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let rows = [("streams", "ORDERS"), ("tables", "my table"), ("queries", "CTAS_1"), ("topics", "it's"), ("other", "x"), ("streams", "_A1")]
        SharedAnswers.check(
            "database", "ksql-tree",
            rows.map { schema, name in
                let table = CatalogTable(schema: schema, name: name)
                return SharedAnswers.Case(
                    ["schema": schema, "name": name],
                    [
                        "browse": orNull(KsqlText.browse(table, limit: 500)), "show": orNull(KsqlText.show(schema)), "title": KsqlText.browseTitle(table),
                        "identifier": KsqlText.identifier(name),
                    ])
            })
    }

    func testTheAnswers() {
        let answers = [
            #"[{"@type": "streams", "streams": [{"name": "Z", "topic": "z", "keyFormat": "KAFKA", "valueFormat": "JSON", "isWindowed": false}, {"name": "A", "topic": "a", "valueFormat": "AVRO", "isWindowed": true}], "warnings": [{"message": "careful"}]}]"#,
            #"[{"@type": "queries", "queries": [{"id": "CTAS_1", "queryType": "PERSISTENT", "statusCount": {"RUNNING": 2, "ERROR": 1}, "sinks": ["T"], "sinkKafkaTopics": ["t"], "queryString": "CREATE …"}, {"id": "q2", "state": "RUNNING", "sinks": [1]}]}]"#,
            #"[{"@type": "kafka_topics", "topics": [{"name": "b", "replicaInfo": [1, 1, 1]}, {"name": "a", "replicaInfo": []}]}]"#,
            #"[{"@type": "properties", "properties": [{"name": "ksql.schema.registry.url", "scope": "KSQL", "value": "http://u:secret@r:8081"}, {"name": "sasl.jaas.password", "value": "hunter"}, {"name": "x", "value": ""}]}]"#,
            #"[{"@type": "sourceDescription", "sourceDescription": {"name": "ORDERS", "type": "STREAM", "topic": "orders", "keyFormat": "KAFKA", "valueFormat": "JSON", "fields": [{"name": "ID", "schema": {"type": "INTEGER"}, "type": "KEY"}, {"name": "V", "schema": {"type": "STRING"}}], "readQueries": [{"id": "CSAS_1"}], "writeQueries": [{"id": "CTAS_2"}]}}]"#,
            #"[{"@type": "queryDescription", "queryDescription": {"id": "Q1", "state": "RUNNING", "statementText": "SELECT", "fields": [], "sources": ["A"], "sinks": ["B"]}}]"#,
            #"[{"@type": "currentStatus", "commandStatus": {"status": "SUCCESS", "message": "Stream created"}}]"#, #"[{"@type": "currentStatus", "commandStatus": {}}]"#,
            #"[{"@type": "function_names", "functions": [{"name": "ABS", "category": "MATHEMATICAL", "type": "SCALAR"}]}]"#,
            #"{"@type": "statement_error", "message": "line 1:1: mismatched input"}"#, #"{"@type": "generic_error"}"#,
            #"[{"@type": "odd", "statementText": "x", "b": 1, "a": {"k": [1]}}]"#, "[]", "not json", "[1]",
            #"[{"@type": "streams", "streams": [{"name": "S1", "topic": "t1", "valueFormat": "JSON"}]}, {"@type": "tables", "tables": [], "warnings": [{"message": "w2"}]}]"#,
        ]
        SharedAnswers.check(
            "database", "ksql-result",
            answers.map { text in
                let data = Data(text.utf8)
                let answer: Any
                do {
                    let result = try KsqlText.result(data)
                    answer = [
                        "columns": result.columns, "types": result.types, "rows": result.rows.map { $0.map(orNull) }, "message": orNull(result.message),
                        "sources": (result.columns.count >= 4 ? (try? KsqlText.sourceTables(data, schema: "tables")) ?? [] : []).map { [$0.name, $0.isView, $0.detail.map { $0 as Any } ?? NSNull()] },
                        "queries": (result.columns.count >= 4 ? (try? KsqlText.queryTables(data)) ?? [] : []).map { [$0.name, $0.detail.map { $0 as Any } ?? NSNull()] },
                        "topics": (result.columns.count >= 2 ? (try? KsqlText.topicTables(data)) ?? [] : []).map { [$0.name, $0.detail.map { $0 as Any } ?? NSNull()] },
                    ]
                } catch let problem as KsqlText.Problem {
                    answer = ["problem": problem.message]
                } catch {
                    answer = ["problem": "\(error)"]
                }
                return SharedAnswers.Case(["data": text], answer)
            })
        let extended =
            #"[{"@type": "source_descriptions", "sourceDescriptions": [{"name": "S", "fields": [{"name": "ID", "schema": {"type": "BIGINT"}, "type": "KEY"}, {"name": "V", "schema": {"type": "STRING"}}, {"schema": {}}]}, {"fields": []}]}]"#
        SharedAnswers.check(
            "database", "ksql-columns",
            [extended, "{}", "x"].map { text in
                SharedAnswers.Case(
                    ["data": text], ((try? KsqlText.sourceColumns(Data(text.utf8))) ?? []).map { [$0.table, $0.name, $0.type] })
            })
        let lines = [
            #"[{"header":{"queryId":"transient_1","schema":"`ID` BIGINT KEY, `NAME` STRING, `S` STRUCT<`A` INT, `B` STRING>, `D` DECIMAL(10, 2)"}},"#,
            #"{"row":{"columns":[1,"Ann",{"A":1,"B":"x"},null]}},"#, #"{"finalMessage":"Limit Reached"}]"#, #"{"errorMessage":{"message":"boom"}}"#,
            #"{"@type":"statement_error","message":"no such stream"}"#, "rowtime: 2024/01/01, key: 1, value: {\"a\":1}", "[", "]", "  ", #"{"other": 1}"#,
            #"{"header":{"schema":"ID INT, plain STRING"}}"#, "{not json",
        ]
        SharedAnswers.check(
            "database", "ksql-lines",
            lines.map { line in
                let answer: Any =
                    switch KsqlText.queryLine(line) {
                    case .header(let id, let columns, let types): ["header": [orNull(id), columns, types]]
                    case .row(let values): ["row": values.map(orNull)]
                    case .end(let text): ["end": text]
                    case .error(let text): ["error": text]
                    case .text(let text): ["text": text]
                    case nil: NSNull()
                    }
                return SharedAnswers.Case(["line": line], answer)
            })
    }
}
