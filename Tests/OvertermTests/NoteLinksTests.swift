import XCTest

@testable import OvertermCore
@testable import OvertermNotes

/// NOTE-N5: ⌘K's notes and a link's preview; NOTE-N6: code a note names.
final class NoteLinksTests: XCTestCase {
    private func index() -> NotesIndex {
        var index = NotesIndex()
        let now = Date()
        index.set("Work/Plan.md", text: "---\naliases: [Roadmap]\n---\n# Plan\nShip it.", modified: now)
        index.set("Plan B.md", text: "Other plan", modified: now)
        index.set("Drawings/Flow.excalidraw.md", text: "", modified: now)
        index.set("Inbox.md", text: "", modified: now)
        return index
    }

    // MARK: ⌘K

    func testNotesAreRowsOnlyOnceSomethingIsTyped() {
        let index = index()
        XCTAssertEqual(NotePalette.rows("", in: index), [])
        let rows = NotePalette.rows("plan", in: index)
        XCTAssertEqual(Set(rows.map(\.path)), ["Work/Plan.md", "Plan B.md"])
        XCTAssertEqual(rows.first { $0.path == "Work/Plan.md" }?.subtitle, "Work")
        XCTAssertEqual(rows.first { $0.path == "Plan B.md" }?.subtitle, "Note")
    }

    func testANoteFoundByItsAliasSaysSo() {
        let rows = NotePalette.rows("roadmap", in: index())
        XCTAssertEqual(rows.map(\.path), ["Work/Plan.md"])
        XCTAssertEqual(rows.first?.subtitle, "alias “Roadmap” — Work")
    }

    func testADrawingIsNamedWithoutItsExtension() {
        XCTAssertEqual(NotePalette.title(of: "Drawings/Flow.excalidraw.md"), "Flow")
        XCTAssertEqual(NotePalette.title(of: "a/b.md"), "b")
    }

    func testCreateIsOfferedOnlyForANameNoNoteHas() {
        let index = index()
        XCTAssertEqual(NotePalette.creatable("Meeting notes", in: index), "Meeting notes")
        XCTAssertNil(NotePalette.creatable("plan", in: index), "Work/Plan.md is that name")
        XCTAssertNil(NotePalette.creatable("inbox.md", in: index))
        XCTAssertNil(NotePalette.creatable("a/b", in: index), "a name, not a path")
        XCTAssertNil(NotePalette.creatable("what?", in: index), "a character Obsidian refuses")
        XCTAssertNil(NotePalette.creatable(".hidden", in: index))
        XCTAssertNil(NotePalette.creatable("   ", in: index))
    }

    // MARK: A link's preview

    func testTheWikilinkUnderTheMouse() {
        let line = "See [[Plan#Goals|the plan]] and ![[Flow]] here"
        XCTAssertEqual(NoteLinkPeek.wikilink(in: line, at: 8), NoteLinkPeek.Link(target: "Plan", anchor: "Goals"))
        XCTAssertEqual(NoteLinkPeek.wikilink(in: line, at: 37)?.target, "Flow")
        XCTAssertNil(NoteLinkPeek.wikilink(in: line, at: 1))
        XCTAssertNil(NoteLinkPeek.wikilink(in: line, at: 30), "between the two links")
        XCTAssertNil(NoteLinkPeek.wikilink(in: "[[never closed", at: 4))
    }

    func testLivePreviewsLinkValueIsSplit() {
        XCTAssertEqual(NoteLinkPeek.split("md:docs/a.md#Top"), NoteLinkPeek.Link(target: "docs/a.md", anchor: "Top", markdown: true))
        XCTAssertEqual(NoteLinkPeek.split("Plan#"), NoteLinkPeek.Link(target: "Plan", anchor: nil))
    }

    func testThePreviewIsTheFirstLinesOrTheSection() {
        let text = "---\ntags: [x]\n---\n# Plan\nOne\n## Goals\nShip\n## Later\nMore"
        XCTAssertEqual(NoteLinkPeek.preview(title: "Plan", text: text, anchor: nil, maxLines: 3), "Plan\n\n# Plan\nOne\n## Goals\n…")
        XCTAssertEqual(NoteLinkPeek.preview(title: "Plan", text: text, anchor: "Goals"), "Plan › Goals\n\n## Goals\nShip")
        XCTAssertEqual(NoteLinkPeek.preview(title: "Plan", text: text, anchor: "Nope"), "Plan › Nope\n\n(nothing under that heading)")
        XCTAssertEqual(NoteLinkPeek.preview(title: "E", text: "", anchor: nil), "E\n\n(an empty note)")
    }

    // MARK: Code in a note

    func testAReferenceIsAPathWithAFolderOrALine() {
        XCTAssertEqual(NoteCodeReference.parse("Sources/App/Main.swift:42"), NoteCodeReference(path: "Sources/App/Main.swift", line: 42))
        XCTAssertEqual(NoteCodeReference.parse("`src/a.ts:10-20`,"), NoteCodeReference(path: "src/a.ts", line: 10, endLine: 20))
        XCTAssertEqual(NoteCodeReference.parse("main.go:7:3."), NoteCodeReference(path: "main.go", line: 7, column: 3))
        XCTAssertEqual(NoteCodeReference.parse("./docs/README.md"), NoteCodeReference(path: "docs/README.md"))
        XCTAssertNil(NoteCodeReference.parse("notes.md"), "a name alone is prose")
        XCTAssertNil(NoteCodeReference.parse("e.g."))
        XCTAssertNil(NoteCodeReference.parse("https://x.io/a.js"))
        XCTAssertNil(NoteCodeReference.parse("../secret/a.txt:1"), "never above the checkout")
        XCTAssertNil(NoteCodeReference.parse("/etc/hosts.txt:1"))
        XCTAssertNil(NoteCodeReference.parse("~/a/b.txt"))
        XCTAssertNil(NoteCodeReference.parse("a/b.swift:0"))
        XCTAssertNil(NoteCodeReference.parse("a/b.swift:9-3"))
        XCTAssertNil(NoteCodeReference.parse("v1.2"), "no folder, no line")
    }

    func testTheReferenceUnderTheCaret() {
        let line = "Fix in `Sources/a.swift:12` first."
        XCTAssertEqual(NoteCodeReference.at(12, in: line), NoteCodeReference(path: "Sources/a.swift", line: 12))
        XCTAssertNil(NoteCodeReference.at(1, in: line))
        XCTAssertNil(NoteCodeReference.at(6, in: line), "a blank")
        XCTAssertEqual(NoteCodeReference.at(5, in: "[see](lib/x.rb:3)")?.path, "lib/x.rb")
    }

    func testTextAndLinkRoundTrip() {
        XCTAssertEqual(NoteCodeReference(path: "a/b.swift", line: 4, endLine: 9).text, "a/b.swift:4-9")
        XCTAssertEqual(NoteCodeReference(path: "a/b.swift", line: 4, column: 2).text, "a/b.swift:4:2")
        let root = URL(fileURLWithPath: "/tmp/repo")
        XCTAssertEqual(NoteCodeReference.link(file: root.appendingPathComponent("Sources/a.swift"), root: root, lines: 7...7), "`Sources/a.swift:7`")
        XCTAssertEqual(NoteCodeReference.link(file: root.appendingPathComponent("Sources/a.swift"), root: root, lines: 7...9), "`Sources/a.swift:7-9`")
        XCTAssertEqual(
            NoteCodeReference.parse(NoteCodeReference.link(file: root.appendingPathComponent("x/y.py"), root: root, lines: 3...5)),
            NoteCodeReference(path: "x/y.py", line: 3, endLine: 5))
        XCTAssertNil(NoteCodeReference.relativePath(of: URL(fileURLWithPath: "/elsewhere/a.swift"), in: root))
    }

    func testAReferenceResolvesOnlyInsideTheCheckout() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("noteRefs-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("src"), withIntermediateDirectories: true)
        try "a\nb\n".write(to: root.appendingPathComponent("src/a.swift"), atomically: true, encoding: .utf8)
        let outside = FileManager.default.temporaryDirectory.appendingPathComponent("noteRefsOut-\(UUID().uuidString).txt")
        try "secret".write(to: outside, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: outside) }
        try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("src/out.txt"), withDestinationURL: outside)
        XCTAssertNotNil(NoteCodeReference(path: "src/a.swift", line: 1).resolve(in: root))
        XCTAssertNil(NoteCodeReference(path: "src/missing.swift").resolve(in: root))
        XCTAssertNil(NoteCodeReference(path: "src", line: 1).resolve(in: root), "a folder isn't a file")
        XCTAssertNil(NoteCodeReference(path: "src/out.txt", line: 1).resolve(in: root), "a link out of the checkout")
        XCTAssertEqual(NoteCodeReference.checkout(fromProperty: root.path, known: [root])?.path, root.path)
        XCTAssertEqual(NoteCodeReference.checkout(fromProperty: root.path + "/", known: [root])?.path, root.path)
        XCTAssertNil(NoteCodeReference.checkout(fromProperty: "relative/path", known: [root]))
        XCTAssertNil(NoteCodeReference.checkout(fromProperty: root.path, known: []), "a folder no window knows isn't a checkout")
        XCTAssertNil(NoteCodeReference.checkout(fromProperty: "/etc", known: [root]))
        XCTAssertNil(NoteCodeReference.checkout(fromProperty: root.appendingPathComponent("src").path, known: [root]), "a folder inside isn't the checkout")
    }

    func testAGlanceReadsOnlyASmallRegularFile() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("noteGlance-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let small = root.appendingPathComponent("a.swift")
        try "let a = 1\n".write(to: small, atomically: true, encoding: .utf8)
        XCTAssertEqual(NoteCodeReference.glanceText(small), "let a = 1\n")
        XCTAssertNil(NoteCodeReference.glanceText(small, limit: 4), "over the limit")
        XCTAssertNil(NoteCodeReference.glanceText(root), "a folder")
        XCTAssertNil(NoteCodeReference.glanceText(root.appendingPathComponent("missing.swift")))
        let fifo = root.appendingPathComponent("pipe.txt")
        XCTAssertEqual(mkfifo(fifo.path, 0o600), 0)
        XCTAssertNil(NoteCodeReference.glanceText(fifo), "a pipe would block the read")
    }

    func testTheExcerptNumbersTheLinesAround() {
        let text = (1...20).map { "line \($0)" }.joined(separator: "\n")
        XCTAssertEqual(NoteCodeReference.excerpt(of: text, line: 10, around: 1), " 9  line 9\n10  line 10\n11  line 11")
        XCTAssertEqual(NoteCodeReference.excerpt(of: "a\nb", line: nil), "1  a\n2  b")
        XCTAssertEqual(NoteCodeReference.excerpt(of: text, line: 99, around: 0), "20  line 20", "a line past the end: the last")
    }
}
