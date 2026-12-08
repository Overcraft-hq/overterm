import XCTest

@testable import Overterm
@testable import OvertermCore

/// EDIT-N3: each checkout's files used last — Go to File's list before
/// anything is typed, its tie-break after — and ⌃` through the open files
/// in the order they were last used.
@MainActor
final class RecentFilesTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-recent-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    private let one = URL(fileURLWithPath: "/work/one")
    private let two = URL(fileURLWithPath: "/work/two")

    // MARK: The list

    func testTheLastUsedComesFirstAndAFileIsListedOnce() {
        var recent = RecentFiles()
        recent.used("a.swift", in: one)
        recent.used("b.swift", in: one)
        recent.used("c.swift", in: one)
        recent.used("a.swift", in: one)
        XCTAssertEqual(recent.files(in: one), ["a.swift", "c.swift", "b.swift"])
        recent.used("", in: one)
        XCTAssertEqual(recent.files(in: one).count, 3, "an empty path is never kept")
    }

    func testEachCheckoutHasItsOwn() {
        var recent = RecentFiles()
        recent.used("a.swift", in: one)
        recent.used("b.swift", in: two)
        recent.used("c.swift", in: URL(fileURLWithPath: "/work/one/"))
        XCTAssertEqual(recent.files(in: one), ["c.swift", "a.swift"], "the same folder however it is spelled")
        XCTAssertEqual(recent.files(in: two), ["b.swift"])
        XCTAssertEqual(recent.files(in: URL(fileURLWithPath: "/work/three")), [])
        XCTAssertEqual(recent.checkouts.map(\.root), ["/work/one", "/work/two"], "the checkout used last first")
    }

    func testItIsBoundedPerCheckoutAndInCheckouts() {
        var recent = RecentFiles()
        for index in 0..<(RecentFiles.perCheckout + 10) { recent.used("f\(index).swift", in: one) }
        XCTAssertEqual(recent.files(in: one).count, RecentFiles.perCheckout)
        XCTAssertEqual(recent.files(in: one).first, "f\(RecentFiles.perCheckout + 9).swift")
        XCTAssertFalse(recent.files(in: one).contains("f0.swift"), "the oldest go")
        for index in 0..<(RecentFiles.checkoutLimit + 5) { recent.used("a.swift", in: URL(fileURLWithPath: "/work/c\(index)")) }
        XCTAssertEqual(recent.checkouts.count, RecentFiles.checkoutLimit)
        XCTAssertEqual(recent.files(in: one), [], "the checkout used longest ago goes")
    }

    func testAPathIsRelativeToItsCheckoutOrNothing() {
        XCTAssertEqual(RecentFiles.relativePath(of: URL(fileURLWithPath: "/work/one/Sources/a.swift"), in: one), "Sources/a.swift")
        XCTAssertNil(RecentFiles.relativePath(of: URL(fileURLWithPath: "/work/oneother/a.swift"), in: one))
        XCTAssertNil(RecentFiles.relativePath(of: one, in: one))
    }

    // MARK: The store

    func testTheStoreKeepsItAcrossLaunchesAndForgetsFilesThatAreGone() throws {
        let file = folder.appendingPathComponent("recent-files.json")
        let root = folder.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        for name in ["a.swift", "b.swift", "c.swift"] {
            try "x\n".write(to: root.appendingPathComponent(name), atomically: true, encoding: .utf8)
        }
        let store = RecentFilesStore(file: file)
        for name in ["a.swift", "b.swift", "c.swift"] { store.used(root.appendingPathComponent(name), in: root) }
        store.used(URL(fileURLWithPath: "/elsewhere/d.swift"), in: root)
        store.saveNow()
        let attributes = try FileManager.default.attributesOfItem(atPath: file.path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600)

        let again = RecentFilesStore(file: file)
        XCTAssertEqual(again.recent.files(in: root.resolvingSymlinksInPath()), ["c.swift", "b.swift", "a.swift"], "a file outside the checkout is never kept")
        try FileManager.default.removeItem(at: root.appendingPathComponent("b.swift"))
        XCTAssertEqual(again.existing(in: root), ["c.swift", "a.swift"], "a file gone from disk isn't shown")
        again.saveNow()
        XCTAssertEqual(RecentFilesStore(file: file).existing(in: root), ["c.swift", "a.swift"], "and is forgotten")
        XCTAssertEqual(
            RecentFilesStore.relativePath(of: root.resolvingSymlinksInPath().appendingPathComponent("a.swift"), in: root), "a.swift",
            "through symlinks too (/var is /private/var)")
    }

    func testTheAppsFileIsInTheSupportDirectory() {
        XCTAssertEqual(
            AppEnvironment.recentFilesFile.deletingLastPathComponent().standardizedFileURL, AppEnvironment.supportDirectory.standardizedFileURL)
        XCTAssertTrue(AppEnvironment.isIsolated, "a test never writes the user's own")
        XCTAssertEqual(RecentFilesStore.shared.file, AppEnvironment.recentFilesFile)
    }

    // MARK: Go to File

    func testGoToFileListsTheRecentFirstThenTheRest() {
        let files = ["README.md", "Sources/a.swift", "Sources/b.swift", "Sources/c.swift"]
        XCTAssertEqual(
            GoToFileQuery("").ranked(files, recent: ["Sources/c.swift", "Sources/a.swift"]),
            ["Sources/c.swift", "Sources/a.swift", "README.md", "Sources/b.swift"])
        XCTAssertEqual(GoToFileQuery("").ranked(files, recent: ["Sources/c.swift", "Sources/a.swift"], limit: 3).count, 3)
        XCTAssertEqual(GoToFileQuery("").ranked(files), Array(files), "with nothing recent, as before")
    }

    func testTypingStillRanksByTheMatchWithRecencyOnlyBreakingTies() {
        let files = ["Sources/main.swift", "Tests/main.swift", "Sources/Model.swift"]
        XCTAssertEqual(GoToFileQuery("main").ranked(files).first, "Sources/main.swift")
        XCTAssertEqual(GoToFileQuery("main").ranked(files, recent: ["Tests/main.swift"]).first, "Tests/main.swift", "an equal match: the recent one")
        XCTAssertEqual(
            GoToFileQuery("model").ranked(files, recent: ["Tests/main.swift"]).first, "Sources/Model.swift", "a better match beats a recent one")
    }

    // MARK: The cycle

    func testTheOrderIsTheStampsNewestFirst() {
        XCTAssertEqual(RecentFileCycle.order([("a", 1), ("b", 3), ("c", 2), ("d", 0), ("e", 0)]), ["b", "c", "a", "d", "e"])
    }

    func testACycleGoesFurtherEachPressAndComesBack() {
        var cycle = RecentFileCycle(order: ["d", "c", "b", "a"])
        let open: Set = ["a", "b", "c", "d"]
        XCTAssertEqual(cycle.next(open: open), "c")
        XCTAssertEqual(cycle.next(open: open), "b")
        XCTAssertEqual(cycle.next(open: open), "a")
        XCTAssertEqual(cycle.next(open: open), "d", "past the last, back to where it began")
    }

    func testACycleLeavesOutFilesClosedMeanwhile() {
        var cycle = RecentFileCycle(order: ["d", "c", "b", "a"])
        XCTAssertEqual(cycle.next(open: ["a", "b", "c", "d"]), "c")
        XCTAssertEqual(cycle.next(open: ["a", "c", "d"]), "a", "b was closed")
        XCTAssertNil(cycle.next(open: ["a"]), "one file has nowhere to go")
    }

    // MARK: The editor

    private func makeEditor() -> EditorViewController {
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        editor.workspaceRoot = { [folder] in folder }
        return editor
    }

    private func open(_ names: [String], in editor: EditorViewController) async throws {
        for name in names {
            let url = folder.appendingPathComponent(name)
            try "// \(name)\n".write(to: url, atomically: true, encoding: .utf8)
            let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
            XCTAssertTrue(opened)
        }
    }

    func testTheKeyGoesToTheFileUsedLastNotTheNextTab() async throws {
        let editor = makeEditor()
        try await open(["a.swift", "b.swift", "c.swift", "d.swift"], in: editor)
        func name() -> String? { editor.active?.url?.lastPathComponent }
        editor.activate(0)
        editor.activate(2)
        XCTAssertEqual(editor.filesByUse.compactMap { $0.url?.lastPathComponent }, ["c.swift", "a.swift", "d.swift", "b.swift"])
        XCTAssertTrue(editor.perform("editor.recentFile"))
        XCTAssertEqual(name(), "a.swift", "the one before, not a tab beside it")
        XCTAssertNil(editor.recentCycle, "no modifier held: the walk ends at once")
        XCTAssertTrue(editor.perform("editor.recentFile"))
        XCTAssertEqual(name(), "c.swift", "pressed again, back")
        XCTAssertEqual(
            RecentFilesStore.shared.existing(in: folder).prefix(4), ["c.swift", "a.swift", "d.swift", "b.swift"],
            "the checkout's recent files follow")
        XCTAssertTrue(editor.paletteCommands.map(\.id).contains("editor.recentFile"))
    }

    func testAHeldWalkNamesTheFileItStopsOnOnlyAtTheEnd() async throws {
        let editor = makeEditor()
        try await open(["a.swift", "b.swift", "c.swift"], in: editor)
        editor.heldModifiers = { .control }
        editor.stepRecentFile()
        XCTAssertNotNil(editor.recentCycle, "⌃ held: the walk goes on")
        XCTAssertEqual(editor.active?.url?.lastPathComponent, "b.swift")
        editor.stepRecentFile()
        XCTAssertEqual(editor.active?.url?.lastPathComponent, "a.swift", "a second press goes one further")
        XCTAssertEqual(editor.filesByUse.first?.url?.lastPathComponent, "c.swift", "nothing moved while walking")
        editor.endRecentCycle()
        XCTAssertNil(editor.recentCycleMonitor)
        XCTAssertEqual(editor.filesByUse.compactMap { $0.url?.lastPathComponent }, ["a.swift", "c.swift", "b.swift"])
    }

    func testWithOneFileTheKeyDoesNothing() async throws {
        let editor = makeEditor()
        try await open(["a.swift"], in: editor)
        XCTAssertFalse(editor.perform("editor.recentFile"))
        XCTAssertFalse(editor.paletteCommands.map(\.id).contains("editor.recentFile"))
    }

    func testTheKeyIsCtrlBacktickAndNotGhosttysTabKey() {
        let command = KeyCommands.byID["editor.recentFile"]
        XCTAssertEqual(command?.editor, true)
        XCTAssertEqual(command.flatMap { Keybindings.shared.key(for: $0) }, KeyCombo("ctrl+`"))
        XCTAssertNotEqual(KeyCombo("ctrl+`"), KeyCombo("ctrl+tab"))
        XCTAssertFalse(GhosttyDefaultKeys.macOS.contains { $0.key == "ctrl+grave" || $0.key == "ctrl+`" })
    }
}
