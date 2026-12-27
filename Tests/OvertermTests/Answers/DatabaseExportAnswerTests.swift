import XCTest

@testable import OvertermCore

/// A result's rows as text, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): every format, a column's type, names SQL takes,
/// and rows put in a column's order.
final class DatabaseExportAnswerTests: XCTestCase {
    /// `ResultExportTests`' results, and the awkward ones.
    static let results: [(columns: [String], rows: [[String?]], table: String)] = [
        (["id", "note"], [["1", "a, \"b\""], ["2", nil], ["10", "it's"]], "orders"),
        (["id", "note"], [["1", "a|b"]], "t"),
        (["id", "note"], [["1", nil]], "t"),
        (["zip"], [["01234"]], "t"),
        (["id", "", "id) VALUES (1); DROP TABLE x; --"], [["1", "2", "3"]], "of 2026"),
        (["", "1", "a\nb", "a b", ""], [["1", "2", "3", "4", "5"]], "t"),
        (["v"], [["0"], ["-0"], ["0.5"], ["-12.5"], ["1e3"], ["nan"], ["inf"], ["0x10"], ["007"], ["-007"], ["1."], [".5"], ["12"], ["-"], [""], ["1 "]], "t"),
        (["note"], [["a\r\n=1"], ["b"]], "t"),
        (["note"], [["a\r\n=1\t2"], ["b\rc"], [nil]], "t"),
        (["note"], [["a\r\nb"], ["c\rd"]], "t"),
        (["id", "id", "id_2", "id"], [["1", "2", "3", nil]], "t"),
        ([], [], "t"),
        (["a"], [], "t"),
        ([], [[]], "t"),
        (["a", "b"], [["1"], ["1", "2", "3"]], "t"),
        (["B", "a", "b", "A", "a 1", "a1", "a10", "a9", "é", "e", "_", "1", "01"], [["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13"]], "t"),
        (["json"], [["{\"a\": [1, \"/\"]}"], ["\u{1}\u{8}\u{c}\u{1f}\u{7f}\u{2028}😀\\"], ["tab\there"]], "s.t"),
        (["Ü ber", "\"q\"", "ctl\u{1}\u{200B}x", "tab\tname", "line\u{2028}x"], [["é", "it''s", nil, "|", "x\u{85}y"]], "Schema.Table Name"),
        (["n"], [["a\u{0301}\tb"], ["\n"], ["\r"], ["\r\n\r\n"]], ""),
    ]

    func testEveryFormat() {
        var cases: [SharedAnswers.Case] = []
        for (columns, rows, table) in Self.results {
            var answer: [String: Any] = [:]
            for format in ResultExport.Format.allCases {
                answer[format.rawValue] = ResultExport.text(format, columns: columns, rows: rows, table: table)
            }
            answer["tsv-no-header"] = ResultExport.text(.tsv, columns: columns, rows: rows, table: table, header: false)
            answer["csv-no-header"] = ResultExport.text(.csv, columns: columns, rows: rows, table: table, header: false)
            let style = ResultExport.InsertStyle(
                identifier: { "[\($0)]" }, literal: { "«\($0)»" }, types: ["int4", "text", "Nullable(Decimal(9, 2))", "", "BIGINT UNSIGNED"])
            answer["insert-styled"] = ResultExport.text(.insert, columns: columns, rows: rows, table: table, insert: style)
            let input: [String: Any] = ["columns": columns, "rows": rows.map { $0.map { $0.map { $0 as Any } ?? NSNull() } }, "table": table]
            cases.append(SharedAnswers.Case(input, answer))
        }
        SharedAnswers.check("database", "export", cases)
    }

    func testFormatsNames() {
        SharedAnswers.check(
            "database", "export-formats",
            ResultExport.Format.allCases.map { SharedAnswers.Case(["format": $0.rawValue], ["title": $0.title, "extension": $0.fileExtension]) })
    }

    func testAColumnTypeThatHoldsANumber() {
        let types = [
            "int4", "BIGINT", "Int64", "UInt8", "NUMERIC(10,2)", "Decimal(18, 4)", "FLOAT64", "double precision", "REAL", "text", "varchar(20)",
            "Nullable(Int32)", "LowCardinality(Nullable(Float64))", "Nullable(LowCardinality(String))", "nullable()", "  int  ", "int unsigned",
            "INT(11) UNSIGNED", "tinyint(1)", "", "integer[]", "\tmoney\t", "int\n", "numeric (5)", "Nullable(Int32", "bignumeric", "HUGEINT",
            "double", "double  precision", "ınt", "DECİMAL",
        ]
        SharedAnswers.check("database", "numeric-type", types.map { SharedAnswers.Case(["type": $0], ResultExport.isNumeric($0)) })
    }

    func testANameAsSQLTakesIt() {
        let names = [
            "id", "_x9", "Paid_At", "9lives", "a b", "a\"b", "", "é", "ctl\u{1}x", "tab\tx", "line\nx", "zw\u{200B}x", "bidi\u{202E}x", "x\u{7f}",
            "x\u{85}y", "x.y", "A1_",
        ]
        SharedAnswers.check("database", "plain-name", names.map { SharedAnswers.Case(["name": $0], ResultExport.plainName($0)) })
    }

    func testRowsInAColumnsOrder() {
        let tables: [[[String?]]] = [
            [["10", "b"], ["2", nil], ["1", "a"]],
            [["b"], ["B"], ["a"], ["A"], ["a10"], ["a9"], ["a 1"], [nil], ["é"], ["e"], ["_x"], ["01"], ["1"], ["x2"], ["X2"], ["x02"]],
            [["1.5"], ["-3"], ["1e2"], ["inf"], ["-inf"], ["abc"], ["0x10"], ["2"], [nil], ["10"]],
            [[], ["x"], ["y", "1"], []],
            [],
        ]
        var cases: [SharedAnswers.Case] = []
        for rows in tables {
            for column in 0...1 {
                for ascending in [true, false] {
                    let input: [String: Any] = ["rows": rows.map { $0.map { $0.map { $0 as Any } ?? NSNull() } }, "column": column, "ascending": ascending]
                    cases.append(SharedAnswers.Case(input, ResultExport.sortedIndexes(rows, by: column, ascending: ascending)))
                }
            }
        }
        SharedAnswers.check("database", "sorted", cases)
    }
}
