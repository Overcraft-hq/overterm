import XCTest

@testable import OvertermDatabase

/// Editing a result's rows, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): which results can be edited, their columns and key,
/// and the statements a Save runs in each engine's SQL.
final class DatabaseEditingAnswerTests: XCTestCase {
    private func refusal(_ why: EditRefusal) -> String { why.message }

    static func cell(_ value: CellValue) -> Any {
        switch value {
        case .null: NSNull()
        case .text(let text): text
        case .absent: ["absent": true]
        }
    }

    func testWhichResultsCanBeEdited() {
        let statements = [
            "SELECT * FROM orders LIMIT 100;", "select id, o.note from public.orders o where id > 1 order by id desc limit 10 offset 5",
            #"SELECT "a b", `c` FROM "my schema"."my""table" AS t"#, "SELECT rowid, * FROM t", "SELECT t.* FROM t",
            "SELECT * FROM a WHERE id IN (SELECT a_id FROM b JOIN c ON c.id = b.c_id GROUP BY a_id)", "SELECT * FROM a -- JOIN b\nWHERE note = 'x JOIN y'",
            "SELECT * FROM t FETCH FIRST 10 ROWS ONLY", "SELECT * FROM a JOIN b ON a.id = b.id", "SELECT * FROM a, b", "SELECT * FROM a LEFT JOIN b USING (id)",
            "SELECT status FROM a GROUP BY status", "SELECT DISTINCT status FROM a", "SELECT * FROM a UNION SELECT * FROM b", "SELECT 1",
            "SELECT * FROM (SELECT * FROM a) s", "SELECT * FROM a NATURAL JOIN b", "SELECT * INTO b FROM a", "SELECT email AS id FROM users",
            "SELECT count(*) FROM users", "SELECT a + 1 FROM users", "SELECT * FROM a; SELECT * FROM b", "SELECT * FROM a WHERE b IS NOT DISTINCT FROM c",
            "SELECT * FROM a WHERE b IS DISTINCT FROM c", "", "SELECT", "SELECT *", "SELECT * FROM", "SELECT * FROM s.t.u", "SELECT * FROM [odd name]",
            "SELECT a, FROM t", "SELECT * FROM t x WHERE (a, b) IN ((1, 2))", "SELECT * FROM t t2, u", "SELECT 'x' FROM t", "SELECT ä FROM tablö",
            "SELECT * FROM t WINDOW w AS ()", "SELECT * FROM t ORDER BY a; ", "SELECT * FROM t FOR UPDATE", "SELECT NULL FROM t", "SELECT \"NULL\" FROM t",
            "select * from t # mysql comment\n where a = 1", "SELECT * FROM t WHERE a = 'it''s \\' JOIN'",
        ]
        SharedAnswers.check(
            "database", "editable-query",
            statements.map { sql in
                let answer: Any =
                    switch EditableQuery.parse(sql) {
                    case .success(let query):
                        [
                            "schema": query.table.schema.map { $0 as Any } ?? NSNull(), "name": query.table.name, "star": query.star,
                            "named": query.named,
                        ] as [String: Any]
                    case .failure(let why): ["refused": refusal(why)]
                    }
                return SharedAnswers.Case(["sql": sql], answer)
            })
    }

    static func key(_ kind: String) -> TableKey {
        switch kind {
        case "rowid": TableKey(table: TableName(schema: nil, name: "t"), kind: .rowid, columns: ["rowid"])
        case "unique": TableKey(table: TableName(schema: "shop", name: "orders"), kind: .unique("orders_code"), columns: ["Code", "region"])
        default:
            TableKey(
                table: TableName(schema: "public", name: "orders"), kind: .primary, columns: ["id"], readOnlyColumns: ["total"],
                fixedColumns: ["day"])
        }
    }

    func testAResultsColumnsAndKey() {
        let asks: [([String], [String], String)] = [
            (["id", "note"], ["id", "note", "total"], "primary"), (["ID", "Note"], ["id", "note"], "primary"), (["note"], ["id", "note"], "primary"),
            (["id", "nope"], ["id", "note"], "primary"), (["id", "ID"], ["id", "note"], "primary"), (["rowid", "a"], ["a"], "rowid"),
            (["_ROWID_", "a"], ["a"], "rowid"), (["oid"], ["a"], "rowid"), (["code", "REGION", "x"], ["Code", "region", "x"], "unique"),
            (["region"], ["Code", "region"], "unique"), (["id", "total", "day"], ["id", "total", "day"], "primary"),
        ]
        var cases: [SharedAnswers.Case] = []
        for (result, table, kind) in asks {
            let answer: Any =
                switch EditableResult.match(resultColumns: result, tableColumns: table, key: Self.key(kind)) {
                case .success(let matched):
                    [
                        "columns": matched.columns, "key-indexes": matched.keyIndexes,
                        "editable": matched.columns.indices.map(matched.isEditable), "updatable": matched.columns.indices.map(matched.isUpdatable),
                        "summary": matched.key.summary,
                    ] as [String: Any]
                case .failure(let why): ["refused": refusal(why)]
                }
            cases.append(SharedAnswers.Case(["result": result, "table": table, "key": kind], answer))
        }
        SharedAnswers.check("database", "editable-result", cases)
    }

    func testTheStatementsASaveRuns() {
        let dialects: [(String, SQLDialect)] = [
            ("postgres", .postgres), ("mysql", .mysql), ("sqlite", .sqlite), ("clickhouse", .clickhouse), ("bigquery", .bigquery), ("oracle", .oracle),
        ]
        let rows: [[String?]] = [["1", "it's", "10", "2026-01-01"], ["2", nil, "20", "2026-01-02"], [nil, "no key", "30", "2026-01-03"]]
        let result = try! EditableResult.match(resultColumns: ["id", "note", "total", "day"], tableColumns: ["id", "note", "total", "day"], key: Self.key("primary")).get()
        var plans: [(String, PendingEdits)] = []
        var one = PendingEdits()
        one.set(row: 0, column: 1, to: .text("new \\ 'value'"), original: "it's")
        one.set(row: 1, column: 1, to: .null, original: nil)
        one.delete(rows: [1])
        one.add([1: .text("added"), 2: .text("99")])
        one.add()
        plans.append(("mixed", one))
        var back = PendingEdits()
        back.set(row: 0, column: 1, to: .text("x"), original: "it's")
        back.set(row: 0, column: 1, to: .text("it's"), original: "it's")
        back.set(row: 1, column: 3, to: .text("2027-01-01"), original: "2026-01-02")
        plans.append(("set-back", back))
        var missing = PendingEdits()
        missing.set(row: 2, column: 1, to: .text("x"), original: "no key")
        plans.append(("no-key", missing))
        var past = PendingEdits()
        past.delete(rows: [7])
        plans.append(("past-the-rows", past))
        var readOnly = PendingEdits()
        readOnly.set(row: 0, column: 2, to: .text("11"), original: "10")
        plans.append(("read-only", readOnly))
        var absent = PendingEdits()
        absent.set(row: 0, column: 1, to: .absent, original: "it's")
        absent.add([0: .text("5"), 1: .text("line\nbreak\t\0")])
        plans.append(("absent", absent))
        var cases: [SharedAnswers.Case] = []
        for (name, edits) in plans {
            var answer: [String: Any] = ["count": edits.count, "empty": edits.isEmpty]
            for (dialectName, dialect) in dialects {
                do {
                    answer[dialectName] = try EditStatements.make(edits, rows: rows, result: result, dialect: dialect).map {
                        ["sql": $0.sql, "count": $0.countSQL.map { $0 as Any } ?? NSNull(), "expected": $0.expectedRows] as [String: Any]
                    }
                } catch let why as EditRefusal {
                    answer[dialectName] = ["refused": refusal(why)]
                } catch {
                    answer[dialectName] = ["refused": "\(error)"]
                }
            }
            answer["duplicate"] = PendingEdits.duplicate(rows[0], result: result).sorted { $0.key < $1.key }.map { [$0.key, Self.cell($0.value)] }
            cases.append(SharedAnswers.Case(["plan": name], answer))
        }
        SharedAnswers.check("database", "edit-statements", cases)
    }

    func testTokens() {
        let texts = [
            "SELECT a, `b c`, [d], \"e\"\"f\" FROM t -- x\n# y\n/* z */ WHERE n = 1.5e3 AND s = 'it''s \\' x'", "", "ä$1 _x 9abc", "[unclosed", "'open",
            "/* open", "a.b.*",
        ]
        SharedAnswers.check(
            "database", "edit-tokens",
            texts.map { text in
                SharedAnswers.Case(
                    ["text": text],
                    SQLTokens.tokens(text).map { token -> [String] in
                        switch token {
                        case .word(let word): ["word", word]
                        case .quoted(let name): ["quoted", name]
                        case .string: ["string"]
                        case .number: ["number"]
                        case .symbol(let symbol): ["symbol", symbol]
                        }
                    })
            })
    }
}
