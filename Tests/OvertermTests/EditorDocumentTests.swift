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

final class EditorDocumentTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-editor-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    @MainActor
    func testLoadEditSave() throws {
        let url = dir.appendingPathComponent("a.swift")
        try "let x = 1\n".write(to: url, atomically: true, encoding: .utf8)
        let doc = EditorDocument()
        doc.load(url)
        XCTAssertEqual(doc.text, "let x = 1\n")
        XCTAssertFalse(doc.isDirty)
        doc.markEdited()
        XCTAssertTrue(doc.isDirty)
        try doc.save("let x = 2\n")
        XCTAssertFalse(doc.isDirty)
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "let x = 2\n")
        XCTAssertFalse(doc.changedOnDisk)
    }

    @MainActor
    func testBinaryIsNotEditableAndNonUTF8IsReadAsLatin1ReadOnly() throws {
        let bin = dir.appendingPathComponent("blob.bin")
        try Data([0x89, 0x50, 0x4E, 0x47, 0x00, 0x01]).write(to: bin)
        let doc = EditorDocument()
        doc.load(bin)
        XCTAssertEqual(doc.unavailable, "Binary file.")
        doc.markEdited()
        XCTAssertFalse(doc.isDirty, "nothing to edit")

        // EDIT-G9: shown as Latin-1, and never written in another encoding.
        let latin = dir.appendingPathComponent("old.txt")
        let bytes = Data([0x63, 0x61, 0x66, 0xE9])
        try bytes.write(to: latin)
        doc.load(latin)
        XCTAssertNil(doc.unavailable)
        XCTAssertEqual(doc.text, "café")
        XCTAssertEqual(doc.encoding, .latin1)
        XCTAssertNotNil(doc.encodingRefusal)
        XCTAssertThrowsError(try doc.save("cafe"))
        XCTAssertEqual(try Data(contentsOf: latin), bytes, "the file is left as it was")

        doc.load(dir.appendingPathComponent("blob.bin"))
        XCTAssertEqual(doc.encoding, .utf8, "a load starts over")
    }

    @MainActor
    func testUTF16WithItsMarkOpensAndSavesBackTheSameWay() throws {
        let url = dir.appendingPathComponent("win.txt")
        try (Data([0xFF, 0xFE]) + "hi\r\n".data(using: .utf16LittleEndian)!).write(to: url)
        let doc = EditorDocument()
        doc.load(url)
        XCTAssertNil(doc.unavailable, "its NULs are UTF-16's, not a binary file's")
        XCTAssertEqual(doc.text, "hi\r\n")
        XCTAssertEqual(doc.encoding, .utf16LittleEndian)
        try doc.save("ho\r\n")
        XCTAssertEqual(try Data(contentsOf: url), Data([0xFF, 0xFE]) + "ho\r\n".data(using: .utf16LittleEndian)!)

        let big = dir.appendingPathComponent("mac.txt")
        try (Data([0xFE, 0xFF]) + "ok".data(using: .utf16BigEndian)!).write(to: big)
        doc.load(big)
        XCTAssertEqual(doc.text, "ok")
        XCTAssertEqual(doc.encoding.name, "UTF-16 BE")
        XCTAssertNil(FileTextEncoding.decode(Data([0x61, 0x00, 0x62, 0x00])), "UTF-16 without its mark reads as binary, as git does")
    }

    @MainActor
    func testSaveAsWritesTheNewFileAndFollowsIt() throws {
        let url = dir.appendingPathComponent("a.txt")
        try "one\n".write(to: url, atomically: true, encoding: .utf8)
        let doc = EditorDocument()
        doc.load(url)
        doc.markEdited()
        let copy = dir.appendingPathComponent("b.md")
        try doc.save("two\n", as: copy)
        XCTAssertEqual(doc.url, copy)
        XCTAssertFalse(doc.isDirty)
        XCTAssertFalse(doc.changedOnDisk)
        XCTAssertEqual(try String(contentsOf: copy, encoding: .utf8), "two\n")
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "one\n", "the old file is left as it was")

        // A link at the new name stays a link: its target is written.
        let real = dir.appendingPathComponent("real.txt")
        try "old\n".write(to: real, atomically: true, encoding: .utf8)
        let link = dir.appendingPathComponent("link.txt")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: real)
        try doc.save("three\n", as: link)
        XCTAssertEqual(try FileManager.default.destinationOfSymbolicLink(atPath: link.path), real.path, "still a link")
        XCTAssertEqual(try String(contentsOf: real, encoding: .utf8), "three\n")

        // Never text that is no file's, nor one read as Latin-1.
        let virtual = EditorDocument()
        virtual.loadVirtual(dir.appendingPathComponent("pod.yaml"), text: "kind: Pod\n")
        XCTAssertNotNil(virtual.saveAsRefusal)
        XCTAssertThrowsError(try virtual.save("kind: Pod\n", as: dir.appendingPathComponent("leak.yaml")))
        XCTAssertFalse(FileManager.default.fileExists(atPath: dir.appendingPathComponent("leak.yaml").path))
        let output = EditorDocument()
        output.load(url)
        output.unsaveable = "A pane's output"
        XCTAssertEqual(output.saveAsRefusal, "A pane's output")
        let latin = dir.appendingPathComponent("old.txt")
        try Data([0xE9]).write(to: latin)
        output.unsaveable = nil
        output.load(latin)
        XCTAssertNotNil(output.saveAsRefusal)
    }

    /// EDIT-G13: a tab's file in another checkout is named on its tab.
    func testAFileOutsideTheTabsCheckoutSaysWhoseItIs() {
        let elsewhere = EditorHeaderView.elsewhere
        XCTAssertEqual(elsewhere("/w/feature/a.swift", "/w/main", "/w/feature"), "feature")
        XCTAssertNil(elsewhere("/w/main/a.swift", "/w/main", "/w/main"), "the tab's own")
        XCTAssertNil(elsewhere("/w/main/sub/a.swift", "/w/main", "/w/main/sub"), "a submodule under it is the tab's")
        XCTAssertNil(elsewhere("/w/mainline/a.swift", "/w/main", nil), "a folder that only starts alike, in no checkout")
        XCTAssertEqual(elsewhere("/w/mainline/a.swift", "/w/main", "/w/mainline"), "mainline", "a prefix is not a parent")
        XCTAssertNil(elsewhere("/tmp/a.txt", "/w/main", nil), "in no checkout: nothing to say")
        XCTAssertNil(elsewhere("/w/feature/a.swift", nil, "/w/feature"), "no tab's checkout known")
    }

    func testLineEndings() {
        XCTAssertEqual(LineEnding.of("a\nb\n" as NSString), .lf)
        XCTAssertEqual(LineEnding.of("a\r\nb\r\n" as NSString), .crlf)
        XCTAssertEqual(LineEnding.of("a\r\nb\n" as NSString), .mixed)
        XCTAssertNil(LineEnding.of("one line" as NSString))
        XCTAssertEqual(LineEnding.of("\n" as NSString), .lf)
    }

    @MainActor
    func testNoticesOutsideChanges() throws {
        let url = dir.appendingPathComponent("b.txt")
        try "one".write(to: url, atomically: true, encoding: .utf8)
        let doc = EditorDocument()
        doc.load(url)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: url.path)
        XCTAssertTrue(doc.changedOnDisk)
    }

    @MainActor
    func testASaveDoesNotSilentlyOverwriteAnOutsideChange() throws {
        let url = dir.appendingPathComponent("a.txt")
        try "mine\n".write(to: url, atomically: true, encoding: .utf8)
        let doc = EditorDocument()
        doc.load(url)
        doc.markEdited()
        // An agent writes it meanwhile (a later mtime than the load's).
        try "theirs\n".write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: url.path)
        XCTAssertThrowsError(try doc.save("edited\n")) { XCTAssertTrue($0 is EditorDocument.ChangedOnDisk) }
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "theirs\n")
        XCTAssertTrue(doc.isDirty)
        try doc.save("edited\n", overwriting: true)
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "edited\n")
        XCTAssertFalse(doc.changedOnDisk)
    }

    @MainActor
    func testSavingThroughASymlinkKeepsTheLink() throws {
        let target = dir.appendingPathComponent("real.md")
        let link = dir.appendingPathComponent("link.md")
        try "one\n".write(to: target, atomically: true, encoding: .utf8)
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
        let doc = EditorDocument()
        doc.load(link)
        XCTAssertEqual(doc.text, "one\n")
        try doc.save("two\n")
        XCTAssertEqual(try FileManager.default.destinationOfSymbolicLink(atPath: link.path), target.path)
        XCTAssertEqual(try String(contentsOf: target, encoding: .utf8), "two\n")
    }

    @MainActor
    func testAFIFOIsNotReadNorBlocks() throws {
        let fifo = dir.appendingPathComponent("pipe")
        XCTAssertEqual(mkfifo(fifo.path, 0o600), 0)
        let doc = EditorDocument()
        doc.load(fifo)  // blocked forever before: nothing writes to it
        XCTAssertEqual(doc.unavailable, "Not a regular file.")
    }

    func testLineIndex() {
        let starts = LineIndex.starts(of: "ab\ncd\n\nef" as NSString)
        XCTAssertEqual(starts, [0, 3, 6, 7])
        XCTAssertEqual(LineIndex.line(of: 0, in: starts), 1)
        XCTAssertEqual(LineIndex.line(of: 2, in: starts), 1)
        XCTAssertEqual(LineIndex.line(of: 3, in: starts), 2)
        XCTAssertEqual(LineIndex.line(of: 6, in: starts), 3)
        XCTAssertEqual(LineIndex.line(of: 8, in: starts), 4)
    }
}
