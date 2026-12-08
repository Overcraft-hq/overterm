import GhosttyKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// Issue #80's editor items: a file tab's right-click menu (EDIT-U7), the
/// editor's commands in ⌘K (EDIT-U8), the file's problems as a list (EDIT-U9)
/// and somewhere to go from a file the editor can't show (EDIT-U13).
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

        _ = try await open(["notes.txt"], in: editor)
        XCTAssertFalse(editor.paletteCommands.map(\.id).contains("editor.toggleComment"), "plain text has no comment to toggle")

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

    // MARK: EDIT-U9

    private let problems = [
        EditorDiagnostic(range: NSRange(location: 14, length: 1), severity: .warning, message: "never used", source: nil),
        EditorDiagnostic(range: NSRange(location: 16, length: 1), severity: .error, message: "cannot find 'b' in scope\nsecond line", source: "sourcekit"),
        EditorDiagnostic(range: NSRange(location: 2, length: 0), severity: .hint, message: "could be a let", source: "sourcekit"),
        EditorDiagnostic(range: NSRange(location: 14, length: 1), severity: .error, message: "type mismatch", source: "sourcekit"),
    ]

    func testTheProblemsListIsByLineAndColumnWorstFirst() {
        // "let a = 1\n" then "print(b)\n": line 2 starts at 10.
        let rows = EditorViewController.problemRows(problems, lineStarts: [0, 10, 19])
        XCTAssertEqual(rows.map(\.diagnostic.message), ["could be a let", "type mismatch", "never used", "cannot find 'b' in scope\nsecond line"])
        XCTAssertEqual(rows.map(\.line), [1, 2, 2, 2])
        XCTAssertEqual(rows.map(\.column), [3, 5, 5, 7])
    }

    func testTheProblemsListFiltersByEveryWordTyped() {
        let rows = EditorViewController.problemRows(problems, lineStarts: [0, 10, 19])
        func messages(_ query: String) -> [String] { EditorViewController.problemRows(rows, matching: query).map(\.diagnostic.message) }
        XCTAssertEqual(messages("").count, 4)
        XCTAssertEqual(messages("error"), ["type mismatch", "cannot find 'b' in scope\nsecond line"])
        XCTAssertEqual(messages("SCOPE"), ["cannot find 'b' in scope\nsecond line"])
        XCTAssertEqual(messages("2:5"), ["type mismatch", "never used"])
        XCTAssertEqual(messages("warning never"), ["never used"])
        XCTAssertEqual(messages("sourcekit hint"), ["could be a let"])
        XCTAssertTrue(messages("nothing like it").isEmpty)
    }

    func testAProblemsRowSaysItsSeverityLineAndFirstLine() {
        let theme = EditorViewController.makeTheme(background: .black)
        let rows = EditorViewController.problemRows(problems, lineStarts: [0, 10, 19])
        let error = EditorViewController.problemItem(rows[3], theme: theme)
        XCTAssertEqual(error.title, "cannot find 'b' in scope")
        XCTAssertEqual(error.detail, "Line 2:7 · sourcekit")
        XCTAssertEqual(error.badge, "err")
        let warning = EditorViewController.problemItem(rows[2], theme: theme)
        XCTAssertEqual(warning.detail, "Line 2:5")
        XCTAssertEqual(warning.badge, "warn")
    }

    func testTheStatusBarsCountsOpenTheListAndAChoiceGoesThere() async throws {
        let editor = makeEditor()
        let url = folder.appendingPathComponent("main.swift")
        try "let a = 1\nprint(b)\nlet c = 3\n".write(to: url, atomically: true, encoding: .utf8)
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        editor.statusBar.onProblems?()
        XCTAssertNil(editor.picker, "no problems: nothing to list")
        editor.active?.serverDiagnostics = [
            EditorDiagnostic(range: NSRange(location: 16, length: 1), severity: .error, message: "cannot find 'b' in scope", source: nil),
            EditorDiagnostic(range: NSRange(location: 23, length: 1), severity: .warning, message: "never used", source: nil),
        ]
        editor.statusBar.onProblems?()
        let picker = try XCTUnwrap(editor.picker)
        XCTAssertEqual(picker.identifier?.rawValue, "problems")
        XCTAssertEqual(picker.itemTitles, ["cannot find 'b' in scope", "never used"])
        picker.setQuery("never")
        XCTAssertEqual(picker.itemTitles, ["never used"])
        picker.chooseSelected()
        XCTAssertNil(editor.picker)
        XCTAssertEqual(editor.selectedLine, 3)

        // The text changed under the list (a reload): its offsets are of
        // the text before, so the list is put away.
        editor.statusBar.onProblems?()
        XCTAssertEqual(editor.picker?.identifier?.rawValue, "problems")
        EditorViewController.replaceWhole(try XCTUnwrap(editor.active), with: "// reloaded\nlet a = 1\nprint(b)\n")
        // Put away once the edit has been laid out: a turn of the main queue.
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in DispatchQueue.main.async { done.resume() } }
        XCTAssertNil(editor.picker, "no row reveals an offset of the text before")
    }

    // MARK: EDIT-U13

    func testAFileTheEditorCantShowOffersItsAppAndFinder() async throws {
        let apps = IsolatedApps()
        let preview = ExternalApp(bundleID: "test.overterm.preview", name: "Preview", url: folder.appendingPathComponent("Preview.app"))
        let zed = ExternalApp(bundleID: "test.overterm.zed", name: "Zed", url: folder.appendingPathComponent("Zed.app"))
        apps.installed = [preview, zed]
        apps.defaultBundleID = preview.bundleID
        let suite = "overterm-unshown-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set(zed.bundleID, forKey: OpenWith.rememberedKey)
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white,
            opener: ExternalOpener(apps: apps, defaults: defaults))
        _ = editor.view

        let image = folder.appendingPathComponent("archive.dat")
        try Data([0x89, 0x50, 0x4E, 0x47, 0x00, 0x00, 0x01]).write(to: image)
        let opened = await withCheckedContinuation { done in editor.open(image) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        XCTAssertEqual(editor.document.unavailable, "Binary file.")
        XCTAssertFalse(editor.unshownView.isHidden)
        XCTAssertFalse(editor.unshownActions.isHidden)
        XCTAssertEqual(editor.unshownOpen.title, "Open in Preview", "the file's own app, not the one picked for text")

        editor.unshownOpen.performClick(nil)
        for _ in 0..<100 where apps.opened.isEmpty { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertEqual(apps.opened, [IsolatedApps.Opened(file: image, bundleID: preview.bundleID)])
        XCTAssertEqual(defaults.string(forKey: OpenWith.rememberedKey), zed.bundleID, "Open With's pick is left as it was")

        var revealed: [URL] = []
        let reveal = EditorViewController.revealInFinder
        EditorViewController.revealInFinder = { revealed.append($0) }
        defer { EditorViewController.revealInFinder = reveal }
        editor.revealUnshownFile()
        XCTAssertEqual(revealed, [image])

        // No app of its own: the one Open With would use.
        apps.defaultBundleID = nil
        XCTAssertEqual(editor.opener.unshownApp(for: image), zed)

        // Another app picked through Open With: the button names it at once.
        let nova = ExternalApp(bundleID: "test.overterm.nova", name: "Nova", url: folder.appendingPathComponent("Nova.app"))
        apps.installed.append(nova)
        editor.opener.open(image, with: nova)
        XCTAssertEqual(editor.unshownOpen.title, "Open in Nova")
    }

    func testATextFileOrAPanesOutputHasNoneOfIt() async throws {
        let editor = makeEditor()
        _ = try await open(["a.swift"], in: editor)
        XCTAssertTrue(editor.unshownView.isHidden)
        editor.openReadOnly("output\n", name: "zsh output")
        XCTAssertTrue(editor.unshownView.isHidden)
        XCTAssertNil(editor.fileURL(of: try XCTUnwrap(editor.active)), "a pane's output is no file")
    }
}
