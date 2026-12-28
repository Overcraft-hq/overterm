import XCTest

@testable import OvertermCore

/// A list as CSV or TSV with every cell inert (`ListExport`), and what a
/// status dot says besides its colour (`StatusDotKind`, `StatusShapes`), for
/// the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class ListExportAnswerTests: XCTestCase {
    static let cells = [
        "", "plain", "=1+1", "=HYPERLINK(\"http://x\")", "+1", "+", "@SUM(A1)", "@", "\tx", "\rx", "\r\nx", "\nx", "-", "-1", "-1.5", "-.5", "-5.", "-1e3",
        "-1E-3", "-inf", "-Infinity", "-nan", "-NaN", "-0x1p3", "-0x10", "-1_000", "-1,5", "- 1", "-1 ", "-x", "--", "-=1", "-\u{301}", "-é", "1", "a=b",
        " =1", "'=1", "ok, with \"quotes\"", "line\nbreak", "tab\tinside", "é", "😀", "=😀", "-😀",
    ]

    func testACellMadeInert() {
        SharedAnswers.check("database", "list-export-inert", Self.cells.map { SharedAnswers.Case(["cell": $0], ListExport.inert($0)) })
    }

    func testAListAsText() {
        let lists: [(String, [String], [[String]])] = [
            ("pods", ["NAME", "STATUS", "AGE"], [["web-1", "Running", "3m"], ["=evil()", "-1", "-x"]]),
            ("quoted", ["a,b", "c\"d"], [["one, two", "say \"hi\""], ["line\nbreak", "cr\rhere"]]),
            ("formula header", ["=NAME", "@who"], [["+1", "\tTab"]]),
            ("empty", ["A"], []),
            ("ragged", ["A", "B"], [["only"], ["x", "y", "z"]]),
            ("unicode", ["名前"], [["é"], ["-😀"]]),
        ]
        var cases: [SharedAnswers.Case] = []
        for (name, columns, rows) in lists {
            for format in [ResultExport.Format.csv, .tsv] {
                cases.append(
                    SharedAnswers.Case(
                        ["list": name, "format": format.rawValue, "columns": columns, "rows": rows],
                        ListExport.text(format, columns: columns, rows: rows)))
            }
        }
        SharedAnswers.check("database", "list-export-text", cases)
    }

    func testAStatusDotsShape() {
        var cases: [SharedAnswers.Case] = []
        for kind in StatusDotKind.allCases {
            for differentiate in [false, true] {
                let shape: Any =
                    switch kind.shape(differentiate: differentiate) {
                    case .dot: "dot"
                    case .ring: "ring"
                    case .symbol(let name): ["symbol": name]
                    }
                cases.append(SharedAnswers.Case(["kind": kind.rawValue, "differentiate": differentiate], ["shape": shape, "word": kind.word]))
            }
        }
        SharedAnswers.check("settings", "status-dot", cases)
    }

    func testWhetherDotsTakeShapes() {
        var cases: [SharedAnswers.Case] = []
        for override in [nil, false, true] as [Bool?] {
            for always in [false, true] {
                for system in [false, true] {
                    cases.append(
                        SharedAnswers.Case(
                            ["override": override as Any? ?? NSNull(), "always": always, "system": system],
                            StatusShapes.decide(override: override, always: always, system: system)))
                }
            }
        }
        SharedAnswers.check("settings", "status-shapes", cases)
    }
}
