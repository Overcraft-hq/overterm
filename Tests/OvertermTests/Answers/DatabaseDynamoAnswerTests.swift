import XCTest

@testable import OvertermDatabase

/// DynamoDB's console and typed values, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class DatabaseDynamoAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    func testPartiQL() {
        let statements =
            DatabaseSQLAnswerTests.statements + [
                #"SELECT * FROM "orders" WHERE pk = 'a'"#, #"SELECT * FROM "orders"."byUser""#, "SELECT * FROM orders.byUser WHERE x = 1",
                #"UPDATE "my""table" SET a = 1"#, "INSERT INTO t VALUE {'pk': 'a'}", "DELETE FROM t", "DELETE FROM t WHERE pk = 'a'", "EXISTS(SELECT * FROM t)",
                "select * from \"a-b.c\"", "SELECT * FROM .x",
            ]
        SharedAnswers.check(
            "database", "console-dynamo",
            statements.map { statement in
                let answer: [String: Any] = [
                    "only-reads": DynamoText.onlyReads(statement), "agent-reads": DynamoText.agentReads(statement),
                    "danger": orNull(DynamoText.danger(of: statement)), "subject": orNull(DynamoText.subject(of: statement)),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        SharedAnswers.check(
            "database", "dynamo-names",
            ["orders", "a\"b", "", "é"].map { SharedAnswers.Case(["name": $0], ["quote": DynamoText.quote($0), "browse": DynamoText.browse($0)]) })
    }

    func testItems() {
        let items = [
            #"[{"pk": {"S": "a"}, "sk": {"N": "1"}, "tags": {"SS": ["x", "y\"z"]}, "n": {"NS": ["1", "2.5", "1e3", "01"]}, "ok": {"BOOL": true}, "none": {"NULL": true}, "doc": {"M": {"b": {"N": "2"}, "a": {"L": [{"S": "q/r"}, {"BOOL": false}, {"NULL": true}]}}}, "bin": {"B": "AAE="}, "bins": {"BS": ["AA=="]}}, {"pk": {"S": "b"}, "sk": {"S": "two"}, "extra": {"N": "x"}}, {"pk": {"N": "3"}, "odd": {"Z": [1, 2.5, "s", {"k": null}]}}]"#,
            "[]", #"[{"a": {}}, {"a": "not a value"}]"#, #"[{"M": {"M": {"é": {"S": "ü"}, "e": {"S": "u"}, "E": {"N": "-0.5"}}}}]"#,
        ]
        let keySets: [[String]] = [["pk", "sk"], [], ["sk", "pk", "missing"]]
        var cases: [SharedAnswers.Case] = []
        for text in items {
            let parsed = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [[String: Any]] ?? []
            for keys in keySets {
                let (columns, types, rows) = DynamoItems.rows(parsed, keys: keys)
                let answer: [String: Any] = [
                    "columns": columns, "types": types, "rows": rows.map { $0.map(orNull) },
                    "json": parsed.map { item in item.keys.sorted().map { [$0, (item[$0] as? [String: Any]).map { DynamoItems.json($0) as Any } ?? NSNull()] } },
                ]
                cases.append(SharedAnswers.Case(["items": text, "keys": keys], answer))
            }
        }
        SharedAnswers.check("database", "dynamo-items", cases)
    }

    func testDescriptionsAndErrors() {
        let descriptions = [
            #"{"KeySchema": [{"AttributeName": "sk", "KeyType": "RANGE"}, {"AttributeName": "pk", "KeyType": "HASH"}], "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}, {"AttributeName": "sk", "AttributeType": "N"}, {"AttributeName": "pk", "AttributeType": "B"}], "GlobalSecondaryIndexes": [{"IndexName": "byUser", "KeySchema": [{"AttributeName": "user", "KeyType": "HASH"}]}], "LocalSecondaryIndexes": [{"IndexName": "byDay", "KeySchema": [{"AttributeName": "day", "KeyType": "RANGE"}, {"AttributeName": "pk", "KeyType": "HASH"}]}, {"KeySchema": []}]}"#,
            "{}", #"{"KeySchema": [{"AttributeName": "only"}]}"#,
        ]
        SharedAnswers.check(
            "database", "dynamo-columns",
            descriptions.map { text in
                let object = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any] ?? [:]
                return SharedAnswers.Case(
                    ["description": text],
                    [
                        "columns": DynamoItems.columns(of: "orders", description: object).map { [$0.name, $0.type, $0.nullable] as [Any] },
                        "keys": DynamoItems.keyNames(object),
                    ])
            })
        let errors = [
            #"{"__type": "com.amazonaws.dynamodb.v20120810#ResourceNotFoundException", "message": "Requested resource not found"}"#,
            #"{"__type": "UnrecognizedClientException", "Message": "The security token is invalid."}"#, #"{"__type": "x#"}"#, #"{"message": "no type"}"#, "not json",
            #"{"__type": "ExpiredTokenException"}"#,
        ]
        SharedAnswers.check(
            "database", "dynamo-errors",
            errors.map { text in
                let said = DynamoItems.errorType(Data(text.utf8))
                return SharedAnswers.Case(
                    ["data": text],
                    said.map { ["type": $0.type, "message": $0.message, "explained": DynamoItems.explain($0.type, $0.message)] as Any } ?? NSNull())
            })
        let hosts = ["dynamodb.us-east-1.amazonaws.com", "x.amazonaws.com.cn", "dynamodb.eu.api.aws", "localhost", "AMAZONAWS.COM"]
        SharedAnswers.check(
            "database", "dynamo-hosts",
            hosts.map { SharedAnswers.Case(["host": $0], ["aws": DynamoItems.isAWS($0), "endpoint": DynamoItems.endpoint(region: $0.hasPrefix("x") ? "cn-north-1" : "")]) })
    }
}
