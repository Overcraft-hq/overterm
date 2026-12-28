import XCTest

@testable import OvertermDatabase

/// Neo4j's nodes edited, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): `Neo4jEdits` — which statements' nodes are edited,
/// a node answer flattened into rows, the catalog's property types, the
/// literals a cell is written as, and a Save's statements.
final class DatabaseNeo4jEditingAnswerTests: XCTestCase {
    private static func optional(_ value: Any?) -> Any { value ?? NSNull() }

    static func refused(_ make: () throws -> Any) -> Any {
        do {
            return try make()
        } catch let refusal as EditRefusal {
            return ["refused": refusal.message]
        } catch {
            return ["refused": "\(error)"]
        }
    }

    static func cell(_ value: Any) -> CellValue {
        if value is NSNull { return .null }
        if let object = value as? [String: Any], object["absent"] as? Bool == true { return .absent }
        return .text(value as? String ?? "")
    }

    /// Edits written as operations: `["set", row, column, value]`,
    /// `["delete", row]`, `["add", {"column": value}]`; a value null or
    /// `{"absent": true}`.
    static func plan(_ operations: [[Any]]) -> PendingEdits {
        var edits = PendingEdits()
        for operation in operations {
            switch operation[0] as? String {
            case "set": edits.set(row: operation[1] as? Int ?? 0, column: operation[2] as? Int ?? 0, to: cell(operation[3]), original: nil)
            case "delete": edits.delete(rows: [operation[1] as? Int ?? 0])
            default:
                var values: [Int: CellValue] = [:]
                for (key, value) in operation[1] as? [String: Any] ?? [:] { values[Int(key) ?? 0] = cell(value) }
                _ = edits.add(values)
            }
        }
        return edits
    }

    static let columns = ["elementId(n)", "age", "name", "tags", "born", "score", "ok"]
    static let rows: [[String?]] = [
        ["4:abc:1", "41", "Ann", "[\"a\",\"b\"]", "1984-01-02", "1.5", "true"], ["4:abc:2", nil, "Bo'b\\", "[]", nil, "2", "false"], ["4:abc:3", "7"],
    ]
    static let types: [String: [String]] = [
        "age": ["Long"], "name": ["String"], "tags": ["StringArray"], "born": ["Date"], "score": ["Double"], "ok": ["Boolean"],
    ]

    static func editable(database: String) -> EditableResult {
        let key = TableKey(
            table: TableName(schema: database, name: "Per son"), kind: .identity("elementId"), columns: ["elementId(n)"],
            readOnlyColumns: ["elementId(n)", "born"])
        return EditableResult(key: key, columns: columns, keyIndexes: [0])
    }

    static func statement(_ statement: EditStatement) -> [String: Any] {
        ["sql": statement.sql, "note": optional(statement.note), "expected": statement.expectedRows, "count": optional(statement.countSQL)]
    }

    static func result(_ result: QueryResult) -> [String: Any] {
        ["columns": result.columns, "types": result.types, "rows": result.rows.map { row in row.map { $0.map { $0 as Any } ?? NSNull() } }, "truncated": result.truncated]
    }

    func testNodes() {
        var cases: [SharedAnswers.Case] = []
        let statements = [
            "MATCH (n:Person) RETURN n", "match (p:Person) where p.age > 3 return p order by p.name skip 1 limit 10;",
            "MATCH (n:`Odd Label`) RETURN n", ":use movies\nMATCH (n:Movie) RETURN n LIMIT 5", "MATCH (n:Person {name: 'Ann'}) RETURN n",
            "MATCH (n:Person) WHERE n.name STARTS WITH 'A' RETURN n", "MATCH (n:Person) WHERE n.name ENDS WITH 'x' RETURN n",
            "MATCH (n:Person) WHERE exists { MATCH (n)-->() } RETURN n", "MATCH (n:Person) RETURN m", "MATCH (n:Person) RETURN n.name",
            "MATCH (n:Person)-[:KNOWS]->(m) RETURN n", "MATCH (n) RETURN n", "MATCH (n:Person) WITH n RETURN n", "CREATE (n:Person) RETURN n",
            "MATCH (n:Person) WHERE n.note = 'RETURN n' RETURN n", "MATCH (n:Person) RETURN n ORDER BY n.x WITH 1", "", "  MATCH(n:A)RETURN n  ",
            "MATCH (n:Person) // a comment\nRETURN n",
        ]
        for statement in statements {
            let query = Neo4jEdits.nodeQuery(statement)
            cases.append(
                SharedAnswers.Case(
                    ["node-query": statement],
                    query.map { ["variable": $0.variable, "label": $0.label, "database": Self.optional($0.database)] as [String: Any] } ?? NSNull()))
        }
        cases.append(SharedAnswers.Case(["key-column": "n"], Neo4jEdits.keyColumn("n")))
        let answers: [(String, String, Int)] = [
            (
                #"{"results":[{"columns":["n"],"data":[{"row":[{"name":"Ann","age":41,"score":1.5,"tags":["a","b"],"ok":true}],"meta":[{"id":1,"elementId":"4:x:1","type":"node"}]},{"row":[{"name":"Bob","age":2.0,"extra":{"k":1}}],"meta":[{"elementId":"4:x:2","type":"node"}]}]}],"errors":[]}"#,
                "n", 10
            ),
            (
                #"{"results":[{"columns":["n"],"data":[{"row":[{"a":1}],"meta":[{"elementId":"4:x:1","type":"node"}]},{"row":[{"a":2}],"meta":[{"elementId":"4:x:2","type":"node"}]},{"row":[{"a":3}],"meta":[{"elementId":"4:x:3","type":"node"}]}]}],"errors":[]}"#,
                "n", 2
            ),
            (#"{"data":{"fields":["n"],"values":[[{"elementId":"4:q:1","labels":["P"],"properties":{"b":"x","a":null}}],[{"elementId":"4:q:2","labels":["P"],"properties":{}}]]}}"#, "n", 10),
            (#"{"data":{"fields":["n"],"values":[[{"elementId":"4:q:1","properties":{"b":"x"}}]]}}"#, "n", 10),
            (#"{"data":{"fields":["n","m"],"values":[]}}"#, "n", 10), (#"{"results":[{"columns":["n"],"data":[]}],"errors":[]}"#, "n", 10),
            (#"{"results":[{"columns":["n"],"data":[{"row":[1],"meta":[null]}]}],"errors":[]}"#, "n", 10),
            (#"{"results":[{"columns":["n"],"data":[{"row":[{"a":1}],"meta":[{"elementId":"4:x:1","type":"relationship"}]}]}],"errors":[]}"#, "n", 10),
            (#"{"results":[{"columns":["n"],"data":[{"row":[{"elementId(n)":1}],"meta":[{"elementId":"4:x:1","type":"node"}]}]}],"errors":[]}"#, "n", 10),
            (#"{"results":[],"errors":[{"code":"X","message":"no"}]}"#, "n", 10), ("not json", "n", 10),
            (#"{"results":[{"columns":["p"],"data":[{"row":[{"a":1}],"meta":[{"elementId":"4:x:1","type":"node"}]}]}],"errors":[]}"#, "n", 10),
        ]
        for (data, variable, limit) in answers {
            cases.append(
                SharedAnswers.Case(
                    ["flatten": data, "variable": variable, "limit": limit] as [String: Any],
                    Neo4jEdits.flatten(Data(data.utf8), variable: variable, limit: limit).map(Self.result) ?? NSNull()))
        }
        let catalog: [[String: Any]] = [
            ["nodeLabels": ["Person"], "propertyName": "name", "propertyTypes": ["String"]],
            ["nodeLabels": ["Person", "Actor"], "propertyName": "age", "propertyTypes": ["Long"]],
            ["nodeLabels": ["Actor"], "propertyName": "age", "propertyTypes": ["Double", "Long"]],
            ["nodeLabels": ["Person"], "propertyName": "age", "propertyTypes": ["Long", "String"]], ["nodeLabels": ["Person"], "propertyName": "x"],
            ["nodeLabels": "Person", "propertyName": "y", "propertyTypes": ["String"]], ["nodeLabels": ["Person"], "propertyTypes": ["String"]],
        ]
        for label in ["Person", "Actor", "Movie"] {
            cases.append(SharedAnswers.Case(["types": catalog, "label": label] as [String: Any], Neo4jEdits.types(catalog, label: label)))
        }
        let writables: [[String]?] = [
            ["String"], ["StringValue"], ["Long"], ["LongArray"], ["DoubleArrayValue"], ["Date"], ["String", "Long"], [], nil, ["Integer"], ["Float"], ["Point"],
        ]
        for types in writables {
            cases.append(SharedAnswers.Case(["writable": types.map { $0 as Any } ?? NSNull()], Self.optional(Neo4jEdits.writable(types))))
        }
        for text in ["plain", "it's", "back\\slash", "", "ünï"] {
            cases.append(SharedAnswers.Case(["string": text], Neo4jEdits.string(text)))
        }
        let literals: [(String, String)] = [
            ("hello", "String"), (" 42 ", "Long"), ("4.0", "Long"), ("-7", "Integer"), ("1.5", "Double"), ("2", "Double"), ("1e20", "Float"),
            ("0.00001", "Double"), ("inf", "Double"), ("x", "Double"), ("True", "Boolean"), (" false", "Boolean"), ("yes", "Boolean"),
            ("[1, 2]", "LongArray"), ("[\"a\", \"b'\"]", "StringArray"), ("[1.5, 2]", "DoubleArray"), ("[true]", "BooleanArray"), ("[null]", "LongArray"),
            ("[[1]]", "LongArray"), ("{}", "LongArray"), ("1", "LongArray"), ("[\"x\"]", "LongArray"), ("x", "Date"),
        ]
        for (text, type) in literals {
            cases.append(
                SharedAnswers.Case(["literal": text, "type": type] as [String: Any], Self.refused { try Neo4jEdits.literal(text, type: type, property: "p") }))
        }
        let plans: [[[Any]]] = [
            [["set", 0, 1, "42"], ["set", 0, 2, "Ann's"]], [["set", 1, 1, NSNull()], ["set", 1, 6, "TRUE"]], [["set", 0, 3, "[\"x\"]"], ["set", 0, 5, "3"]],
            [["delete", 1], ["delete", 0]], [["add", ["1": "5", "2": "Cy", "4": "2020-01-01", "6": NSNull()]]], [["add", [:] as [String: Any]]],
            [["set", 0, 4, "2020-01-01"]], [["set", 0, 1, "old"]], [["set", 0, 2, ["absent": true]]], [["set", 2, 1, "1"], ["delete", 2]],
            [["delete", 5]], [["set", 0, 1, "1"], ["delete", 0], ["add", ["2": "D"]]], [["set", 0, 4, NSNull()]], [["set", 0, 0, "x"]],
        ]
        for operations in plans {
            for (database, use) in [("neo4j", nil), ("movies", "movies")] as [(String, String?)] {
                cases.append(
                    SharedAnswers.Case(
                        ["plan": operations, "use": Self.optional(use)] as [String: Any],
                        Self.refused {
                            try Neo4jEdits.statements(Self.plan(operations), rows: Self.rows, result: Self.editable(database: database), types: Self.types, use: use)
                                .map(Self.statement)
                        }))
            }
        }
        let transactions = [
            #"{"commit":"http://localhost:7474/db/neo4j/tx/12/commit","results":[{"columns":["count(n)"],"data":[{"row":[1]}]},{"data":[{"row":[0]}]},{"data":[]},{"data":[{"row":["x"]}]},{"data":[{"row":[2.0]}]}],"errors":[]}"#,
            #"{"commit":"https://h/db/x/tx/abc/commit?y=1","results":[],"errors":[{"code":"Neo.ClientError.Statement.SyntaxError","message":"bad"},{"code":"X","message":"later"}]}"#,
            #"{"results":[{"data":[{"row":[true]}]}],"errors":[]}"#, #"{"commit":"/db/neo4j/tx","results":[5],"errors":[5]}"#, "not json",
        ]
        for data in transactions {
            let answer = Neo4jOps.transactionAnswer(Data(data.utf8))
            cases.append(
                SharedAnswers.Case(["transaction": data], ["id": Self.optional(answer.id), "counts": answer.counts, "error": Self.optional(answer.error)] as [String: Any]))
        }
        SharedAnswers.check("database", "edit-neo4j", cases)
    }
}
