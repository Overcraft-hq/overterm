import GhosttyKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// Issue #80's editor items: a file tab's right-click menu (EDIT-U7), the
/// editor's commands in ⌘K (EDIT-U8).
@MainActor
final class EditorTabsAndProblemsTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tabs-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    private func makeEditor() -> EditorViewController {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        editor.workspaceRoot = { [folder] in folder }
        return editor
    }

    /// Files `names`, each written and opened in turn: their tabs in that order.
    private func open(_ names: [String], in editor: EditorViewController) async throws -> [EditorBuffer] {
        for name in names {
            let url = folder.appendingPathComponent(name)
            try "// \(name)\n".write(to: url, atomically: true, encoding: .utf8)
            let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
            XCTAssertTrue(opened)
        }
        return editor.buffers
    }

    private func perform(_ title: String, in menu: NSMenu?) {
        guard let item = menu?.items.first(where: { $0.title == title }), let action = item.action else {
            return XCTFail("no enabled \(title) in \(menu?.items.map(\.title) ?? [])")
        }
        _ = (item.target as? NSObject)?.perform(action, with: item)
    }

    // MARK: EDIT-U7

    func testATabsMenuHasTheClosesThePathFinderAndOpenWith() async throws {
        let editor = makeEditor()
        _ = try await open(["a.swift", "b.swift"], in: editor)
        let menu = try XCTUnwrap(editor.tabMenu(at: 1))
        XCTAssertEqual(
            menu.items.map(\.title),
            ["Close", "Close Others", "Close to the Right", "Close Saved", "", "Copy Path", "Copy Relative Path", "", "Reveal in Finder", "Open With"])
        func enabled(_ title: String) -> Bool { menu.items.first { $0.title == title }?.action != nil }
        XCTAssertTrue(enabled("Close Others"))
        XCTAssertFalse(enabled("Close to the Right"), "the last tab has nothing to its right")
        XCTAssertTrue(enabled("Copy Path") && enabled("Copy Relative Path") && enabled("Reveal in Finder"))
        XCTAssertNotNil(menu.items.last?.submenu, "Open With lists the file's apps")
        XCTAssertNil(editor.tabMenu(at: 5))
    }

    func testCopyPathAndRevealAreTheTabsFile() async throws {
        let editor = makeEditor()
        _ = try await open(["a.swift", "b.swift"], in: editor)
        let board = try XCTUnwrap(GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD))
        perform("Copy Relative Path", in: editor.tabMenu(at: 0))
        XCTAssertEqual(board.string(forType: .string), "a.swift")
        perform("Copy Path", in: editor.tabMenu(at: 0))
        XCTAssertEqual(board.string(forType: .string), folder.appendingPathComponent("a.swift").path)
        var revealed: [URL] = []
        let reveal = EditorViewController.revealInFinder
        EditorViewController.revealInFinder = { revealed.append($0) }
        defer { EditorViewController.revealInFinder = reveal }
        perform("Reveal in Finder", in: editor.tabMenu(at: 1))
        XCTAssertEqual(revealed, [folder.appendingPathComponent("b.swift")])
    }

    func testAPanesOutputHasNoPathToCopyOrReveal() async throws {
        let editor = makeEditor()
        _ = try await open(["a.swift"], in: editor)
        editor.openReadOnly("output\n", name: "zsh output")
        let menu = try XCTUnwrap(editor.tabMenu(at: editor.activeIndex))
        for title in ["Copy Path", "Copy Relative Path", "Reveal in Finder", "Open With"] {
            let item = try XCTUnwrap(menu.items.first { $0.title == title })
            XCTAssertTrue(item.action == nil || !item.isEnabled, "\(title) is greyed")
            XCTAssertNil(item.submenu)
        }
        XCTAssertTrue(menu.items.first { $0.title == "Close" }?.action != nil, "it still closes")
    }

    func testCloseOthersAndToTheRightKeepTheTabRightClicked() async throws {
        let editor = makeEditor()
        let opened = try await open(["a.swift", "b.swift", "c.swift", "d.swift"], in: editor)
        perform("Close to the Right", in: editor.tabMenu(at: 1))
        XCTAssertEqual(editor.buffers.map(\.name), ["a.swift", "b.swift"])
        XCTAssertTrue(editor.active === opened[1], "the one clicked shows when the one showing closed")
        perform("Close Others", in: editor.tabMenu(at: 0))
        XCTAssertEqual(editor.buffers.map(\.name), ["a.swift"])
        XCTAssertTrue(editor.active === opened[0])
        XCTAssertNil(editor.tabMenu(at: 0)?.items.first { $0.title == "Close Others" }?.action, "nothing else to close")
    }

    func testCloseSavedLeavesTheFilesWithEdits() async throws {
        let editor = makeEditor()
        let opened = try await open(["a.swift", "b.swift", "c.swift"], in: editor)
        opened[1].document.markEdited()
        editor.activate(2)
        perform("Close Saved", in: editor.tabMenu(at: 0))
        XCTAssertEqual(editor.buffers.map(\.name), ["b.swift"])
        XCTAssertTrue(editor.hasUnsavedEdits(opened[1]))
        XCTAssertEqual(editor.unsavedNames, ["b.swift"])
    }

    func testClosingSeveralGoesThroughEachTabsOwnClose() async throws {
        let editor = makeEditor()
        let opened = try await open(["a.swift", "b.swift", "c.swift"], in: editor)
        // Each through closeBuffer — the tab's own close and its question.
        var finished: Bool?
        editor.closeBuffers([opened[0], opened[2]], showing: opened[1]) { finished = $0 }
        XCTAssertEqual(finished, true)
        XCTAssertEqual(editor.buffers.map(\.name), ["b.swift"])
        XCTAssertTrue(editor.active === opened[1])
    }

    // MARK: EDIT-U8

    func testThePalettesEditorCommandsAreTheOnesThatApplyHere() async throws {
        let editor = makeEditor()
        XCTAssertTrue(editor.paletteCommands.isEmpty, "no file open, no rows")
        _ = try await open(["a.swift"], in: editor)
        let ids = editor.paletteCommands.map(\.id)
        XCTAssertTrue(ids.allSatisfy { KeyCommands.byID[$0]?.editor == true })
        for id in ["editor.goToLine", "editor.goToSymbol", "editor.toggleComment", "editor.format", "editor.closeFile", "editor.toggleZoom"] {
            XCTAssertTrue(ids.contains(id), id)
        }
        XCTAssertFalse(ids.contains("editor.goToFile"), "⌘K has its own row for it")
        for id in ["editor.markdownPreview", "editor.nextConflict", "editor.acceptOurs", "editor.markResolved", "terraform.validate", "editor.nextFile"] {
            XCTAssertFalse(ids.contains(id), "\(id) does nothing here")
        }
        // In the order of the Shortcuts list.
        XCTAssertEqual(ids, KeyCommands.all.map(\.id).filter { ids.contains($0) })

        _ = try await open(["b.md"], in: editor)
        XCTAssertTrue(editor.paletteCommands.map(\.id).contains("editor.markdownPreview"))
        XCTAssertTrue(editor.paletteCommands.map(\.id).contains("editor.nextFile"), "two files open")

        editor.openReadOnly("output\n", name: "zsh output")
        let readOnly = editor.paletteCommands.map(\.id)
        XCTAssertTrue(readOnly.contains("editor.goToLine"))
        XCTAssertFalse(readOnly.contains("editor.toggleComment") || readOnly.contains("editor.deleteLine"), "nothing edits a read-only tab")
    }

    func testAnEditorRowShowsItsKeyAsBoundNow() throws {
        let command = try XCTUnwrap(KeyCommands.byID["editor.toggleComment"])
        let row = PaletteItem(id: "a.editor.\(command.id)", group: .action, title: command.title, subtitle: "Editor", symbol: "", command: command.id) { _, _ in }
        let key = try XCTUnwrap(Keybindings.shared.key(for: command)?.display)
        XCTAssertEqual(PaletteCommands.withLiveKeys([row]).first?.subtitle, "Editor  \(key)")
    }
}
