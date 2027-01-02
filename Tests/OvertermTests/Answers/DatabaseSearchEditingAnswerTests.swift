import XCTest

@testable import OvertermDatabase

/// Elasticsearch's and OpenSearch's hits edited, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): `SearchEdits.editable`,
/// `.statements`, `.value` and `.segment`.
final class DatabaseSearchEditingAnswerTests: XCTestCase {
    private static func optional(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static func key(_ key: TableKey) -> [String: Any] {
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
        ]
    }

    static func editable(_ found: Result<EditableResult, EditRefusal>) -> Any {
        switch found {
        case .success(let result):
            ["key": key(result.key), "columns": result.columns, "key-indexes": result.keyIndexes, "removes-fields": result.removesFields, "types": result.types]
        case .failure(let why): ["refused": why.message]
        }
    }

    static func statements(_ make: () throws -> [EditStatement]) -> Any {
        do {
            return try make().map {
                ["sql": $0.sql, "count": optional($0.countSQL), "expected": $0.expectedRows, "note": optional($0.note), "terminator": $0.terminator] as [String: Any]
            }
        } catch let why as EditRefusal {
            return ["refused": why.message]
        } catch {
            return ["refused": "\(error)"]
        }
    }

    /// A cell's value as the answers write it: text, null, or `{"absent": true}`.
    static func cell(_ value: Any) -> CellValue {
        if let text = value as? String { return .text(text) }
        if value is NSNull { return .null }
        return .absent
    }

    /// Edits as operations: `["set", row, column, value]`, `["delete", row]`,
    /// `["add", {"column": value}]`.
    static func edits(_ operations: [[Any]], rows: [[String?]]) -> PendingEdits {
        var edits = PendingEdits()
        for operation in operations {
            switch operation[0] as? String {
            case "set":
                let row = operation[1] as! Int
                let column = operation[2] as! Int
                let original = rows.indices.contains(row) && rows[row].indices.contains(column) ? rows[row][column] : nil
                edits.set(row: row, column: column, to: cell(operation[3]), original: original)
            case "delete": edits.delete(rows: [operation[1] as! Int])
            default:
                var values: [Int: CellValue] = [:]
                for (column, value) in operation[1] as! [String: Any] { values[Int(column)!] = cell(value) }
                edits.add(values)
            }
        }
        return edits
    }

    static func rows(_ rows: [[String?]]) -> [[Any]] { rows.map { row in row.map { $0.map { $0 as Any } ?? NSNull() } } }

    static let absent: [String: Any] = ["absent": true]

    static func json(_ value: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys, .withoutEscapingSlashes, .fragmentsAllowed]) else { return "null" }
        return String(decoding: data, as: UTF8.self)
    }

    func testSearch() throws {
        var cases: [SharedAnswers.Case] = []
        let hits = (["_index", "_id", "_score", "name", "age", "tags", "meta"], ["", "", "number", "string", "number", "array", "object"])
        let requests = [
            "GET /orders/_search", "POST /orders/_search\n{\"query\": {\"match_all\": {}}}", "GET /orders,archive/_search", "GET /ord*/_search",
            "GET /_search", "GET /orders/_search\n{\"_source\": true}", "GET /orders/_search\n{\"_source\": false}",
            "GET /orders/_search\n{\"_source\": [\"name\"]}", "GET /orders/_count", "DELETE /orders/_search", "PUT /orders/_doc/1\n{}",
        ]
        for request in requests {
            let parsed = try SearchRequest.parse(request)
            for (columns, types) in [hits, (["_id", "_index"], ["", ""]), (["key", "doc_count"], ["string", "number"])] {
                cases.append(
                    SharedAnswers.Case(
                        ["editable": request, "columns": columns, "types": types] as [String: Any],
                        Self.editable(SearchEdits.editable(parsed, result: QueryResult(columns: columns, types: types)))))
            }
        }
        let withVersion = (
            ["_index", "_id", "_score", "_seq_no", "_primary_term", "_routing", "name", "age", "tags", "a.b"],
            ["", "", "number", "number", "number", "string", "string", "number", "array", "string"]
        )
        let rows: [[String?]] = [
            ["orders", "1", "1.0", "5", "1", nil, "Ann", "30", "[\"a\"]", "x"], ["orders", "a/b?c%d ü", "1.0", "6", "1", "r/1", nil, "31", nil, nil],
            ["orders", nil, nil, nil, nil, nil, "lost", nil, nil, nil],
        ]
        let plans: [(String, [[Any]])] = [
            ("delete", [["delete", 0], ["delete", 1]]),
            ("set", [["set", 0, 6, "Bea"], ["set", 0, 7, "31"], ["set", 1, 8, "[1, \"two\"]"], ["set", 1, 6, NSNull()]]),
            ("remove", [["set", 0, 6, Self.absent], ["set", 0, 7, "40"]]),
            ("bad-number", [["set", 0, 7, "forty"]]), ("bad-array", [["set", 0, 8, "{}"]]), ("dotted", [["set", 0, 9, "y"]]),
            ("meta", [["set", 0, 1, "2"]]), ("score", [["set", 0, 2, "2"]]), ("no-id", [["delete", 2]]), ("past", [["set", 9, 6, "x"]]),
            ("add", [["add", ["6": "Cem", "7": "22", "2": "9"]]]), ("add-id", [["add", ["1": "new/1", "6": "Cem", "8": NSNull()]]]),
            ("add-index", [["add", ["0": "other", "1": "", "7": "5"]]]), ("add-null-index", [["add", ["0": NSNull(), "6": "x"]]]),
            ("add-empty", [["add", [:] as [String: Any]]]), ("add-absent", [["add", ["6": Self.absent, "7": "1"]]]),
            ("all", [["delete", 1], ["set", 0, 6, "Z"], ["add", ["6": "N"]]]),
        ]
        for request in ["GET /orders/_search", "GET /orders,archive/_search"] {
            let result = try SearchEdits.editable(SearchRequest.parse(request), result: QueryResult(columns: withVersion.0, types: withVersion.1)).get()
            for (name, operations) in plans {
                let edits = Self.edits(operations, rows: rows)
                cases.append(
                    SharedAnswers.Case(
                        ["statements": name, "request": request, "columns": withVersion.0, "types": withVersion.1, "rows": Self.rows(rows), "edits": operations]
                            as [String: Any],
                        Self.statements { try SearchEdits.statements(edits, rows: rows, result: result) }))
            }
        }
        let plain = (["_index", "_id", "n"], ["", "", ""])
        let plainRows: [[String?]] = [["i", "1", "x"]]
        let plainResult = try SearchEdits.editable(SearchRequest.parse("GET /i/_search"), result: QueryResult(columns: plain.0, types: plain.1)).get()
        for (name, operations) in [("plain", [["set", 0, 2, "y"]]), ("plain-json", [["set", 0, 2, "{\"b\": 1, \"a\": [true, null]}"]])] as [(String, [[Any]])] {
            let edits = Self.edits(operations, rows: plainRows)
            cases.append(
                SharedAnswers.Case(
                    ["statements": name, "request": "GET /i/_search", "columns": plain.0, "types": plain.1, "rows": Self.rows(plainRows), "edits": operations]
                        as [String: Any],
                    Self.statements { try SearchEdits.statements(edits, rows: plainRows, result: plainResult) }))
        }
        let values: [(String, String)] = [
            ("text", "string"), (" 42 ", "string"), ("42", "number"), ("-4.5", "number"), ("true", "number"), ("x", "number"), ("true", "boolean"),
            (" false ", "boolean"), ("1", "boolean"), ("{\"a\": 1}", "object"), ("[1]", "object"), ("[1, \"a\"]", "array"), ("x", "array"),
            ("{\"z\": 1, \"a\": \"/\"}", ""), ("12", ""), ("hello", ""), ("null", ""), ("\"quoted\"", ""), ("", ""), ("[1,2]", "mixed"), ("7", "date"),
        ]
        for (text, type) in values {
            let answer: Any
            do {
                answer = ["json": Self.json(try SearchEdits.value(text, type: type))]
            } catch let why as EditRefusal {
                answer = ["refused": why.message]
            }
            cases.append(SharedAnswers.Case(["value": text, "type": type], answer))
        }
        for text in ["plain-1_2.3~", "a/b", "a b", "ü", "50%", "?&=#", ""] {
            cases.append(SharedAnswers.Case(["segment": text], SearchEdits.segment(text)))
        }
        SharedAnswers.check("database", "edit-search", cases)
    }
}
