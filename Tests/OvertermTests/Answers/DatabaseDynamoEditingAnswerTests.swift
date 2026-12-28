import XCTest

@testable import OvertermDatabase

/// DynamoDB's items edited, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): `DynamoEdits.readsIndex`, `.editable`,
/// `.statements`, `.literal` and `.partiQL`.
final class DatabaseDynamoEditingAnswerTests: XCTestCase {
    typealias Shapes = DatabaseSearchEditingAnswerTests

    static let orders: [String: Any] = [
        "KeySchema": [["AttributeName": "sk", "KeyType": "RANGE"], ["AttributeName": "pk", "KeyType": "HASH"]],
        "AttributeDefinitions": [["AttributeName": "pk", "AttributeType": "S"], ["AttributeName": "sk", "AttributeType": "N"]],
    ]

    func testDynamo() throws {
        var cases: [SharedAnswers.Case] = []
        let statements = [
            "SELECT * FROM \"orders\"", "SELECT * FROM \"orders\".\"byUser\"", "select * from orders.byUser WHERE x = 1", "SELECT * FROM \"a\"\"b\" . c",
            "SELECT * FROM orders WHERE a = 'x.y'", "SELECT * FROMorders.x", "SELECT a.b FROM t", "SELECT * FROM \"t\". \"i\"", "SELECT * FROM t.", "",
        ]
        for statement in statements {
            cases.append(SharedAnswers.Case(["reads-index": statement], DynamoEdits.readsIndex(statement)))
        }
        let descriptions: [(String, [String: Any])] = [
            ("both", Self.orders),
            ("hash", ["KeySchema": [["AttributeName": "pk", "KeyType": "HASH"]], "AttributeDefinitions": [["AttributeName": "pk", "AttributeType": "S"]]]),
            ("binary", ["KeySchema": [["AttributeName": "pk", "KeyType": "HASH"]], "AttributeDefinitions": [["AttributeName": "pk", "AttributeType": "B"]]]),
            ("none", [:]),
        ]
        let results: [([String], [String])] = [
            (["pk", "sk", "name", "n", "ok", "tags", "nums", "m", "l", "blob"], ["S", "", "S", "N", "BOOL", "SS", "NS", "M", "L", "B"]),
            (["name", "pk"], ["S"]), (["sk", "name"], ["N", "S"]),
        ]
        for (name, description) in descriptions {
            for (columns, types) in results {
                cases.append(
                    SharedAnswers.Case(
                        ["editable": name, "description": description, "columns": columns, "types": types] as [String: Any],
                        Shapes.editable(DynamoEdits.editable(table: "orders", description: description, result: QueryResult(columns: columns, types: types)))))
            }
        }
        let (columns, types) = results[0]
        let result = try DynamoEdits.editable(table: "or\"ders", description: Self.orders, result: QueryResult(columns: columns, types: types)).get()
        let rows: [[String?]] = [
            ["a'1", "1", "Ann", "3", "true", "[\"x\"]", "[1,2]", "{\"k\": 1}", "[1]", "<3 bytes>"], ["b", "2", nil, nil, nil, nil, nil, nil, nil, nil],
            [nil, "3", "lost", nil, nil, nil, nil, nil, nil, nil],
        ]
        let plans: [(String, [[Any]])] = [
            ("delete", [["delete", 0], ["delete", 1]]),
            ("set", [["set", 0, 2, "Bea"], ["set", 0, 3, " 4.5e3 "], ["set", 0, 4, "false"], ["set", 1, 2, "new"]]),
            ("sets", [["set", 0, 5, "[\"y\", \"z\"]"], ["set", 0, 6, "[3, 4.5]"], ["set", 0, 7, "{\"b\": [true, null], \"a\": \"x\"}"], ["set", 0, 8, "[\"q\", 2]"]]),
            ("remove", [["set", 0, 2, Shapes.absent], ["set", 0, 3, NSNull()]]), ("key", [["set", 0, 0, "x"]]), ("bad-number", [["set", 0, 3, "1.2.3"]]),
            ("bad-bool", [["set", 0, 4, "yes"]]), ("empty-set", [["set", 0, 5, "[]"]]), ("mixed-set", [["set", 0, 5, "[\"a\", 1]"]]),
            ("bad-map", [["set", 0, 7, "[1]"]]), ("no-key", [["delete", 2]]), ("past", [["set", 9, 2, "x"]]),
            ("add", [["add", ["0": "c", "1": "4", "2": "Cem", "3": "7", "7": "{}", "9": "x"]]]), ("add-missing", [["add", ["0": "c", "2": "x"]]]),
            ("add-null-key", [["add", ["0": NSNull(), "1": "4"]]]), ("add-absent", [["add", ["0": "c", "1": "5", "2": Shapes.absent, "3": NSNull()]]]),
        ]
        for (name, operations) in plans {
            let edits = Shapes.edits(operations, rows: rows)
            cases.append(
                SharedAnswers.Case(
                    ["statements": name, "rows": Shapes.rows(rows), "edits": operations] as [String: Any],
                    Shapes.statements { try DynamoEdits.statements(edits, rows: rows, result: result) }))
        }
        var many: [[Any]] = []
        for row in 0..<101 { many.append(["add", ["0": "k\(row)", "1": "\(row)"]]) }
        let edits = Shapes.edits(many, rows: rows)
        cases.append(
            SharedAnswers.Case(
                ["statements": "many", "rows": Shapes.rows(rows), "edits": many] as [String: Any],
                Shapes.statements { try DynamoEdits.statements(edits, rows: rows, result: result) }))
        let literals: [(String, String)] = [
            ("it's", "S"), (" 42 ", "N"), ("-0.5E+3", "N"), ("01", "N"), ("1.", "N"), ("true", "BOOL"), ("True", "BOOL"), ("[\"a\",\"b\"]", "SS"),
            ("[1, 2.5]", "NS"), ("[true]", "NS"), ("{\"a\": {\"b\": [1, \"x\", null, false]}}", "M"), ("[]", "L"), ("{}", "L"), ("hello", ""),
            ("{\"z\": 1, \"a\": 2}", ""), ("12", ""), ("null", ""), ("\"q\"", "mixed"), ("", ""),
        ]
        for (text, type) in literals {
            let answer: Any
            do {
                answer = try DynamoEdits.literal(text, type: type)
            } catch let why as EditRefusal {
                answer = ["refused": why.message]
            }
            cases.append(SharedAnswers.Case(["literal": text, "type": type], answer))
        }
        SharedAnswers.check("database", "edit-dynamo", cases)
    }
}
