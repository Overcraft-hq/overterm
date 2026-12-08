import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// EDIT-N4: images, PDFs and data files previewed in the editor — what each
/// name opens as, the rows parsed, and the editor's body as it shows them.
@MainActor
final class EditorFileViewTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-fileview-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    // MARK: Pure

    func testKindsByName() {
        XCTAssertEqual(FileViewKind.of("shot.PNG"), .image)
        XCTAssertEqual(FileViewKind.of("a.jpeg"), .image)
        XCTAssertEqual(FileViewKind.of("a.heic"), .image)
        XCTAssertEqual(FileViewKind.of("a.webp"), .image)
        XCTAssertEqual(FileViewKind.of("doc.pdf"), .pdf)
        XCTAssertEqual(FileViewKind.of("icon.svg"), .svg)
        XCTAssertEqual(FileViewKind.of("data.csv"), .table(","))
        XCTAssertEqual(FileViewKind.of("data.tsv"), .table("\t"))
        XCTAssertEqual(FileViewKind.of("events.jsonl"), .table(nil))
        XCTAssertEqual(FileViewKind.of("events.ndjson"), .table(nil))
        XCTAssertNil(FileViewKind.of("main.swift"))
        XCTAssertNil(FileViewKind.of("Makefile"))
        XCTAssertNil(FileViewKind.of("data.json"))
    }

    func testBinaryKindsOpenAsPreviewOnlyTextKindsToggle() {
        XCTAssertFalse(FileViewKind.image.isText)
        XCTAssertFalse(FileViewKind.pdf.isText)
        XCTAssertTrue(FileViewKind.svg.isText)
        XCTAssertTrue(FileViewKind.table(",").isText)
        XCTAssertTrue(FileViewKind.image.opensAsPreview)
        XCTAssertTrue(FileViewKind.table(nil).opensAsPreview)
        XCTAssertFalse(FileViewKind.svg.opensAsPreview, "an SVG opens as the text it is edited as")
        XCTAssertEqual(FileViewKind.table(",").previewKind, .table)
        XCTAssertEqual(FileViewKind.svg.previewKind, .image)
    }

    func testRowsFromCSVTSVAndJSONLines() {
        let csv = FileTable.parse("a,b\n1,\"x, y\"\n2\n", separator: ",", cut: false, limit: 100)
        XCTAssertEqual(csv.columns, ["a", "b"])
        XCTAssertEqual(csv.rows, [["1", "x, y"], ["2", nil]])
        XCTAssertFalse(csv.truncated)
        let tsv = FileTable.parse("a\tb\n1\t2\n3\t", separator: "\t", cut: true, limit: 100)
        XCTAssertEqual(tsv.rows, [["1", "2"]], "a cut file's half line is dropped")
        XCTAssertTrue(tsv.truncated)
        let lines = FileTable.parse("{\"a\":1,\"n\":null}\n{\"b\":[1,2]}\n", separator: nil, cut: false, limit: 100)
        XCTAssertEqual(lines.columns, ["a", "n", "b"])
        XCTAssertEqual(lines.rows, [["1", nil, nil], [nil, nil, "[1,2]"]])
    }

    func testRowsAreCappedAndTheFooterSaysSo() {
        let text = "n\n" + (1...30).map(String.init).joined(separator: "\n") + "\n"
        let table = FileTable.parse(text, separator: ",", cut: false, limit: 10)
        XCTAssertEqual(table.rows.count, 10)
        XCTAssertTrue(table.truncated)
        XCTAssertEqual(FileViewKind.rowsSentence(table, readInPart: false), "The first 10 rows, 1 column — the file has more")
        XCTAssertTrue(FileViewKind.rowsSentence(table, readInPart: true).contains("the file's first"))
        XCTAssertEqual(FileViewKind.rowsSentence(FileTable(columns: ["a", "b"], rows: [["1", "2"]]), readInPart: false), "1 row, 2 columns")
    }

    func testTheBucketPreviewReadsTheSameRows() {
        guard case .table(let result) = FilePreview.make(name: "x.csv", data: Data("a,b\n1,2\n".utf8), truncated: false) else {
            return XCTFail()
        }
        XCTAssertEqual(result, QueryResult(FileTable(columns: ["a", "b"], rows: [["1", "2"]])))
        XCTAssertEqual(ClickHouseDriver.text(["k": 1]), "{\"k\":1}")
    }

    func testAnImagesDocumentReadsNoBytesAndSavesNothing() throws {
        let url = folder.appendingPathComponent("shot.png")
        try Data([0x89, 0x50, 0x4E, 0x47, 0, 0, 0]).write(to: url)
        let document = EditorDocument()
        document.load(url)
        XCTAssertTrue(document.isPreviewOnly)
        XCTAssertEqual(document.text, "")
        document.markEdited()
        XCTAssertFalse(document.isDirty)
        XCTAssertNotNil(document.saveAsRefusal)
        try document.save("text")
        XCTAssertEqual(try Data(contentsOf: url), Data([0x89, 0x50, 0x4E, 0x47, 0, 0, 0]), "the preview never writes")
        // A rewrite is noticed, as any open file's.
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(60)], ofItemAtPath: url.path)
        XCTAssertTrue(document.changedOnDisk)
    }

    // MARK: The editor

    private func makeEditor() -> EditorViewController {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        return editor
    }

    private func open(_ url: URL, in editor: EditorViewController) async {
        _ = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
    }

    private func eventually(_ condition: () -> Bool) async -> Bool {
        for _ in 0..<200 {
            if condition() { return true }
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        return condition()
    }

    private func png(width: Int, height: Int, at url: URL) throws {
        let rep = try XCTUnwrap(
            NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        try XCTUnwrap(rep.representation(using: .png, properties: [:])).write(to: url)
    }

    func testAPNGOpensAsItsImageWithNoEyeAndNoSave() async throws {
        let url = folder.appendingPathComponent("shot.png")
        try png(width: 40, height: 20, at: url)
        let editor = makeEditor()
        await open(url, in: editor)
        let buffer = try XCTUnwrap(editor.active)
        XCTAssertFalse(editor.fileHost.isHidden)
        XCTAssertTrue(editor.unshownView.isHidden, "not \"Binary file.\"")
        XCTAssertTrue(editor.scrollView.isHidden)
        let read = await eventually { buffer.filePart?.summary == "image 40×20" }
        XCTAssertTrue(read, buffer.filePart?.summary ?? "no preview")
        let save = NSMenuItem(title: "Save", action: #selector(EditorViewController.saveDocument(_:)), keyEquivalent: "")
        XCTAssertFalse(editor.validateMenuItem(save), "a preview offers no Save")
    }

    func testACSVOpensAsRowsAndTheEyeShowsItsText() async throws {
        let url = folder.appendingPathComponent("data.csv")
        try "id,name\n1,a\n2,b\n".write(to: url, atomically: true, encoding: .utf8)
        let editor = makeEditor()
        await open(url, in: editor)
        let buffer = try XCTUnwrap(editor.active)
        XCTAssertTrue(buffer.showsPreview)
        XCTAssertFalse(editor.fileHost.isHidden)
        let read = await eventually { buffer.filePart?.summary == "table 2 rows 2 columns" }
        XCTAssertTrue(read, buffer.filePart?.summary ?? "no preview")
        editor.toggleMarkdownPreview()
        XCTAssertTrue(editor.fileHost.isHidden)
        XCTAssertFalse(editor.scrollView.isHidden)
        XCTAssertEqual(editor.textView.string, "id,name\n1,a\n2,b\n", "the text is the real buffer")
        let save = NSMenuItem(title: "Save", action: #selector(EditorViewController.saveDocument(_:)), keyEquivalent: "")
        XCTAssertTrue(editor.validateMenuItem(save))
        // Rewritten on disk while it had no edits: the rows follow.
        editor.toggleMarkdownPreview()
        try "id,name\n1,a\n2,b\n3,c\n".write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(60)], ofItemAtPath: url.path)
        editor.reloadIfChangedOnDisk()
        let reread = await eventually { buffer.filePart?.summary == "table 3 rows 2 columns" }
        XCTAssertTrue(reread, buffer.filePart?.summary ?? "no preview")
    }
}
