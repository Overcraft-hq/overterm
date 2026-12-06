import AppKit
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

/// What the reading view is handed: links resolved, embeds cut to their
/// heading or block, properties in order — and a ticked task's place.
final class NoteRenderingTests: XCTestCase {
    private func index(_ notes: [String: String]) -> NotesIndex {
        var index = NotesIndex()
        for (path, text) in notes { index.set(path, text: text, modified: Date()) }
        return index
    }

    func testThePayloadResolvesLinksAndEmbeds() {
        let notes = [
            "A.md": "---\nzeta: 1\nalpha: [x, y]\n---\nSee [[B]], [[Missing]]\n![[B#Part]]\n![[img.png|200]]",
            "B.md": "# Intro\nskip\n## Part\nin part [[C]]\n## Next\nnot",
            "C.md": "",
            "img.png": "",
        ]
        let payload = NoteRenderPayload.make(path: "A.md", text: notes["A.md"]!, index: index(notes)) { notes[$0] }
        XCTAssertEqual(payload.lineOffset, 4)
        XCTAssertTrue(payload.text.hasPrefix("See [[B]]"))
        XCTAssertEqual(payload.properties.map(\.0), ["zeta", "alpha"])
        XCTAssertEqual(payload.properties[1].2, ["x", "y"])
        XCTAssertEqual(payload.links["B"]?.path, "B.md")
        XCTAssertEqual(payload.links["img.png"]?.kind, .image)
        XCTAssertNil(payload.links["Missing"])
        // Its links by their paths, read as they were written.
        XCTAssertEqual(payload.embeds["B#Part"], "## Part\nin part [[C|C]]")
        // A link inside the embed resolves too.
        XCTAssertEqual(payload.links["C"]?.path, "C.md")
    }

    /// A drawing is embedded as its scene — its picture — never as the
    /// markdown it is kept in; the link to it still resolves as Obsidian's.
    func testAnEmbeddedDrawingIsItsScene() {
        let drawing = DrawingFile.new(markdown: true)
        let notes = ["A.md": "![[Board.excalidraw]]\n![[Sketch]]", "Excalidraw/Board.excalidraw.md": drawing, "Sketch.md": drawing]
        let payload = NoteRenderPayload.make(path: "A.md", text: notes["A.md"]!, index: index(notes)) { notes[$0] }
        XCTAssertEqual(payload.links["Board.excalidraw"]?.kind, .drawing)
        XCTAssertEqual(payload.drawings["Board.excalidraw"], .init(scene: DrawingFile.emptyScene, encoding: .json))
        XCTAssertEqual(payload.drawings["Sketch"]?.encoding, .json, "a plain .md the plugin made is one too")
        XCTAssertNil(payload.embeds["Board.excalidraw"])
        XCTAssertNil(payload.embeds["Sketch"])
    }

    func testANoteEmbeddingItselfEnds() {
        let notes = ["A.md": "![[B]]", "B.md": "![[A]]"]
        let payload = NoteRenderPayload.make(path: "A.md", text: notes["A.md"]!, index: index(notes)) { notes[$0] }
        XCTAssertEqual(payload.embeds["B"], "![[A]]")
        XCTAssertEqual(payload.embeds["A"], "")
    }

    func testSectionsAndBlocks() {
        let text = "# A\nx\n## B\ny\n### C\nz\n## D\nw\n\npara one\npara two ^p1\n\n- item ^i1\n- other\n\n| t |\n|---|\n^tbl"
        XCTAssertEqual(NoteSections.extract(text, anchor: "B"), "## B\ny\n### C\nz")
        XCTAssertEqual(NoteSections.extract(text, anchor: "A#B"), "## B\ny\n### C\nz")
        XCTAssertEqual(NoteSections.extract(text, anchor: "^p1"), "para one\npara two")
        XCTAssertEqual(NoteSections.extract(text, anchor: "^i1"), "- item")
        XCTAssertEqual(NoteSections.extract(text, anchor: "^tbl"), "| t |\n|---|")
        XCTAssertEqual(NoteSections.extract(text, anchor: "Nope"), "")
        XCTAssertEqual(NoteSections.extract("---\na: 1\n---\nbody", anchor: nil), "body")
    }

    func testATaskTicksAndUnticks() throws {
        let text = "---\nx: 1\n---\n- [ ] a\n- [x] b\n- [/] c"
        func toggled(_ line: Int) throws -> String {
            let edit = try XCTUnwrap(NoteEdits.toggleTask(in: text, line: line))
            return (text as NSString).replacingCharacters(in: edit.range, with: edit.replacement)
        }
        XCTAssertTrue(try toggled(3).contains("- [x] a"))
        XCTAssertTrue(try toggled(4).contains("- [ ] b"))
        XCTAssertTrue(try toggled(5).contains("- [x] c"))
        XCTAssertNil(NoteEdits.toggleTask(in: text, line: 0))
    }

    @MainActor func testTheVaultsFilesAreServedAndNothingElse() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("res-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("a b"), withIntermediateDirectories: true)
        try Data([1]).write(to: dir.appendingPathComponent("a b/p.png"))
        let resources = NoteResources()
        resources.vaultRoot = dir
        XCTAssertEqual(
            resources.file(for: URL(string: "overterm-note://vault/a%20b/p.png")!)?.lastPathComponent, "p.png")
        XCTAssertNil(resources.file(for: URL(string: "overterm-note://vault/../../etc/passwd")!))
        XCTAssertNil(resources.file(for: URL(string: "overterm-note://elsewhere/p.png")!))
        XCTAssertEqual(NoteReaderView.encode("a b/c#d"), "a%20b/c%23d")
    }

    /// Codex: a name in an embedded note means the file closest to that
    /// note, not to the one embedding it.
    func testAnEmbedsLinksKeepTheirOwnFolder() {
        let notes = [
            "A/Main.md": "![[Child]] ![[Local]]", "A/Local.md": "main's local", "B/Child.md": "![[Local]] and [[Local#Top|top]] | [[Local\\|x]] |",
            "B/Local.md": "child's local", "A/Child.md": "",
        ]
        var index = NotesIndex()
        for (path, text) in notes { index.set(path, text: text, modified: Date()) }
        let payload = NoteRenderPayload.make(path: "A/Main.md", text: notes["A/Main.md"]!, index: index) { notes[$0] }
        XCTAssertEqual(payload.embeds["Local"], "main's local")
        // A/Child.md is the closer Child: empty; B's own is reached by path.
        let child = NoteRenderPayload.absolute(notes["B/Child.md"]!, from: "B/Child.md", resolver: index.resolver)
        XCTAssertEqual(child, "![[B/Local]] and [[B/Local#Top|top]] | [[B/Local\\|x]] |")
    }

    /// Codex: `![](assets/x.png)` written from Projects/ means the vault's
    /// assets/ when the note's folder has none.
    func testMarkdownImagesResolveByTheVaultsRules() {
        var index = NotesIndex()
        index.set("Projects/Plan.md", text: "![](assets/x.png) ![](../assets/x.png)", modified: Date())
        index = NotesIndex(notes: index.notes, files: index.resolver.files + ["assets/x.png"])
        let payload = NoteRenderPayload.make(path: "Projects/Plan.md", text: "![](assets/x.png) ![](../assets/x.png)", index: index) { _ in nil }
        XCTAssertEqual(payload.links["md:assets/x.png"]?.path, "assets/x.png")
        XCTAssertEqual(payload.links["md:../assets/x.png"]?.path, "assets/x.png")
    }

    /// Fable: a task ticked from the pane by a line the index read before
    /// an edit above it ticks that task, not whatever is on the line now.
    func testATaskIsFoundByItsWordsWhenItsLineMoved() throws {
        let text = "new line\n- [ ] other\n- [ ] mine"
        let edit = try XCTUnwrap(NoteEdits.toggleTask(in: text, line: 1, text: "mine"))
        XCTAssertEqual((text as NSString).replacingCharacters(in: edit.range, with: edit.replacement), "new line\n- [ ] other\n- [x] mine")
        XCTAssertNil(NoteEdits.toggleTask(in: text, line: 1, text: "gone"))
    }

    /// ⌘Z in the reading view undoes what was done there (a task ticked):
    /// the note's own undo, which no responder above the page had.
    @MainActor func testTheReadingViewUndoesTheNotesEdits() {
        let reader = NoteReaderView()
        let undo = UndoManager()
        let note = TickedTask()
        undo.registerUndo(withTarget: note, selector: #selector(TickedTask.untick), object: nil)
        var drawn = 0
        reader.noteUndo = { undo }
        reader.onUndone = { drawn += 1 }
        let item = NSMenuItem(title: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        XCTAssertTrue(reader.validateMenuItem(item), "Undo is offered while the note can")
        reader.undo(nil)
        XCTAssertEqual(note.text, "- [ ] ship")
        XCTAssertEqual(drawn, 1, "the page drawn again")
        XCTAssertFalse(reader.validateMenuItem(item), "and not once there is nothing to undo")
        reader.noteUndo = nil
        XCTAssertFalse(reader.validateMenuItem(NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "Z")))
    }
}

/// A task's text, ticked; the undo unticks it.
private final class TickedTask: NSObject {
    var text = "- [x] ship"
    @objc func untick() { text = "- [ ] ship" }

    /// NOTE-G4: a medium is read by ranges — a player asks for one part at
    /// a time; a range that isn't one (several, outside the file) is the
    /// whole file.
    @MainActor func testAMediumIsAnsweredByRanges() {
        XCTAssertEqual(NoteResources.byteRange("bytes=0-1", size: 10), 0..<2)
        XCTAssertEqual(NoteResources.byteRange("bytes=4-", size: 10), 4..<10)
        XCTAssertEqual(NoteResources.byteRange("bytes=-3", size: 10), 7..<10)
        XCTAssertEqual(NoteResources.byteRange("bytes=8-99", size: 10), 8..<10, "cut at the file's end")
        XCTAssertNil(NoteResources.byteRange(nil, size: 10))
        XCTAssertNil(NoteResources.byteRange("bytes=10-", size: 10), "past the end")
        XCTAssertNil(NoteResources.byteRange("bytes=0-1,4-5", size: 10), "several")
        XCTAssertNil(NoteResources.byteRange("bytes=5-2", size: 10))
        XCTAssertNil(NoteResources.byteRange("items=0-1", size: 10))
        XCTAssertEqual(NoteResources.mimeType("webm"), "video/webm")
        XCTAssertEqual(NoteResources.mimeType("m4a"), "audio/mp4")
    }
}
