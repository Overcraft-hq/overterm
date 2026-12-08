import AppKit
import XCTest

@testable import OvertermCore

/// Code folding (EDIT-N10): where foldable ranges come from — tree-sitter,
/// a language server, the indentation — how they merge, and a fold as
/// the characters it hides, moved by edits.
final class CodeFoldingTests: XCTestCase {
    private func tree(_ text: String, _ file: String) -> [FoldRange]? {
        let language = EditorLanguage.language(for: URL(fileURLWithPath: file))!
        let document = SyntaxDocument(language: language)
        document.reset(Array(text.utf16), version: 1)
        return document.foldRangesNow()
    }

    private func pairs(_ ranges: [FoldRange]?) -> [[Int]] { (ranges ?? []).map { [$0.start, $0.end] } }

    // MARK: Tree-sitter

    func testSwiftFoldsTypesFunctionsAndBlocks() {
        let text = """
            import Foundation

            struct Greeter {
                let name: String

                func greet() -> String {
                    if name.isEmpty {
                        return "hi"
                    }
                    return "hi \\(name)"
                }
            }

            """
        let found = pairs(tree(text, "a.swift"))
        XCTAssertTrue(found.contains([2, 11]), "the struct, through its brace: \(found)")
        XCTAssertTrue(found.contains([5, 10]), "the function: \(found)")
        XCTAssertTrue(found.contains([6, 8]), "the if's block: \(found)")
        XCTAssertFalse(found.contains { $0[0] == 0 }, "an import folds nothing: \(found)")
    }

    func testJSONFoldsObjectsAndArrays() {
        let text = """
            {
              "name": "overterm",
              "scripts": {
                "build": "swift build",
                "test": "swift test"
              },
              "files": [
                "a",
                "b"
              ]
            }

            """
        let found = pairs(tree(text, "package.json"))
        XCTAssertEqual(found, [[0, 10], [2, 5], [6, 9]])
    }

    func testPythonFoldsFromTheHeaderLine() {
        let text = """
            class Shape:
                def area(self):
                    if self.round:
                        return 3
                    else:
                        return 4

                def name(self):
                    return "shape"

            """
        let found = pairs(tree(text, "shape.py"))
        XCTAssertTrue(found.contains([0, 8]), "the class: \(found)")
        XCTAssertTrue(found.contains([1, 5]), "a method, from its def line: \(found)")
        XCTAssertTrue(found.contains([2, 3]), "the if's own block, not its else: \(found)")
        XCTAssertTrue(found.contains([4, 5]), "the else's: \(found)")
        XCTAssertTrue(found.contains([7, 8]), "the second method: \(found)")
    }

    func testTypeScriptFoldsClassesFunctionsAndLiterals() {
        let text = """
            export class Store {
              items: string[] = [];

              add(item: string) {
                this.items.push(item);
              }
            }

            const config = {
              port: 8080,
              host: "localhost",
            };

            function main() {
              return new Store();
            }

            """
        let found = pairs(tree(text, "store.ts"))
        XCTAssertTrue(found.contains([0, 6]), "the class: \(found)")
        XCTAssertTrue(found.contains([3, 5]), "the method: \(found)")
        XCTAssertTrue(found.contains([8, 11]), "the object literal: \(found)")
        XCTAssertTrue(found.contains([13, 15]), "the function: \(found)")
    }

    func testYAMLFoldsAKeyFromItsLineAndNeverTheWholeFile() {
        let text = "first:\n  spec:\n    a: 1\n    b: 2\nsecond: 3\n"
        let found = pairs(tree(text, "deploy.yaml"))
        XCTAssertTrue(found.contains([0, 3]), "\(found)")
        XCTAssertTrue(found.contains([1, 3]), "\(found)")
    }

    func testHCLUsesHelixFoldsQuery() {
        let text = "resource \"aws_s3_bucket\" \"b\" {\n  bucket = \"x\"\n  tags = {\n    a = \"b\"\n  }\n}\n"
        let found = pairs(tree(text, "main.tf"))
        XCTAssertTrue(found.contains([0, 5]), "\(found)")
        XCTAssertTrue(found.contains([2, 4]), "\(found)")
    }

    func testALanguageWithNoQueryHasNoTreeRanges() {
        // Markdown: neither folds.scm nor textobjects.scm at Helix's pin.
        XCTAssertNil(tree("# a\n\ntext\n", "README.md"))
    }

    func testEveryFoldQueryCompiles() {
        for language in EditorLanguage.all {
            if EditorLanguage.querySource(language.id, "folds") != nil { XCTAssertNotNil(language.folds, "\(language.id) folds") }
            if EditorLanguage.querySource(language.id, "textobjects") != nil {
                XCTAssertNotNil(language.textobjects, "\(language.id) textobjects")
            }
        }
    }

    // MARK: Indentation

    private func indentation(_ text: String) -> [[Int]] {
        let ns = text as NSString
        return pairs(CodeFolding.indentation(in: ns, lineStarts: LineIndex.starts(of: ns)))
    }

    func testIndentationFoldsDeeperLinesAndTheirCloser() {
        let text = "func a() {\n    one\n\n    two\n}\nplain\n  child\n\nnext\n"
        XCTAssertEqual(indentation(text), [[0, 4], [5, 6]])
    }

    func testIndentationNests() {
        let text = "a\n  b\n    c\n    d\n  e\nf\n"
        XCTAssertEqual(indentation(text), [[0, 4], [1, 3]])
    }

    func testIndentationOfPlainProse() {
        XCTAssertEqual(indentation("one\ntwo\nthree\n"), [])
        XCTAssertEqual(indentation(""), [])
    }

    // MARK: Merging

    func testTreeWinsThenServerThenIndentation() {
        let tree = [FoldRange(start: 0, end: 10), FoldRange(start: 2, end: 4)]
        let server = [FoldRange(start: 0, end: 9), FoldRange(start: 5, end: 6)]
        let merged = CodeFolding.merge(tree: tree, server: server) { [FoldRange(start: 7, end: 8)] }
        XCTAssertEqual(pairs(merged), [[0, 10], [2, 4], [5, 6]], "a tree, so no indentation")
        let noTree = CodeFolding.merge(tree: nil, server: server) { [FoldRange(start: 0, end: 3), FoldRange(start: 7, end: 8)] }
        XCTAssertEqual(pairs(noTree), [[0, 9], [5, 6], [7, 8]], "no query: the server, then indentation for the lines left")
    }

    func testServerRangesTakeTheirClosingBrace() {
        let text = "func a() {\n    one\n    two\n}\n// end\n" as NSString
        let ranges = CodeFolding.serverRanges([(0, 2), (3, 3), (4, 9)], in: text, lineStarts: LineIndex.starts(of: text))
        XCTAssertEqual(pairs(ranges), [[0, 3]], "the brace folded too; empty and past-the-end ranges dropped")
    }

    func testNormalizeKeepsTheSmallestPerLine() {
        let ranges = [FoldRange(start: 1, end: 9), FoldRange(start: 1, end: 3), FoldRange(start: 4, end: 4)]
        XCTAssertEqual(pairs(CodeFolding.normalize(ranges)), [[1, 3]])
    }

    func testInnermostAndLevels() {
        let ranges = [FoldRange(start: 0, end: 20), FoldRange(start: 2, end: 8), FoldRange(start: 3, end: 5), FoldRange(start: 10, end: 12)]
        XCTAssertEqual(CodeFolding.innermost(containing: 4, in: ranges), FoldRange(start: 3, end: 5))
        XCTAssertEqual(CodeFolding.innermost(containing: 9, in: ranges), FoldRange(start: 0, end: 20))
        XCTAssertNil(CodeFolding.innermost(containing: 21, in: ranges))
        XCTAssertEqual(CodeFolding.levels(of: ranges), [1, 2, 3, 2])
    }

    func testChevronsShowFoldedAlwaysAndFoldableOnHover() {
        let foldable = [FoldRange(start: 2, end: 5), FoldRange(start: 8, end: 9), FoldRange(start: 30, end: 31)]
        let hidden = CodeFolding.chevrons(foldable: foldable, folded: [8], lines: 0..<20, hovering: false)
        XCTAssertEqual(hidden.map(\.line), [8])
        XCTAssertEqual(hidden.map(\.folded), [true])
        let hovering = CodeFolding.chevrons(foldable: foldable, folded: [8], lines: 0..<20, hovering: true)
        XCTAssertEqual(hovering.map(\.line), [2, 8], "only the lines on screen")
        XCTAssertEqual(hovering.map(\.folded), [false, true])
    }

    // MARK: Folds as characters

    func testHiddenRangeIsTheLinesAfterTheHeader() {
        let text = "a {\n  b\n  c\n}\nd\n" as NSString
        let starts = LineIndex.starts(of: text)
        let hidden = CodeFolding.hiddenRange(of: FoldRange(start: 0, end: 3), lineStarts: starts, length: text.length)
        XCTAssertEqual(hidden.map { text.substring(with: $0) }, "  b\n  c\n}\n")
        // To the end of a text with no last line break.
        let open = "a {\n  b" as NSString
        let end = CodeFolding.hiddenRange(of: FoldRange(start: 0, end: 1), lineStarts: LineIndex.starts(of: open), length: open.length)
        XCTAssertEqual(end.map { open.substring(with: $0) }, "  b")
    }

    func testFoldingNeverChangesTheText() {
        let original = "func a() {\n    one\n    two\n}\nlet b = 2\n"
        let storage = NSTextStorage(string: original)
        let folds = EditorFolds()
        let starts = LineIndex.starts(of: storage.string as NSString)
        let hidden = CodeFolding.hiddenRange(of: FoldRange(start: 0, end: 3), lineStarts: starts, length: storage.length)!
        folds.add(hidden)
        XCTAssertTrue(folds.hidesAll(of: NSRange(location: starts[1], length: starts[2] - starts[1])))
        XCTAssertFalse(folds.isHidden(starts[0]))
        XCTAssertFalse(folds.isHidden(starts[4]))
        XCTAssertEqual(storage.string, original)
        XCTAssertEqual(Data(storage.string.utf8), Data(original.utf8), "byte for byte")
        folds.remove([hidden])
        XCTAssertTrue(folds.isEmpty)
        XCTAssertEqual(Data(storage.string.utf8), Data(original.utf8))
    }

    /// Applies an edit to `text` and `folds` as the buffer does.
    private func edit(_ text: NSMutableString, _ folds: EditorFolds, at location: Int, removing length: Int, inserting string: String) -> [NSRange] {
        text.replaceCharacters(in: NSRange(location: location, length: length), with: string)
        return folds.edit(location: location, oldLength: length, newLength: (string as NSString).length, in: text)
    }

    func testAnEditBeforeAFoldMovesIt() {
        let text = NSMutableString(string: "head\na {\n  b\n}\ntail\n")
        let folds = EditorFolds()
        folds.add(NSRange(location: 9, length: 6))  // "  b\n}\n"
        XCTAssertEqual(edit(text, folds, at: 0, removing: 0, inserting: "xx"), [])
        XCTAssertEqual(folds.folds, [NSRange(location: 11, length: 6)])
        XCTAssertEqual((text as NSString).substring(with: folds.folds[0]), "  b\n}\n")
        // Typed at the end of the header line: the fold stays folded.
        XCTAssertEqual(edit(text, folds, at: 10, removing: 0, inserting: " // x"), [])
        XCTAssertEqual((text as NSString).substring(with: folds.folds[0]), "  b\n}\n")
        // After the fold: untouched.
        XCTAssertEqual(edit(text, folds, at: text.length, removing: 0, inserting: "end\n"), [])
        XCTAssertEqual(folds.folds.count, 1)
    }

    func testAnEditInsideAFoldUnfoldsIt() {
        let text = NSMutableString(string: "a {\n  b\n}\ntail\n")
        let folds = EditorFolds()
        folds.add(NSRange(location: 4, length: 6))
        let dropped = edit(text, folds, at: 6, removing: 0, inserting: "c")
        XCTAssertTrue(folds.isEmpty, "inside")
        XCTAssertEqual(dropped.count, 1)
        XCTAssertEqual(text as String, "a {\n  cb\n}\ntail\n")
        // Its header's line break taken: the header is no longer above it.
        folds.add(NSRange(location: 4, length: 7))
        _ = edit(text, folds, at: 3, removing: 1, inserting: "")
        XCTAssertTrue(folds.isEmpty, "the header joined to it")
        // Typed at its first hidden character.
        let again = NSMutableString(string: "a {\n  b\n}\n")
        folds.add(NSRange(location: 4, length: 6))
        _ = edit(again, folds, at: 4, removing: 0, inserting: "x")
        XCTAssertTrue(folds.isEmpty, "at its start")
    }

    func testAFoldToTheEndUnfoldsWhenItsLastLineGrows() {
        let text = NSMutableString(string: "a {\n  b")
        let folds = EditorFolds()
        folds.add(NSRange(location: 4, length: 3))
        _ = edit(text, folds, at: 7, removing: 0, inserting: "c")
        XCTAssertTrue(folds.isEmpty, "the hidden last line had text added to it")
    }

    func testNestedFoldsAndTheCaret() {
        let folds = EditorFolds()
        let outer = NSRange(location: 10, length: 50)
        let inner = NSRange(location: 20, length: 10)
        folds.add(inner)
        folds.add(outer)
        folds.add(outer)
        XCTAssertEqual(folds.folds, [outer, inner])
        XCTAssertEqual(folds.hidden, [outer])
        XCTAssertEqual(folds.folds(containing: 25), [outer, inner])
        XCTAssertEqual(folds.folds(containing: 10), [outer])
        XCTAssertEqual(folds.folds(containing: 60), [], "the character after a fold is shown")
        XCTAssertEqual(folds.folds(containing: 9), [])
        folds.remove([outer])
        XCTAssertEqual(folds.hidden, [inner], "unfolding the outer leaves the inner folded")
    }

    // MARK: Sticky headers' rows

    func testFoldedRowsMapLinesToRowsAndBack() {
        // Lines 3...5 hidden under header 2, and 9...9 under 8.
        let rows = FoldedRows(hidden: [3...5, 9...9])
        XCTAssertEqual(rows.row(of: 2), 2)
        XCTAssertEqual(rows.row(of: 4), 2, "a hidden line is on its header's row")
        XCTAssertEqual(rows.row(of: 6), 3)
        XCTAssertEqual(rows.row(of: 10), 6)
        XCTAssertEqual(rows.line(of: 3), 6)
        XCTAssertEqual(rows.line(of: 6), 10)
        for line in [0, 1, 2, 6, 7, 8, 10, 11] { XCTAssertEqual(rows.line(of: rows.row(of: line)), line) }
    }

    func testFoldedRowsFromHiddenCharacters() {
        let text = "a {\n  b\n  c\n}\nd\n"
        let starts = LineIndex.starts(of: text as NSString)
        let hidden = CodeFolding.hiddenRange(of: FoldRange(start: 0, end: 3), lineStarts: starts, length: (text as NSString).length)!
        XCTAssertEqual(FoldedRows(runs: [hidden], lineStarts: starts).hidden, [1...3])
    }

    func testAFoldedScopeKeepsItsHeaderAndDropsWhatItHides() {
        let scopes = [
            StickyScroll.Scope(header: 0, end: 20, parent: nil),
            StickyScroll.Scope(header: 2, end: 8, parent: 0),
            StickyScroll.Scope(header: 4, end: 6, parent: 1),
            StickyScroll.Scope(header: 10, end: 15, parent: 0),
        ]
        // Scope 1 folded: its lines 3...8 hidden.
        let mapped = FoldedRows(hidden: [3...8]).scopes(scopes)
        XCTAssertEqual(mapped.map(\.header), [0, 4], "the folded scope is one row, so no header; the one inside is gone")
        XCTAssertEqual(mapped.last?.end, 9)
        XCTAssertEqual(mapped.last?.parent, 0)
    }
}
