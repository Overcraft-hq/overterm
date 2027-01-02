import XCTest

@testable import OvertermDatabase

/// A find's documents edited (`MongoEdits`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): which results are edited, the
/// statements a Save runs, and a cell's text read as its column's type.
final class DatabaseMongoEditingAnswerTests: XCTestCase {
    private static func optional(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private static func key(_ key: TableKey) -> Any {
        let kind: Any =
            switch key.kind {
            case .primary: "primary"
            case .unique(let name): ["unique", name]
            case .rowid: "rowid"
            case .identity(let what): ["identity", what]
            }
        return [
            "schema": optional(key.table.schema), "name": key.table.name, "kind": kind, "columns": key.columns,
            "read-only": key.readOnlyColumns.sorted(), "fixed": key.fixedColumns.sorted(), "label": optional(key.label),
            "note": optional(key.note), "summary": key.summary,
        ] as [String: Any]
    }

    private static func editable(_ found: Result<EditableResult, EditRefusal>) -> Any {
        switch found {
        case .success(let result):
            ["key": key(result.key), "columns": result.columns, "key-indexes": result.keyIndexes, "removes-fields": result.removesFields, "types": result.types]
        case .failure(let why): ["refused": why.message]
        }
    }

    private static func statements(_ make: () throws -> [EditStatement]) -> Any {
        do {
            return try make().map {
                ["sql": $0.sql, "count": optional($0.countSQL), "expected": $0.expectedRows, "note": optional($0.note), "terminator": $0.terminator]
                    as [String: Any]
            }
        } catch let why as EditRefusal {
            return ["refused": why.message]
        } catch {
            return ["refused": "\(error)"]
        }
    }

    /// A cell as the cases write it: null, a string, or `{"absent": true}`.
    private static func cell(_ value: Any) -> CellValue {
        if let text = value as? String { return .text(text) }
        if value is [String: Any] { return .absent }
        return .null
    }

    /// Edits as the cases write them: rows deleted, `[row, column, cell]`
    /// set, new rows as `[[column, cell]]`.
    private static func edits(_ plan: [String: Any]) -> PendingEdits {
        var edits = PendingEdits()
        for update in plan["updates"] as? [[Any]] ?? [] {
            edits.set(row: update[0] as! Int, column: update[1] as! Int, to: cell(update[2]), original: nil)
        }
        edits.delete(rows: plan["deleted"] as? [Int] ?? [])
        for row in plan["inserted"] as? [[[Any]]] ?? [] {
            var values: [Int: CellValue] = [:]
            for pair in row { values[pair[0] as! Int] = cell(pair[1]) }
            edits.add(values)
        }
        return edits
    }

    func testEditable() {
        var cases: [SharedAnswers.Case] = []
        let statements = [
            "db.orders.find({})", "db.getSiblingDB(\"shop\").orders.find({ total: { $gt: 5 } })", "db.orders.find({}, { name: 1, total: true, _id: 1.0 })",
            "db.orders.find({}, { name: { $toUpper: \"$name\" } })", "db.orders.aggregate([])", "db.orders.countDocuments()", "db.orders.findOne()",
            "db.runCommand({ ping: 1 })", "db.orders.find().limit(5)", "db.getCollection(\"odd name\").find()",
        ]
        let results: [(String, [String], [String])] = [
            ("plain", ["_id", "name", "total"], ["objectId", "string", "int"]), ("no-id", ["name"], ["string"]),
            ("mixed-id", ["_id", "name"], ["mixed", "string"]), ("id-later", ["name", "_id"], ["string", "int"]),
        ]
        for statement in statements {
            for (name, columns, types) in results {
                let found: Any
                do {
                    let command = try MongoText.command(statement)
                    found = Self.editable(MongoEdits.editable(command, database: command.database ?? "test", result: QueryResult(columns: columns, types: types)))
                } catch {
                    found = ["unread": true]
                }
                cases.append(SharedAnswers.Case(["statement": statement, "result": name, "columns": columns, "types": types], found))
            }
        }
        SharedAnswers.check("database", "edit-mongo-editable", cases)
    }

    func testStatements() {
        var cases: [SharedAnswers.Case] = []
        let rows: [[String?]] = [
            ["65f1a2b3c4d5e6f708192a3b", "Ann", "10", "2026-01-31T09:30:00.000Z", "true", "{ \"a\": 1 }"],
            ["65f1a2b3c4d5e6f708192a3c", nil, "20", nil, "false", "[1, 2]"], [nil, "No id", "30", nil, nil, nil],
        ]
        let columns = ["_id", "name", "total", "at", "ok", "extra"]
        let typeSets: [String: [String]] = [
            "typed": ["objectId", "string", "int", "date", "bool", "object"], "mixed": ["objectId", "mixed", "mixed", "", "null", "mixed"],
            "long": ["long", "string", "double", "date", "bool", "array"],
        ]
        let plans: [String: [String: Any]] = [
            "delete": ["deleted": [0, 1]], "update": ["updates": [[0, 1, "Bea"], [0, 2, "11"], [1, 3, NSNull()], [1, 5, ["absent": true]]]],
            "insert": ["inserted": [[[1, "Cy"], [0, "65f1a2b3c4d5e6f708192a3d"], [2, "5"], [5, ["absent": true]], [3, NSNull()]]]],
            "all": ["deleted": [1], "updates": [[0, 4, "false"]], "inserted": [[[2, "7"]]]], "id-change": ["updates": [[0, 0, "65f1a2b3c4d5e6f708192a3e"]]],
            "no-key": ["deleted": [2]], "past": ["updates": [[7, 1, "x"]]], "bad-number": ["updates": [[0, 2, "ten"]]],
            "empty-insert": ["inserted": [[[Any]]()]], "only-absent": ["updates": [[0, 1, ["absent": true]]]],
        ]
        let databases: [(String, String?)] = [("shop", "shop"), ("odd", "we\"ird db"), ("none", nil)]
        for (typesName, types) in typeSets.sorted(by: { $0.key < $1.key }) {
            for (planName, plan) in plans.sorted(by: { $0.key < $1.key }) {
                for (databaseName, database) in databases where databaseName == "shop" || typesName == "typed" {
                    let key = TableKey(table: TableName(schema: database, name: "orders"), kind: .identity("_id"), columns: ["_id"])
                    let result = EditableResult(key: key, columns: columns, keyIndexes: [0], removesFields: true, types: types)
                    cases.append(
                        SharedAnswers.Case(
                            ["types": types, "plan": plan, "database": Self.optional(database), "columns": columns],
                            Self.statements { try MongoEdits.statements(Self.edits(plan), rows: rows, result: result) }))
                }
            }
        }
        let dotted = TableKey(table: TableName(schema: "shop", name: "orders"), kind: .identity("_id"), columns: ["_id"])
        for name in ["a.b", "$set", "plain"] {
            let result = EditableResult(key: dotted, columns: ["_id", name], keyIndexes: [0], removesFields: true, types: ["int", "string"])
            let plan: [String: Any] = ["updates": [[0, 1, "x"]]]
            cases.append(
                SharedAnswers.Case(
                    ["types": ["int", "string"], "plan": plan, "database": "shop", "columns": ["_id", name]],
                    Self.statements { try MongoEdits.statements(Self.edits(plan), rows: [["1", "y"]], result: result) }))
        }
        SharedAnswers.check("database", "edit-mongo-statements", cases)
    }

    func testValues() {
        var cases: [SharedAnswers.Case] = []
        let values: [(String, [String])] = [
            ("hello", ["string", "symbol", "", "mixed", "null", "undefined", "object"]), ("  42 ", ["int", "long", "double", "decimal", "string", ""]),
            ("4.5", ["int", "double", "decimal", "long"]), ("99999999999", ["int", "long"]), ("65f1a2b3c4d5e6f708192a3b", ["objectId", "string"]),
            ("ObjectId(\"65f1a2b3c4d5e6f708192a3b\")", ["objectId", "mixed"]), ("2026-01-31T09:30:00Z", ["date"]), ("2026-01-31", ["date"]),
            ("not a date", ["date", "int", "bool", "objectId", "uuid", "object", "array", "long", "double", "decimal", "regex"]),
            ("true", ["bool", ""]), ("false", ["bool"]), ("TRUE", ["bool"]), ("{ \"a\": 1, b: [1, 2] }", ["object", "mixed"]),
            ("[1, \"two\"]", ["array"]), ("123e4567-e89b-12d3-a456-426614174000", ["uuid"]), ("1.50", ["decimal"]), ("NumberLong(\"5\")", ["mixed"]),
            ("\"quoted\"", [""]), ("", ["string", "int", "", "null"]), ("1 2", ["int", "mixed"]), ("-7", ["int", "long"]),
        ]
        for (text, types) in values {
            for type in types {
                let answer: Any
                do {
                    answer = ["shell": try MongoEdits.value(text, type: type).shell]
                } catch let why as EditRefusal {
                    answer = ["refused": why.message]
                } catch {
                    answer = ["refused": "\(error)"]
                }
                cases.append(SharedAnswers.Case(["value": text, "type": type], answer))
            }
        }
        SharedAnswers.check("database", "edit-mongo-values", cases)
    }
}
