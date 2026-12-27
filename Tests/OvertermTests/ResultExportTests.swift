import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// A result's rows as the formats people paste and save.
final class ResultExportTests: XCTestCase {
    private let columns = ["id", "note"]
    private let rows: [[String?]] = [["1", "a, \"b\""], ["2", nil], ["10", "it's"]]

    func testEachFormat() {
        XCTAssertEqual(ResultExport.text(.tsv, columns: columns, rows: rows), "id\tnote\n1\ta, \"b\"\n2\t\n10\tit's")
        XCTAssertEqual(ResultExport.text(.csv, columns: columns, rows: rows), "id,note\n1,\"a, \"\"b\"\"\"\n2,\n10,it's\n")
        XCTAssertEqual(
            ResultExport.text(.insert, columns: columns, rows: rows, table: "orders"),
            "INSERT INTO orders (id, note) VALUES (1, 'a, \"b\"');\nINSERT INTO orders (id, note) VALUES (2, NULL);\nINSERT INTO orders (id, note) VALUES (10, 'it''s');")
        XCTAssertEqual(ResultExport.text(.markdown, columns: columns, rows: [["1", "a|b"]]), "| id | note |\n| --- | --- |\n| 1 | a\\|b |")
        let json = ResultExport.text(.json, columns: columns, rows: [["1", nil]])
        XCTAssertTrue(json.contains("\"id\" : \"1\"") && json.contains("\"note\" : null"), json)
        XCTAssertEqual(
            ResultExport.text(.insert, columns: ["zip"], rows: [["01234"]], table: "t"), "INSERT INTO t (zip) VALUES ('01234');",
            "a leading zero is text")
    }

    /// A file's header row holds anything: its names stay names in an INSERT.
    func testANameIsNeverMoreThanAName() {
        for plain in ["id", "_x9", "Paid_At"] { XCTAssertEqual(ResultExport.plainName(plain), plain) }
        for (text, quoted) in [
            ("paid at", "\"paid at\""), ("9th", "\"9th\""), ("a-b", "\"a-b\""), ("ağırlık", "\"ağırlık\""), ("say \"x\"", "\"say \"\"x\"\"\""),
            ("a\r\nb\0c\u{2028}d", "\"a\r\nb c\u{2028}d\""), ("id\") VALUES (1); --", "\"id\"\") VALUES (1); --\""),
            ("a\"\u{301}); DROP TABLE x; --", "\"a\"\"\u{301}); DROP TABLE x; --\""),
        ] {
            XCTAssertEqual(ResultExport.plainName(text), quoted)
        }
        XCTAssertEqual(
            ResultExport.text(.insert, columns: ["id", "", "id) VALUES (1); DROP TABLE x; --"], rows: [["1", "2", "3"]], table: "of 2026"),
            "INSERT INTO \"of 2026\" (id, \"2\", \"id) VALUES (1); DROP TABLE x; --\") VALUES (1, 2, 3);")
        XCTAssertEqual(
            ResultExport.text(.insert, columns: ["", "1", "a\nb", "a b", ""], rows: [["1", "2", "3", "4", "5"]], table: "t"),
            "INSERT INTO t (\"2\", \"1\", \"a\nb\", \"a b\", \"5\") VALUES (1, 2, 3, 4, 5);", "no two columns become one")
        let written = ["1", "-2.5", "0", "0.5", "007", "-007", "1.", "1e3", "nan", "0x10", "+5", "it's", ""]
        XCTAssertEqual(
            ResultExport.text(.insert, columns: ["v"], rows: written.map { [$0] }, table: "t").components(separatedBy: "\n"),
            ["1", "-2.5", "0", "0.5", "'007'", "'-007'", "'1.'", "1e3", "'nan'", "'0x10'", "'+5'", "'it''s'", "''"].map { "INSERT INTO t (v) VALUES (\($0));" })
    }

    /// Windows' line break is one Character: neither a `\r` nor a `\n` to a comparison by Character.
    func testAWindowsLineBreakStaysInItsCell() {
        XCTAssertEqual(ResultExport.text(.csv, columns: ["note"], rows: [["a\r\n=1"], ["b"]]), "note\n\"a\r\n=1\"\nb\n")
        XCTAssertEqual(ResultExport.text(.tsv, columns: ["note"], rows: [["a\r\n=1\t2"], ["b\rc"], [nil]]), "note\na =1 2\nb c\n")
        XCTAssertEqual(ResultExport.text(.markdown, columns: ["note"], rows: [["a\r\nb"], ["c\rd"]]), "| note |\n| --- |\n| a b |\n| c d |")
        XCTAssertEqual(ListExport.csv(columns: ["note"], rows: [["\r\n=1"]]), "note\n\"'\r\n=1\"\n", "nor a formula")
    }

    func testSortingTakesNumbersAsNumbersAndNullsLast() {
        XCTAssertEqual(ResultExport.sorted(rows, by: 0, ascending: true).map { $0[0] }, ["1", "2", "10"])
        XCTAssertEqual(ResultExport.sorted(rows, by: 0, ascending: false).map { $0[0] }, ["10", "2", "1"])
        XCTAssertEqual(ResultExport.sorted(rows, by: 1, ascending: true).last?[1] as String??, .some(nil))
    }

    /// A join's two `id`s: one object can't hold both under one name, and it crashed.
    func testJSONKeepsColumnsOfTheSameName() throws {
        let json = ResultExport.text(.json, columns: ["id", "id", "id_2", "id"], rows: [["1", "2", "3", nil]])
        let object = try XCTUnwrap((JSONSerialization.jsonObject(with: Data(json.utf8)) as? [[String: Any]])?.first)
        XCTAssertEqual(object["id"] as? String, "1")
        XCTAssertEqual(object["id_3"] as? String, "2")
        XCTAssertEqual(object["id_2"] as? String, "3")
        XCTAssertTrue(object["id_4"] is NSNull)
    }
}
