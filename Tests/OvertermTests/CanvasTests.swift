import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermNotes

/// Obsidian's canvases (JSON Canvas 1.0, jsoncanvas.org) read, drawn and
/// counted as links; and the vault's PDFs and media served only from the vault.
final class CanvasTests: XCTestCase {
    private static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Fixtures/canvas")

    private func fixture(_ name: String) throws -> String {
        try String(contentsOf: Self.fixtures.appendingPathComponent(name), encoding: .utf8)
    }

    func testEveryKindOfCardAndEdgeIsRead() throws {
        let canvas = try XCTUnwrap(CanvasFile.parse(try fixture("release.canvas")))
        XCTAssertEqual(canvas.nodes.map(\.id), ["g1", "t1", "f1", "f2", "f3", "i1", "p1", "l1"], "in the file's order: its z-order")
        XCTAssertEqual(canvas.nodes[0].kind, .group(label: "Release", background: "assets/board.png", backgroundStyle: "ratio"))
        XCTAssertEqual(canvas.nodes[0].color, "6")
        XCTAssertEqual(canvas.nodes[1].kind, .text("# Ship it\n\nSee [[Plan]] and [[Nowhere]].\n\n- [ ] tag the build"))
        XCTAssertEqual(canvas.nodes[2].kind, .file(path: "Projects/Plan.md", subpath: nil))
        XCTAssertEqual(canvas.nodes[2].color, "#4a90e2")
        XCTAssertEqual(canvas.nodes[3].kind, .file(path: "Projects/Plan.md", subpath: "#Risks"))
        XCTAssertEqual(canvas.nodes[7].kind, .link(url: "https://example.test/release"))
        XCTAssertEqual(canvas.nodes[1].x, 0)
        XCTAssertEqual(canvas.nodes[0].y, -80)
        XCTAssertEqual(canvas.nodes[2].width, 400)

        XCTAssertEqual(canvas.edges.count, 3)
        let e2 = canvas.edges[1]
        XCTAssertEqual(e2.fromSide, .bottom)
        XCTAssertEqual(e2.toSide, .top)
        XCTAssertEqual(e2.fromEnd, .arrow)
        XCTAssertEqual(e2.toEnd, .none)
        XCTAssertEqual(e2.color, "1")
        XCTAssertEqual(e2.label, "risks")
        // The spec's defaults: no arrow at the start, one at the end; no side.
        let e3 = canvas.edges[2]
        XCTAssertNil(e3.fromSide)
        XCTAssertNil(e3.toSide)
        XCTAssertEqual(e3.fromEnd, .none)
        XCTAssertEqual(e3.toEnd, .arrow)
    }

    func testWhatIsntTheSpecsIsLeftOut() throws {
        let canvas = try XCTUnwrap(CanvasFile.parse(try fixture("odd.canvas")))
        // An unknown type, a file card without its file, an id twice, a position as a string: out.
        XCTAssertEqual(canvas.nodes.map(\.id), ["a"])
        XCTAssertEqual(canvas.nodes[0].x, 10.5, "another tool's fractions kept")
        XCTAssertNil(canvas.nodes[0].color, "a colour that is neither a preset nor hex is dropped")
        // An edge to a card that isn't there is out; an unknown side or end is the default.
        XCTAssertEqual(canvas.edges.map(\.id), ["f"])
        XCTAssertNil(canvas.edges[0].fromSide)
        XCTAssertEqual(canvas.edges[0].toEnd, .arrow)

        XCTAssertEqual(CanvasFile.parse(""), CanvasFile(), "an empty file is an empty canvas")
        XCTAssertEqual(CanvasFile.parse("{}"), CanvasFile())
        XCTAssertNil(CanvasFile.parse("not json"))
        XCTAssertNil(CanvasFile.parse("[1, 2]"))
    }

    func testColoursGoIntoTheStyleOnlyAsPresetsOrHex() {
        XCTAssertEqual(CanvasFile.color("1"), "1")
        XCTAssertEqual(CanvasFile.color("6"), "6")
        XCTAssertNil(CanvasFile.color("7"))
        XCTAssertEqual(CanvasFile.color("#FF0000"), "#FF0000")
        XCTAssertEqual(CanvasFile.color("#abc"), "#abc")
        XCTAssertNil(CanvasFile.color("#ff0000; background: url(x)"))
        XCTAssertNil(CanvasFile.color("red"))
        XCTAssertNil(CanvasFile.color(3))
    }

    func testACanvassCardsAreBacklinksOfTheirNotes() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("canvas-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        func write(_ path: String, _ text: String) throws {
            let url = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        try write("Projects/Plan.md", "# Plan\n\n## Risks\n\nNone.\n")
        try write("Plan.md", "a note of the same name at the root")
        try write("Welcome.md", "Hello. ^intro\n")
        try write("Boards/release.canvas", try fixture("release.canvas"))
        let index = NotesIndex.build(NotesVault(root: dir))
        XCTAssertNotNil(index.canvases["Boards/release.canvas"])
        XCTAssertNil(index.notes["Boards/release.canvas"], "a canvas is no note: no tags, tasks or headings of its own")

        // The file cards by their paths from the root — Projects/Plan.md, not the root's Plan.md.
        let planSources = index.backlinks(of: "Projects/Plan.md").map(\.source)
        XCTAssertEqual(planSources.filter { $0 == "Boards/release.canvas" }.count, 2, "two cards show it")
        XCTAssertEqual(index.backlinks(of: "Projects/Plan.md").first?.link.context, "Card: Plan")
        XCTAssertEqual(index.backlinks(of: "Welcome.md").map(\.source), ["Boards/release.canvas"])
        XCTAssertEqual(index.backlinks(of: "Welcome.md").first?.link.block, "intro")
        // A text card's `[[Plan]]` is a note's link: the Plan closest to the canvas — the root's.
        XCTAssertEqual(index.backlinks(of: "Plan.md").map(\.source), ["Boards/release.canvas"])
        XCTAssertEqual(index.unresolved["Nowhere"]?.map(\.source), ["Boards/release.canvas"])

        // A rebuild keeps a canvas whose date is unchanged.
        let again = NotesIndex.build(NotesVault(root: dir), previous: index)
        XCTAssertEqual(again.backlinks(of: "Welcome.md").map(\.source), ["Boards/release.canvas"])
        // A rename writes no canvas: only notes are its sources.
        XCTAssertFalse(index.paths.contains("Boards/release.canvas"))
    }

    func testTheCanvasPageIsHandedItsCardsResolved() throws {
        var index = NotesIndex()
        index.set("Projects/Plan.md", text: "# Plan\n\nIntro.\n\n## Risks\n\nSee [[Welcome]].\n", modified: Date())
        index.set("Welcome.md", text: "Hello. ^intro\n", modified: Date())
        index = NotesIndex(notes: index.notes, files: index.resolver.files + ["assets/board.png", "docs/spec.pdf"])
        let texts = ["Projects/Plan.md": "# Plan\n\nIntro.\n\n## Risks\n\nSee [[Welcome]].\n", "Welcome.md": "Hello. ^intro\n"]
        let canvas = try XCTUnwrap(CanvasFile.parse(try fixture("release.canvas")))
        let object = CanvasRendering.object(
            path: "Boards/release.canvas", canvas: canvas, index: index, read: { texts[$0] }, vaultBase: "overterm-note://vault/", dark: true,
            colors: [:])
        let nodes = try XCTUnwrap(object["nodes"] as? [[String: Any]])
        func node(_ id: String) throws -> [String: Any] { try XCTUnwrap(nodes.first { $0["id"] as? String == id }) }

        XCTAssertEqual(try node("g1")["background"] as? String, "overterm-note://vault/assets/board.png")
        XCTAssertEqual(try node("g1")["backgroundStyle"] as? String, "ratio")
        let text = try XCTUnwrap(try node("t1")["card"] as? [String: Any])
        XCTAssertEqual((text["links"] as? [String: Any])?.keys.sorted(), ["Plan"], "its links resolved from the canvas, a missing one left out")
        XCTAssertEqual(try node("f1")["kind"] as? String, "note")
        XCTAssertEqual(try node("f1")["path"] as? String, "Projects/Plan.md")
        // A card at a heading shows that section, its links by their paths.
        let risks = try XCTUnwrap(try node("f2")["card"] as? [String: Any])
        XCTAssertEqual(risks["text"] as? String, "## Risks\n\nSee [[Welcome|Welcome]].")
        XCTAssertEqual(try node("f2")["anchor"] as? String, "Risks")
        XCTAssertEqual(try node("i1")["kind"] as? String, "image")
        XCTAssertEqual(try node("p1")["kind"] as? String, "pdf")
        XCTAssertEqual(try node("p1")["page"] as? Int, 2)
        XCTAssertEqual(try node("l1")["url"] as? String, "https://example.test/release")
        XCTAssertNil(try node("l1")["card"], "a link card is its address: nothing of the page is fetched")
        XCTAssertEqual((object["edges"] as? [[String: Any]])?.count, 3)
    }

    func testAPDFsPageAndWhatACardShows() {
        XCTAssertEqual(CanvasRendering.page("page=3"), 3)
        XCTAssertNil(CanvasRendering.page("page=0"))
        XCTAssertNil(CanvasRendering.page("Heading"))
        XCTAssertEqual(CanvasRendering.anchor("#^block"), "^block")
        XCTAssertNil(CanvasRendering.anchor("#"))
        XCTAssertEqual(CanvasRendering.kind(of: "a/clip.mp4"), "video")
        XCTAssertEqual(CanvasRendering.kind(of: "a/song.mp3"), "audio")
        XCTAssertEqual(CanvasRendering.kind(of: "a/doc.pdf"), "pdf")
        XCTAssertEqual(CanvasRendering.kind(of: "a/other.canvas"), "canvas")
        XCTAssertEqual(CanvasRendering.kind(of: "a/b.excalidraw.md"), "drawing")
    }

    /// A PDF embed (`![[doc.pdf#page=2]]`) is a frame of the vault's file,
    /// served on `overterm-note:` only — never a path leaving the vault.
    @MainActor func testEmbeddedPDFsAndMediaAreServedOnlyFromTheVault() throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent("canvas-res-\(UUID().uuidString)")
        let dir = base.appendingPathComponent("vault")
        defer { try? FileManager.default.removeItem(at: base) }
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("docs"), withIntermediateDirectories: true)
        try Data("%PDF-1.4".utf8).write(to: dir.appendingPathComponent("docs/spec.pdf"))
        try Data([0]).write(to: dir.appendingPathComponent("clip.mp4"))
        try Data("%PDF-1.4".utf8).write(to: base.appendingPathComponent("outside.pdf"))
        try FileManager.default.createSymbolicLink(at: dir.appendingPathComponent("link.pdf"), withDestinationURL: base.appendingPathComponent("outside.pdf"))
        let resources = NoteResources()
        resources.vaultRoot = dir
        XCTAssertEqual(resources.file(for: URL(string: "overterm-note://vault/docs/spec.pdf#page=2")!)?.lastPathComponent, "spec.pdf")
        XCTAssertEqual(resources.file(for: URL(string: "overterm-note://vault/clip.mp4")!)?.lastPathComponent, "clip.mp4")
        XCTAssertNil(resources.file(for: URL(string: "overterm-note://vault/../outside.pdf")!))
        XCTAssertNil(resources.file(for: URL(string: "overterm-note://vault/docs/..%2F..%2Foutside.pdf")!))
        XCTAssertNil(resources.file(for: URL(string: "overterm-note://vault/link.pdf")!), "a link out of the vault is refused")
        XCTAssertEqual(NoteResources.mimeType("pdf"), "application/pdf")
        XCTAssertEqual(NoteResources.mimeType("mp4"), "video/mp4")

        // Only a vault PDF may be a frame: not the app's files, another scheme, or a page.
        XCTAssertTrue(NoteReaderView.isEmbeddedPDF(URL(string: "overterm-note://vault/docs/spec.pdf#page=2")!))
        XCTAssertFalse(NoteReaderView.isEmbeddedPDF(URL(string: "overterm-note://app/reader.html")!))
        XCTAssertFalse(NoteReaderView.isEmbeddedPDF(URL(string: "overterm-note://vault/page.html")!))
        XCTAssertFalse(NoteReaderView.isEmbeddedPDF(URL(string: "file:///tmp/a.pdf")!))
        XCTAssertFalse(NoteReaderView.isEmbeddedPDF(URL(string: "https://example.test/a.pdf")!))
    }
}
