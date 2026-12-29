import XCTest

@testable import OvertermDatabase

/// A result's fetched rows searched, a selection summed, a value laid out,
/// Load More's next limit, and where a browsed statement goes back into the
/// console (DB-G6), for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseInspectionAnswerTests: XCTestCase {
    static let rows: [[String?]] = [
        ["1", "Ada Quokka", nil], ["2", "Grace", "admin"], ["3", "ada", "admin"], ["4", "Çağla", "İstanbul"], ["5", "9.5", " 20 "],
    ]

    func testSearch() {
        var cases: [SharedAnswers.Case] = []
        for text in ["", "ADA", "ada admin", "nobody", "  grace  ", "çağla", "ÇAĞLA", "istanbul", "9.5", "null"] {
            for (name, columns) in [("all", nil), ("second", [1]), ("third and first", [2, 0]), ("past the end", [7])] as [(String, [Int]?)] {
                cases.append(
                    SharedAnswers.Case(
                        ["text": text, "columns": name], ResultSearch.matching(Self.rows, text, columns: columns)))
            }
        }
        SharedAnswers.check("database", "inspection-search", cases)
    }

    func testSummary() {
        let columns = ["id", "total", "note"]
        let rows: [[String?]] = [["1", "9.5", "a"], ["2", "20", nil], ["3", nil, "c"], ["4", " 1e3 ", "-2.25"], ["5", "x", "0.1"]]
        let picks: [(String, [Int], Int?)] = [
            ("none", [], 1), ("one", [0], 1), ("numbers", [0, 1, 2], 1), ("text", [0, 1, 2], 2), ("no column", [0, 1], nil),
            ("exponent", [0, 3], 1), ("a word among them", [0, 4], 1), ("past the end", [0, 1], 9), ("notes", [3, 4], 2),
        ]
        var cases: [SharedAnswers.Case] = []
        for (name, picked, column) in picks {
            let selection = ResultSelection(columns: columns, rows: picked.map { rows[$0] }, column: column)
            cases.append(SharedAnswers.Case(["summary": name], selection.summary.map { $0 as Any } ?? NSNull()))
        }
        for value in [1_234_567, 1.0 / 3.0, -2.5, 0.1 + 0.2, 1e15, 1e16, -0.00004, 100.10] {
            cases.append(SharedAnswers.Case(["number": value], ResultSelection.number(value)))
        }
        SharedAnswers.check("database", "inspection-summary", cases)
    }

    func testPretty() {
        let values = [
            #"{"b":1,"a":[1,2]}"#, "  [1, {\"z\": null, \"y\": \"a/b\"}]\n", "plain", "{not json", "[]", "{}", #"{"n": 1.5, "t": true}"#, "42",
            #"{"é": "ü", "a": {"c": [], "b": {}}}"#,
        ]
        SharedAnswers.check(
            "database", "inspection-pretty",
            values.map { SharedAnswers.Case($0, ["pretty": ValueInspector.pretty($0), "json": ValueInspector.isJSON($0)]) })
    }

    func testNextLimit() {
        let pairs: [(Int?, Int)] = [(nil, 500), (500, 500), (1000, 500), (999_800, 500), (1_000_000, 500), (nil, 2_000_000)]
        SharedAnswers.check(
            "database", "inspection-next-limit",
            pairs.map { limit, step in
                SharedAnswers.Case(["limit": limit.map { $0 as Any } ?? NSNull(), "step": step], SQLConsole.nextLimit(after: limit, step: step))
            })
    }

    func testPlace() {
        let text = "SELECT * FROM t;\nSELECT * FROM u LIMIT 5;\n\nSELECT * FROM t;\n"
        let statements = [NSRange(location: 0, length: 15), NSRange(location: 17, length: 23), NSRange(location: 43, length: 15)]
        let asks: [([String], Int)] = [
            (["SELECT * FROM t"], 0), (["SELECT * FROM t"], 50), (["SELECT * FROM t;"], 0), (["  SELECT * FROM u LIMIT 5\n"], 0),
            (["SELECT * FROM v", "SELECT * FROM u LIMIT 5"], 0), (["SELECT * FROM v"], 0), ([], 0), (["SELECT * FROM t"], 30),
        ]
        var cases: [SharedAnswers.Case] = []
        for (forms, caret) in asks {
            let found = SQLConsole.place(of: forms, in: text, statements: statements, caret: caret)
            cases.append(
                SharedAnswers.Case(
                    ["forms": forms, "caret": caret], found.map { [$0.location, $0.length] as Any } ?? NSNull()))
        }
        SharedAnswers.check("database", "inspection-place", cases)
    }
}
