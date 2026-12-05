import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermE2E

/// EDIT-G2: the editor's open files saved with the session and reopened —
/// paths, caret and scroll only, the file showing read, the rest when
/// shown, a file gone said.
@MainActor
final class EditorSessionTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-editor-session-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    private func editor() -> EditorViewController {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        return editor
    }

    private func file(_ name: String, _ text: String) throws -> URL {
        let url = folder.appendingPathComponent(name)
        try text.write(to: url, atomically: true, encoding: .utf8)
        return url
    }

    func testRestorableKeepsOrderAndPicksTheNearestWhenTheShownOneIsGone() {
        let session = EditorSession(
            files: [.init(path: "/a"), .init(path: "/b"), .init(path: "/c"), .init(path: "/b"), .init(path: "relative")], selected: 1)
        let all = session.restorable { _ in true }
        XCTAssertEqual(all.files.map(\.path), ["/a", "/b", "/c"], "duplicates and relative paths dropped")
        XCTAssertEqual(all.selected, 1)
        XCTAssertEqual(all.gone, [])

        let noB = session.restorable { $0 != "/b" }
        XCTAssertEqual(noB.files.map(\.path), ["/a", "/c"])
        XCTAssertEqual(noB.selected, 1, "the next one along shows")
        XCTAssertEqual(noB.gone, ["b"])

        let onlyA = EditorSession(files: [.init(path: "/a"), .init(path: "/b")], selected: 1).restorable { $0 == "/a" }
        XCTAssertEqual(onlyA.selected, 0, "else the one before")
        XCTAssertNil(EditorSession(files: [.init(path: "/a")], selected: 0).restorable { _ in false }.selected)
    }

    func testGoneSentence() {
        XCTAssertNil(EditorSession.goneSentence([]))
        XCTAssertEqual(EditorSession.goneSentence(["a.swift"]), "“a.swift”, open when Overterm last quit, is no longer on disk.")
        XCTAssertEqual(
            EditorSession.goneSentence(["a", "b", "c", "d", "e"]),
            "5 files open when Overterm last quit are no longer on disk: “a”, “b”, “c” and 2 more.")
    }

    func testAnOlderSessionFileReadsWithNoEditorAndTheNewKeyIsAdditive() throws {
        let old = #"{"tabs":[{"isPinned":false,"workingDirectory":"/repo"}],"selectedIndex":0}"#
        let state = try JSONDecoder().decode(SessionState.self, from: Data(old.utf8))
        XCTAssertNil(state.editor)
        var withEditor = state
        withEditor.editor = EditorSession(files: [.init(path: "/repo/a.swift", caret: 4, scrollX: 0, scrollY: 120)], selected: 0, shown: true)
        let data = try withEditor.encoded()
        XCTAssertEqual(try JSONDecoder().decode(SessionState.self, from: data), withEditor)
        // The tabs' keys are where they were: an older version reads the rest and ignores `editor`.
        let object = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        XCTAssertNotNil(object?["tabs"])
        XCTAssertNotNil(object?["editor"])
    }

    func testSavesFilesWithCaretAndLeavesOutWhatIsNoFile() async throws {
        let a = try file("a.swift", "let one = 1\nlet two = 2\n")
        let b = try file("b.swift", "let three = 3\n")
        let editor = editor()
        _ = await withCheckedContinuation { done in editor.open(a) { done.resume(returning: $0) } }
        editor.textView.setSelectedRange(NSRange(location: 4, length: 3))
        _ = await withCheckedContinuation { done in editor.open(b) { done.resume(returning: $0) } }
        editor.textView.insertText("// unsaved\n", replacementRange: NSRange(location: 0, length: 0))
        editor.openReadOnly("output", name: "pane.txt")
        let saved = try XCTUnwrap(editor.sessionFiles(shown: true))
        XCTAssertEqual(saved.files.map(\.path), [a.path, b.path], "a pane's output is no file")
        XCTAssertEqual(saved.files[0].caret, 4)
        XCTAssertEqual(saved.files[0].selectionLength, 3)
        XCTAssertNil(saved.selected, "the output was showing")
        XCTAssertEqual(saved.shown, true)
        // The unsaved edit is nowhere in what is kept.
        XCTAssertFalse(String(decoding: try JSONEncoder().encode(saved), as: UTF8.self).contains("unsaved"))
        XCTAssertNil(self.editor().sessionFiles(shown: true), "nothing open, nothing kept")
    }

    func testRestoreReadsOnlyTheShownFileAndSaysWhatIsGone() throws {
        let a = try file("a.swift", "let one = 1\nlet two = 2\n")
        let b = try file("b.swift", "let three = 3\n")
        let session = EditorSession(
            files: [.init(path: a.path, caret: 99), .init(path: folder.appendingPathComponent("gone.swift").path), .init(path: b.path, caret: 4)],
            selected: 2)
        let editor = editor()
        let gone = editor.restoreSession(session)
        XCTAssertEqual(gone, ["gone.swift"])
        XCTAssertEqual(editor.buffers.map(\.name), ["a.swift", "b.swift"])
        XCTAssertEqual(editor.active?.name, "b.swift")
        XCTAssertEqual(editor.textView.string, "let three = 3\n")
        XCTAssertEqual(editor.textView.selectedRange().location, 4)
        XCTAssertTrue(editor.buffers[0].document.isPending, "a.swift is named, not read")
        XCTAssertEqual(editor.buffers[0].storage.length, 0)
        XCTAssertEqual(editor.restoredNote, EditorSession.goneSentence(["gone.swift"]))
        XCTAssertFalse(editor.diskBar.isHidden)
        XCTAssertEqual(editor.diskBar.message, editor.restoredNote)

        // An unread file is never written: a save refuses quietly.
        try editor.buffers[0].document.save("")
        XCTAssertEqual(try String(contentsOf: a, encoding: .utf8), "let one = 1\nlet two = 2\n")
        // Saving again keeps the unread file's place.
        XCTAssertEqual(editor.sessionFiles(shown: true)?.files.first?.caret, 99)

        // Shown, it is read; the caret clamped to its text.
        editor.activate(0)
        XCTAssertFalse(editor.buffers[0].document.isPending)
        XCTAssertEqual(editor.textView.string, "let one = 1\nlet two = 2\n")
        XCTAssertEqual(editor.textView.selectedRange().location, 24)

        editor.dismissRestoredNote()
        XCTAssertNil(editor.restoredNote)
        XCTAssertTrue(editor.diskBar.isHidden)
    }

    func testAPendingFileFollowsARenameUnread() throws {
        let a = try file("a.swift", "x\n")
        let b = try file("b.swift", "y\n")
        let editor = editor()
        editor.restoreSession(EditorSession(files: [.init(path: a.path), .init(path: b.path)], selected: 1))
        let moved = folder.appendingPathComponent("renamed.swift")
        try FileManager.default.moveItem(at: a, to: moved)
        editor.filesMoved(from: a, to: moved)
        XCTAssertTrue(editor.buffers[0].document.isPending)
        XCTAssertEqual(editor.buffers[0].url?.lastPathComponent, "renamed.swift")
        editor.activate(0)
        XCTAssertEqual(editor.textView.string, "x\n")
    }
}
