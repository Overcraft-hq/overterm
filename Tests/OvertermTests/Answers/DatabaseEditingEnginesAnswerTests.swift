import XCTest

@testable import OvertermDatabase

/// Rows edited, each engine's own part, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): the statements that find a table's key and their
/// answers read, the statements a Save runs where an engine writes its own
/// (ClickHouse's mutations, BigQuery's casts and script, Oracle's ROWID), and
/// the words a Save lists and stops with.
final class DatabaseEditingEnginesAnswerTests: XCTestCase {
    private static func result(_ columns: [String], _ rows: [[String?]]) -> QueryResult {
        QueryResult(columns: columns, rows: rows)
    }

    private static func shape(_ result: QueryResult) -> [String: Any] {
        ["columns": result.columns, "rows": result.rows.map { row in row.map { $0.map { $0 as Any } ?? NSNull() } }]
    }

    private static func optional(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private static func key(_ key: TableKey?) -> Any {
        guard let key else { return NSNull() }
        let kind: Any =
            switch key.kind {
            case .primary: "primary"
            case .unique(let name): ["unique", name]
            case .rowid: "rowid"
            case .identity(let what): ["identity", what]
            }
        return [
            "schema": Self.optional(key.table.schema), "name": key.table.name, "kind": kind, "columns": key.columns,
            "read-only": key.readOnlyColumns.sorted(), "fixed": key.fixedColumns.sorted(), "label": Self.optional(key.label),
            "note": Self.optional(key.note), "summary": key.summary,
        ] as [String: Any]
    }

    private static func keyResult(_ found: Result<TableKey, EditRefusal>) -> Any {
        switch found {
        case .success(let found): key(found)
        case .failure(let why): ["refused": why.message]
        }
    }

    private static func statements(_ make: () throws -> [EditStatement]) -> Any {
        do {
            return try make().map {
                ["sql": $0.sql, "count": Self.optional($0.countSQL), "expected": $0.expectedRows, "note": Self.optional($0.note), "terminator": $0.terminator]
                    as [String: Any]
            }
        } catch let why as EditRefusal {
            return ["refused": why.message]
        } catch {
            return ["refused": "\(error)"]
        }
    }

    /// The edits each engine's statements are asked for, over the rows
    /// `rows` read: `id` the key, `note` text, `total` a number, `day` fixed
    /// where a key says so.
    static let rows: [[String?]] = [["1", "it's", "10", "2026-01-01"], ["2", nil, "20", "2026-01-02"], [nil, "no key", "30", "2026-01-03"]]

    static func plans() -> [(String, PendingEdits)] {
        var plans: [(String, PendingEdits)] = []
        var mixed = PendingEdits()
        mixed.set(row: 0, column: 1, to: .text("new \\ 'value'\n"), original: "it's")
        mixed.set(row: 1, column: 1, to: .null, original: nil)
        mixed.delete(rows: [1])
        mixed.add([1: .text("added"), 2: .text("99")])
        plans.append(("mixed", mixed))
        var empty = PendingEdits()
        empty.add()
        plans.append(("empty-row", empty))
        var day = PendingEdits()
        day.set(row: 0, column: 3, to: .text("2027-01-01"), original: "2026-01-01")
        plans.append(("fixed-column", day))
        var total = PendingEdits()
        total.set(row: 1, column: 2, to: .text("21"), original: "20")
        total.add([0: .text("7"), 3: .text("2026-02-02")])
        plans.append(("typed", total))
        var missing = PendingEdits()
        missing.delete(rows: [2])
        plans.append(("no-key", missing))
        var readOnly = PendingEdits()
        readOnly.set(row: 0, column: 2, to: .text("11"), original: "10")
        plans.append(("read-only", readOnly))
        var past = PendingEdits()
        past.set(row: 9, column: 1, to: .text("x"), original: nil)
        plans.append(("past-the-rows", past))
        return plans
    }

    static func editable(_ key: TableKey, types: [String] = []) -> EditableResult {
        var result = try! EditableResult.match(resultColumns: ["id", "note", "total", "day"], tableColumns: ["id", "note", "total", "day"], key: key).get()
        result.types = types
        return result
    }

    func testTheWordsASaveSays() {
        var cases: [SharedAnswers.Case] = []
        let lists: [[(String, String)]] = [
            [], [("DELETE FROM t WHERE id = 1", ";")], [("UPDATE t SET a = 1", ";"), ("POST /i/_doc\n{\"a\": 1}", "\n"), ("INSERT INTO t () VALUES ()", ";")],
        ]
        for list in lists {
            let statements = list.map { sql, terminator in
                var statement = EditStatement(sql: sql)
                statement.terminator = terminator
                return statement
            }
            cases.append(SharedAnswers.Case(["listing": list.map { [$0.0, $0.1] }], EditStatement.listing(statements)))
        }
        for (index, changed, sql) in [(0, 0, "UPDATE t SET a = 1 WHERE id = 1"), (3, 2, "DELETE FROM \"t\" WHERE \"id\" = '7'")] {
            cases.append(SharedAnswers.Case(["wrong-count": [index, changed, sql] as [Any]], EditApplyError.wrongCount(index: index, changed: changed, sql: sql)))
        }
        SharedAnswers.check("database", "edit-save", cases)
    }

    func testPostgres() {
        var cases: [SharedAnswers.Case] = []
        for table in [TableName(schema: "public", name: "orders"), TableName(schema: nil, name: "it's \"odd\"")] {
            let regclass = SQLDialect.postgres.literal(SQLDialect.postgres.qualified(table))
            cases.append(SharedAnswers.Case(["key-sql": [Self.optional(table.schema), table.name]], PostgresOps.keySQL(regclass: regclass)))
        }
        let columns = ["schema", "name", "index", "is_primary", "column", "not_null"]
        let results: [[[String?]]] = [
            [["public", "orders", "orders_pkey", "t", "id", "t"], ["public", "orders", "orders_pkey", "t", "region", "t"], ["public", "orders", "orders_code", "f", "code", "t"]],
            [["s", "t", "t_a", "f", "a", "f"], ["s", "t", "t_b", "f", "b", "t"], ["s", "t", "t_b", "f", "c", "true"]],
            [["s", "t", "t_a", "f", "a", "f"]], [], [["s", "t", nil, "t", "a", "t"], ["s", "t", "t_pk", "t", nil, "t"]],
        ]
        for rows in results {
            let result = Self.result(columns, rows)
            cases.append(SharedAnswers.Case(["key": Self.shape(result)], Self.key(PostgresOps.key(result))))
        }
        SharedAnswers.check("database", "edit-postgres", cases)
    }

    func testMySQL() {
        var cases: [SharedAnswers.Case] = []
        let dialect = SQLDialect.mysql
        for (schema, table) in [("DATABASE()", "orders"), (dialect.literal("shop"), "it's \\ odd")] {
            cases.append(SharedAnswers.Case(["key-sql": [schema, table]], MySQLOps.keySQL(schema: schema, table: dialect.literal(table))))
            cases.append(SharedAnswers.Case(["column-kinds-sql": [schema, table]], MySQLOps.columnKindsSQL(schema: schema, table: dialect.literal(table))))
        }
        let columns = ["schema", "name", "index", "column", "nullable", "sub_part"]
        let results: [[[String?]]] = [
            [["shop", "orders", "PRIMARY", "id", "", nil], ["shop", "orders", "code", "code", "", nil]],
            [["shop", "t", "a_prefix", "a", "", "10"], ["shop", "t", "b_null", "b", "YES", nil], ["shop", "t", "c_ok", "c", "", nil], ["shop", "t", "c_ok", "d", "", nil]],
            [["shop", "t", "functional", nil, "", nil]], [], [["shop", "t", nil, "a", "", nil]],
        ]
        for rows in results {
            let result = Self.result(columns, rows)
            cases.append(SharedAnswers.Case(["key": Self.shape(result)], Self.key(MySQLOps.key(result))))
        }
        let kinds = Self.result(
            ["name", "type", "extra"],
            [
                ["id", "int", "auto_increment"], ["total", "decimal", "VIRTUAL GENERATED"], ["sum", "int", "stored generated"], ["m", "int", "PERSISTENT GENERATED"],
                ["photo", "LONGBLOB", ""], ["where", "point", nil], ["note", "varchar", ""], [nil, "blob", ""],
            ])
        cases.append(SharedAnswers.Case(["read-only": Self.shape(kinds)], MySQLOps.readOnlyColumns(kinds).sorted()))
        SharedAnswers.check("database", "edit-mysql", cases)
    }

    func testSQLite() {
        var cases: [SharedAnswers.Case] = []
        let columns = ["cid", "name", "type", "notnull", "dflt_value", "pk", "hidden"]
        let asks: [(String, [[String?]], [(name: String, columns: [String])], Bool)] = [
            ("primary", [["0", "b", "TEXT", "1", nil, "2", "0"], ["1", "a", "INTEGER", "1", nil, "1", "0"], ["2", "pic", "blob", "0", nil, "0", "0"]], [], false),
            ("unique", [["0", "a", "TEXT", "0", nil, "0", "0"], ["1", "b", "TEXT", "1", nil, "0", "0"], ["2", "g", "INT", "0", nil, "0", "2"]], [("t_a", ["a"]), ("t_b", ["b"])], false),
            ("rowid", [["0", "a", "TEXT", "0", nil, "0", "0"], ["1", "v", "", "0", nil, "0", "3"]], [("t_e", [])], false),
            ("none", [["0", "a", "TEXT", "0", nil, "0", "0"]], [], true),
        ]
        for (name, rows, indexes, withoutRowid) in asks {
            let info = Self.result(columns, rows)
            let key = SQLiteOps.key(TableName(schema: "main", name: name), info: info, uniqueIndexes: indexes, withoutRowid: withoutRowid)
            cases.append(
                SharedAnswers.Case(
                    ["table": name, "info": Self.shape(info), "indexes": indexes.map { [$0.name, $0.columns] as [Any] }, "without-rowid": withoutRowid],
                    Self.key(key)))
        }
        SharedAnswers.check("database", "edit-sqlite", cases)
    }

    func testClickHouse() {
        var cases: [SharedAnswers.Case] = []
        for expression in ["id", "id, ts", "`a b`", "`we\\`ird`, x", "toDate(ts)", "", " , id", "a,,b", "`", "id\t,\tts"] {
            cases.append(SharedAnswers.Case(["plain-columns": expression], ClickHouseOps.plainColumns(expression).map { $0 as Any } ?? NSNull()))
        }
        for type in [
            "String", "Array(String)", "Nullable(Map(String, Int8))", "LowCardinality(Nullable(String))", "LowCardinality(Nullable(JSON))", "Tuple(a Int8)",
            "Dynamic", "Variant(Int8, String)", "DateTime64(3)", "LowCardinality(", "Nullable(Array",
        ] {
            cases.append(SharedAnswers.Case(["unwritable": type], ClickHouseOps.isUnwritable(type)))
        }
        let tableColumns = ["database", "name", "engine", "primary_key", "sorting_key", "partition_key"]
        let columnColumns = ["name", "type", "default_kind", "is_in_sorting_key", "is_in_partition_key"]
        let plain: [[String?]] = [
            ["id", "UInt64", "", "1", "0"], ["note", "String", "", "0", "0"], ["total", "Array(UInt8)", "", "0", "0"], ["day", "Date", "", "1", "1"],
            ["m", "UInt8", "MATERIALIZED", "0", "0"],
        ]
        let asks: [([String?], [[String?]])] = [
            (["shop", "orders", "MergeTree", "id", "id, day", "day"], plain), (["shop", "orders", "ReplacingMergeTree", "id", "id", ""], plain),
            (["shop", "orders", "", "", "", ""], plain), (["shop", "orders", "MergeTree", "", "", ""], plain), (["shop", "orders", "MergeTree", "", "id", ""], plain),
            (["shop", "orders", "MergeTree", "toDate(day)", "", ""], plain), (["shop", "orders", "SharedMergeTree", "n", "", ""], [["n", "Nullable(UInt8)", "", "1", "0"]]),
            ([nil, "orders", "ReplicatedMergeTree", "`id`", "", ""], plain),
        ]
        for (table, columns) in asks {
            let row = ResultRow.rows(of: Self.result(tableColumns, [table]))[0]
            let columnsResult = Self.result(columnColumns, columns)
            cases.append(
                SharedAnswers.Case(
                    ["key": ["table": Self.shape(Self.result(tableColumns, [table])), "columns": Self.shape(columnsResult)]],
                    Self.keyResult(ClickHouseOps.key(row, columns: columnsResult))))
        }
        var key = TableKey(
            table: TableName(schema: "shop", name: "orders"), kind: .primary, columns: ["id"], readOnlyColumns: ["total"], fixedColumns: ["day"])
        key.label = "mutations"
        let result = Self.editable(key)
        for (name, edits) in Self.plans() {
            cases.append(
                SharedAnswers.Case(["statements": name], Self.statements { try ClickHouseOps.editStatements(edits, rows: Self.rows, result: result) }))
        }
        for index in [0, 1, 3] {
            cases.append(SharedAnswers.Case(["stopped": index], ClickHouseOps.stopped(index: index, found: index * 2, sql: "ALTER TABLE t UPDATE a = 1 WHERE id = 1")))
            cases.append(SharedAnswers.Case(["failed": index], ClickHouseOps.failed(index: index, error: "Code: 62. Syntax error", sql: "DELETE FROM t WHERE id = 1")))
        }
        cases.append(SharedAnswers.Case(["note": "mutation"], ClickHouseOps.mutationNote))
        SharedAnswers.check("database", "edit-clickhouse", cases)
    }

    func testBigQuery() {
        var cases: [SharedAnswers.Case] = []
        let schema = BigQueryOps.informationSchema(project: "my-project", dataset: "shop`s")
        cases.append(SharedAnswers.Case(["information-schema": ["my-project", "shop`s"]], schema))
        cases.append(SharedAnswers.Case(["key-sql": "orders"], BigQueryOps.keySQL(schema: schema, table: SQLDialect.bigquery.literal("orders"))))
        let tables: [(String?, String, String)] = [
            (nil, "shop.orders", ""), (nil, "p.shop.orders", ""), (nil, ".orders", ""), (nil, "orders", "shop"), (nil, "orders", ""), ("other", "orders", "shop"),
            (nil, "a..b", ""),
        ]
        for (dataset, name, defaultDataset) in tables {
            let found = BigQueryOps.table(TableName(schema: dataset, name: name), defaultDataset: defaultDataset)
            cases.append(
                SharedAnswers.Case(
                    ["table": [Self.optional(dataset), name, defaultDataset]],
                    found.map { ["schema": Self.optional($0.schema), "name": $0.name] as [String: Any] } ?? NSNull()))
        }
        for type in ["STRUCT<a INT64>", "array<string>", "JSON", "BYTES", "GEOGRAPHY", "RANGE<DATE>", "STRING", "INT64", "NUMERIC(10, 2)"] {
            cases.append(SharedAnswers.Case(["unwritable": type], BigQueryOps.isUnwritable(type)))
        }
        for type in ["INT64", " NUMERIC(10, 2) ", "STRING", "string(10)", "", "TIMESTAMP\n", "INT64; DROP", "9INT", "DATE\n\n", "BIGNUMERIC\u{00A0}", "INT64\r\n"] {
            cases.append(SharedAnswers.Case(["cast": type], BigQueryOps.cast("'5'", to: type)))
        }
        let columns = Self.result(
            ["column_name", "data_type"], [["id", "INT64"], ["note", "STRING"], ["total", "ARRAY<INT64>"], ["day", "DATE"], [nil, "INT64"], ["x", nil]])
        let types = BigQueryOps.types(columns)
        cases.append(SharedAnswers.Case(["types": Self.shape(columns)], ["types": types.types, "order": types.order] as [String: Any]))
        let constraints = Self.result(["column_name", "ordinal_position"], [["id", "1"], ["day", "2"]])
        for (type, keyed) in [("BASE TABLE", true), ("VIEW", true), ("MATERIALIZED VIEW", true), ("BASE TABLE", false)] {
            let found = BigQueryOps.key(
                TableName(schema: "shop", name: "orders"), tableType: type, constraints: keyed ? constraints : QueryResult(), columns: columns)
            cases.append(SharedAnswers.Case(["key": [type, keyed] as [Any]], Self.keyResult(found)))
        }
        var key = TableKey(table: TableName(schema: "shop", name: "orders"), kind: .primary, columns: ["id"], readOnlyColumns: ["total"])
        key.label = "key not enforced"
        let result = Self.editable(key, types: ["INT64", "STRING", "ARRAY<INT64>", "DATE"])
        for (name, edits) in Self.plans() {
            let made = Self.statements { try BigQueryOps.editStatements(edits, rows: Self.rows, result: result) }
            var answer: [String: Any] = ["statements": made]
            if let made = try? BigQueryOps.editStatements(edits, rows: Self.rows, result: result) { answer["script"] = BigQueryOps.script(made) }
            cases.append(SharedAnswers.Case(["statements": name], answer))
        }
        cases.append(SharedAnswers.Case(["note": "save"], BigQueryOps.saveNote))
        SharedAnswers.check("database", "edit-bigquery", cases)
    }

    func testOracle() {
        var cases: [SharedAnswers.Case] = []
        for (schema, name, current) in [(nil, "orders", "SHOP"), ("shop", "Orders", ""), ("SHOP", "ORDERS", "x"), (nil, "straße", "app")] as [(String?, String, String)] {
            let found = OracleOps.candidates(TableName(schema: schema, name: name), currentSchema: current)
            cases.append(
                SharedAnswers.Case(
                    ["candidates": [Self.optional(schema), name, current]], found.map { ["schema": Self.optional($0.schema), "name": $0.name] as [String: Any] }))
        }
        let owner = DatabaseDrivers.literal("SHOP"), table = DatabaseDrivers.literal("it's")
        cases.append(SharedAnswers.Case(["key-sql": "SHOP.it's"], OracleOps.keySQL(owner: owner, table: table)))
        cases.append(SharedAnswers.Case(["columns-sql": "SHOP.it's"], OracleOps.columnsSQL(owner: owner, table: table)))
        let constraintColumns = ["index", "kind", "column", "nullable"]
        let columnColumns = ["name", "type", "type_owner", "virtual", "generation"]
        let columns: [[String?]] = [
            ["ID", "NUMBER", nil, "NO", "BY DEFAULT"], ["NOTE", "VARCHAR2", nil, "NO", nil], ["BODY", "CLOB", nil, "NO", nil], ["TOTAL", "NUMBER", nil, "YES", nil],
            ["SEQ", "NUMBER", nil, "NO", "ALWAYS"], ["SHAPE", "SDO_GEOMETRY", "MDSYS", "NO", nil], ["AT", "TIMESTAMP(6) WITH TIME ZONE", nil, "NO", nil],
            ["LONGER", "LONG RAW", nil, "NO", nil], ["RID", "ROWID", nil, "NO", nil], ["V", "VECTOR(3)", nil, "NO", nil], ["LONGISH", "LONGVARCHAR", nil, "NO", nil],
        ]
        let asks: [(String, [[String?]], Bool)] = [
            ("primary", [["ORDERS_PK", "P", "ID", "N"], ["ORDERS_UK", "U", "NOTE", "N"]], true), ("unique", [["U1", "U", "A", "Y"], ["U2", "U", "B", "N"], ["U2", "U", "C", "N"]], true),
            ("rowid", [["U1", "U", "A", "Y"]], true), ("iot", [], false), ("empty", [[nil, "P", "ID", "N"]], true),
        ]
        for (name, constraints, heap) in asks {
            let found = OracleOps.key(
                TableName(schema: "SHOP", name: name.uppercased()), heap: heap, constraints: Self.result(constraintColumns, constraints),
                columns: Self.result(columnColumns, columns))
            cases.append(
                SharedAnswers.Case(
                    [
                        "key": [
                            "table": name, "heap": heap, "constraints": Self.shape(Self.result(constraintColumns, constraints)),
                            "columns": Self.shape(Self.result(columnColumns, columns)),
                        ] as [String: Any]
                    ],
                    Self.key(found)))
        }
        for (kind, keyColumns) in [("primary", ["id"]), ("rowid", ["rowid"])] {
            let key =
                kind == "rowid"
                ? TableKey(table: TableName(schema: "SHOP", name: "ORDERS"), kind: .rowid, columns: keyColumns, readOnlyColumns: ["total"])
                : TableKey(table: TableName(schema: "SHOP", name: "ORDERS"), kind: .primary, columns: keyColumns, readOnlyColumns: ["total"])
            let result: EditableResult
            if kind == "rowid" {
                result = try! EditableResult.match(resultColumns: ["rowid", "note", "total", "day"], tableColumns: ["note", "total", "day"], key: key).get()
            } else {
                result = Self.editable(key)
            }
            for (name, edits) in Self.plans() {
                cases.append(
                    SharedAnswers.Case(["statements": [kind, name]], Self.statements { try OracleOps.editStatements(edits, rows: Self.rows, result: result) }))
            }
        }
        cases.append(SharedAnswers.Case(["nls": "read"], OracleOps.nlsReadSQL))
        cases.append(SharedAnswers.Case(["nls": "set"], OracleOps.nlsSetStatements))
        let saved: [[String?]] = [["NLS_DATE_FORMAT", "DD-MON-RR"], ["NLS_NUMERIC_CHARACTERS", ",."], ["NLS_LANGUAGE", "TURKISH"], ["NLS_TIMESTAMP_FORMAT", nil], ["x"], []]
        cases.append(SharedAnswers.Case(["nls-restore": saved.map { row in row.map(Self.optional) }], OracleOps.nlsRestoreStatements(saved)))
        cases.append(SharedAnswers.Case(["note": "empty-is-null"], OracleOps.emptyIsNull))
        cases.append(SharedAnswers.Case(["note": "rowid"], OracleOps.rowidNote))
        SharedAnswers.check("database", "edit-oracle", cases)
    }
}
