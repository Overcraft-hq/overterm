import AppKit
import XCTest
import Combine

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

final class FileTreeTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func mkdir(_ path: String) throws {
        try FileManager.default.createDirectory(at: dir.appendingPathComponent(path), withIntermediateDirectories: true)
    }

    private func touch(_ path: String) {
        FileManager.default.createFile(atPath: dir.appendingPathComponent(path).path, contents: Data())
    }

    // MARK: treeRoot

    func testTreeRootIsTheEnclosingCheckout() throws {
        try mkdir("repo/.git")
        try mkdir("repo/Sources/Deep")
        XCTAssertEqual(FileTreeModel.treeRoot(for: dir.appendingPathComponent("repo/Sources/Deep").path).path, dir.appendingPathComponent("repo").standardizedFileURL.path)
    }

    func testTreeRootFindsAWorktreeByItsGitFile() throws {
        // A linked worktree's .git is a file pointing at the main repo.
        try mkdir("wt/src")
        touch("wt/.git")
        XCTAssertEqual(FileTreeModel.treeRoot(for: dir.appendingPathComponent("wt/src").path).path, dir.appendingPathComponent("wt").standardizedFileURL.path)
    }

    func testTreeRootOutsideACheckoutIsTheCwd() throws {
        try mkdir("plain/sub")
        let cwd = dir.appendingPathComponent("plain/sub")
        XCTAssertEqual(FileTreeModel.treeRoot(for: cwd.path).path, cwd.standardizedFileURL.path)
    }

    // MARK: Model

    @MainActor
    func testRowsListFoldersFirstAndHideGitNoise() throws {
        try mkdir("b-dir")
        try mkdir(".git")
        touch("a-file.txt")
        touch("file10.txt")
        touch("file2.txt")
        touch(".DS_Store")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        XCTAssertEqual(tree.rows.map(\.entry.name), ["b-dir", "a-file.txt", "file2.txt", "file10.txt"])
        XCTAssertEqual(tree.rows.map(\.depth), [0, 0, 0, 0])
    }

    /// `ln -s`: a linked folder is a folder that opens, a linked file a
    /// file, each saying its target; one whose target is gone, said.
    @MainActor func testSymbolicLinksListAsWhatTheyPointTo() throws {
        try mkdir("shared")
        touch("shared/a.txt")
        touch("notes.md")
        let manager = FileManager.default
        try manager.createSymbolicLink(atPath: dir.appendingPathComponent("linked").path, withDestinationPath: "shared")
        try manager.createSymbolicLink(atPath: dir.appendingPathComponent("readme.md").path, withDestinationPath: "notes.md")
        try manager.createSymbolicLink(atPath: dir.appendingPathComponent("gone").path, withDestinationPath: "nowhere")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        let linked = try XCTUnwrap(tree.rows.first { $0.entry.name == "linked" })
        XCTAssertTrue(linked.entry.isDirectory, "a linked folder is a folder")
        XCTAssertEqual(linked.entry.linkTarget, "shared")
        tree.toggle(linked)
        XCTAssertTrue(tree.rows.contains { $0.depth == 1 && $0.entry.name == "a.txt" }, "and opens: \(tree.rows.map(\.entry.name))")
        let readme = try XCTUnwrap(tree.rows.first { $0.entry.name == "readme.md" })
        XCTAssertFalse(readme.entry.isDirectory)
        XCTAssertEqual(readme.entry.linkTarget, "notes.md")
        let gone = try XCTUnwrap(tree.rows.first { $0.entry.name == "gone" })
        XCTAssertTrue(gone.entry.isBrokenLink)
        XCTAssertNil(tree.rows.first { $0.entry.name == "notes.md" }?.entry.linkTarget, "a plain file has none")
    }

    @MainActor
    func testToggleExpandsAndCollapsesInPlace() throws {
        try mkdir("src")
        touch("src/main.swift")
        touch("README.md")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        let src = try XCTUnwrap(tree.rows.first { $0.entry.name == "src" })

        tree.toggle(src)
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "main.swift", "README.md"])
        XCTAssertEqual(tree.rows.map(\.depth), [0, 1, 0])
        XCTAssertTrue(tree.rows[0].isExpanded)

        tree.toggle(tree.rows[0])
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "README.md"])
    }

    @MainActor
    func testExpandedFoldersSurviveSwitchingRoots() throws {
        try mkdir("one/src")
        try mkdir("two")
        let tree = FileTreeModel()
        let one = dir.appendingPathComponent("one")
        tree.setRoot(one)
        tree.toggle(try XCTUnwrap(tree.rows.first))
        XCTAssertTrue(tree.rows[0].isExpanded)

        tree.setRoot(dir.appendingPathComponent("two"))
        tree.setRoot(one)
        XCTAssertTrue(tree.rows[0].isExpanded)
    }

    @MainActor
    func testReloadPicksUpNewFiles() throws {
        let tree = FileTreeModel()
        tree.setRoot(dir)
        XCTAssertTrue(tree.rows.isEmpty)
        touch("new.txt")
        XCTAssertTrue(tree.rows.isEmpty, "listings are cached until reload")
        tree.reload()
        XCTAssertEqual(tree.rows.map(\.entry.name), ["new.txt"])
    }
}

extension FileTreeTests {
    @MainActor
    func testInvalidateRefreshesOnlyThatFolder() throws {
        try mkdir("src")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        tree.toggle(try XCTUnwrap(tree.rows.first))
        touch("src/new.swift")
        touch("top.txt")

        tree.invalidate([dir.appendingPathComponent("src")])
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "new.swift"], "root listing is still cached")
    }

    /// FSEvents reports real paths (/private/var/…, symlinks resolved),
    /// not the URL the tree was given.
    @MainActor
    func testInvalidateMatchesTheRealPathFSEventsReports() throws {
        try mkdir("src")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        tree.toggle(try XCTUnwrap(tree.rows.first))
        touch("src/new.swift")
        // As the watcher hands it over: a string, with a trailing slash.
        let reported = FileTreeModel.realPath(dir.appendingPathComponent("src")) + "/"
        XCTAssertTrue(reported.hasPrefix("/private/"), reported)
        tree.invalidate(paths: [reported])
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "new.swift"])
    }

    @MainActor
    func testInvalidateIgnoresGitAndUnlistedFolders() throws {
        try mkdir("src")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        touch("late.txt")
        tree.invalidate([dir.appendingPathComponent(".git/objects"), dir.appendingPathComponent("src")])
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src"], "src was never listed, .git is ignored")
    }

    @MainActor
    func testDeletedExpandedFolderDisappears() throws {
        try mkdir("gone/inner")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        tree.toggle(try XCTUnwrap(tree.rows.first))
        try FileManager.default.removeItem(at: dir.appendingPathComponent("gone"))
        tree.invalidate([dir])
        XCTAssertTrue(tree.rows.isEmpty)
    }
}

extension FileTreeTests {
    @MainActor
    func testGitignoredEntriesAreFlagged() async throws {
        _ = try await Git.run(["init", "-q"], in: dir)
        try "node_modules/\n*.log\n".write(to: dir.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        try mkdir("node_modules/pkg")
        try mkdir("src")
        touch("debug.log")
        touch("README.md")

        let tree = FileTreeModel()
        tree.setRoot(dir)
        let deadline = Date().addingTimeInterval(5)
        while !tree.rows.contains(where: \.isIgnored), Date() < deadline {
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        let flags = Dictionary(uniqueKeysWithValues: tree.rows.map { ($0.entry.name, $0.isIgnored) })
        XCTAssertEqual(flags["node_modules"], true)
        XCTAssertEqual(flags["debug.log"], true)
        XCTAssertEqual(flags["src"], false)
        XCTAssertEqual(flags["README.md"], false)
        XCTAssertEqual(flags[".gitignore"], false)
    }
}

extension FileTreeTests {
    /// FSEvents rescans the root (MustScanSubDirs) when it drops events —
    /// a hundred times in 8 s on a napped app. A rescan that finds the
    /// folder as it was neither asks git again nor redraws; a changed
    /// folder, or its .gitignore edited, still does.
    @MainActor
    func testARescanThatFindsNothingChangedAsksGitNothing() async throws {
        _ = try await Git.run(["init", "-q"], in: dir)
        try "*.log\n".write(to: dir.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        touch("debug.log")
        touch("README.md")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        let deadline = Date().addingTimeInterval(5)
        while !tree.rows.contains(where: \.isIgnored), Date() < deadline {
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        XCTAssertTrue(tree.rows.contains { $0.entry.name == "debug.log" && $0.isIgnored })
        let checks = tree.ignoreChecks
        var published = 0
        let sink = tree.$rows.dropFirst().sink { _ in published += 1 }
        defer { sink.cancel() }

        let root = FileTreeModel.realPath(dir) + "/"
        for _ in 0..<100 { tree.invalidate(paths: [root]) }
        XCTAssertEqual(tree.ignoreChecks, checks, "the same listing, git not asked again")
        XCTAssertEqual(published, 0, "the same rows, nothing redrawn")
        XCTAssertTrue(tree.rows.contains { $0.entry.name == "debug.log" && $0.isIgnored }, "what git said still stands")

        touch("trace.log")
        tree.invalidate(paths: [root])
        XCTAssertEqual(tree.ignoreChecks, checks + 1, "a new entry is asked about")
        XCTAssertTrue(tree.rows.contains { $0.entry.name == "trace.log" })

        // The .gitignore edited, nothing else: its date says so.
        let gitignore = dir.appendingPathComponent(".gitignore")
        try "*.log\n*.md\n".write(to: gitignore, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(60)], ofItemAtPath: gitignore.path)
        tree.invalidate(paths: [root])
        XCTAssertEqual(tree.ignoreChecks, checks + 2, "a changed .gitignore is asked about")
        let until = Date().addingTimeInterval(5)
        while !tree.rows.contains(where: { $0.entry.name == "README.md" && $0.isIgnored }), Date() < until {
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        XCTAssertTrue(tree.rows.contains { $0.entry.name == "README.md" && $0.isIgnored })
    }

    // MARK: The keyboard (A11Y-U2)

    @MainActor
    func testTheKeyboardWalksAndFoldsTheTree() throws {
        try mkdir("src")
        touch("src/main.swift")
        touch("README.md")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "README.md"])
        tree.moveSelection(by: 1)
        XCTAssertEqual(tree.selectedRow?.entry.name, "src", "nothing picked: ↓ is the first row")
        tree.expandSelection()
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "main.swift", "README.md"], "→ opens a closed folder")
        tree.expandSelection()
        XCTAssertEqual(tree.selectedRow?.entry.name, "main.swift", "→ on an open one: its first child")
        tree.collapseSelection()
        XCTAssertEqual(tree.selectedRow?.entry.name, "src", "← on a file: its folder")
        tree.collapseSelection()
        XCTAssertEqual(tree.rows.map(\.entry.name), ["src", "README.md"], "← on an open folder closes it")
        tree.moveSelection(by: 5)
        XCTAssertEqual(tree.selectedRow?.entry.name, "README.md", "the last row stays the last")
        tree.moveSelection(by: -9)
        XCTAssertEqual(tree.selectedRow?.entry.name, "src")
    }

    /// EDIT-U1: ← on a closed folder goes to its parent, as on a file.
    @MainActor
    func testLeftOnAClosedFolderGoesToItsParent() throws {
        try mkdir("src/inner")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        tree.moveSelection(by: 1)
        tree.expandSelection()
        tree.expandSelection()
        XCTAssertEqual(tree.selectedRow?.entry.name, "inner")
        XCTAssertEqual(tree.selectedRow?.isExpanded, false)
        tree.collapseSelection()
        XCTAssertEqual(tree.selectedRow?.entry.name, "src")
    }

    /// EDIT-U1: Space, F2 and ⌘⌫ (⌘⌦ too) are Files' own; anything else held
    /// with them is not.
    func testFilesOwnKeys() {
        XCTAssertEqual(FileTreeKey(keyCode: 49, modifiers: []), .quickLook)
        XCTAssertEqual(FileTreeKey(keyCode: 36, modifiers: [.option]), .insertPath)
        XCTAssertEqual(FileTreeKey(keyCode: 76, modifiers: [.option, .numericPad]), .insertPath)
        XCTAssertNil(FileTreeKey(keyCode: 36, modifiers: [.option, .command]))
        XCTAssertEqual(FileTreeKey(keyCode: 120, modifiers: [.function]), .rename)
        XCTAssertEqual(FileTreeKey(keyCode: 51, modifiers: [.command]), .trash)
        XCTAssertEqual(FileTreeKey(keyCode: 117, modifiers: [.command, .function]), .trash)
        XCTAssertNil(FileTreeKey(keyCode: 51, modifiers: []), "⌫ alone deletes nothing")
        XCTAssertNil(FileTreeKey(keyCode: 51, modifiers: [.command, .shift]))
        XCTAssertNil(FileTreeKey(keyCode: 49, modifiers: [.control]))
        XCTAssertNil(FileTreeKey(keyCode: 120, modifiers: [.option]))
        XCTAssertNil(FileTreeKey(keyCode: 36, modifiers: []), "↩ is SidebarKey's")
    }

    /// EDIT-U1: a click picks the row and gives the tree the keyboard.
    @MainActor
    func testAClickTakesTheKeyboard() throws {
        touch("README.md")
        let tree = FileTreeModel()
        tree.setRoot(dir)
        var taken = 0
        tree.takeKeyboard = { taken += 1 }
        guard let row = tree.rows.first else { return XCTFail("a row") }
        tree.clicked(row)
        XCTAssertEqual(tree.selection, row.id)
        XCTAssertEqual(taken, 1)
    }

    /// EDIT-U1: what VoiceOver says of a row.
    func testARowSaysWhatItIs() {
        let folder = FileRow(
            entry: FileEntry(url: URL(fileURLWithPath: "/r/src"), isDirectory: true), depth: 0, isExpanded: true, isIgnored: false)
        XCTAssertEqual(folder.accessibilityLabel(mark: nil), "src, folder, expanded")
        XCTAssertEqual(folder.accessibilityLabel(mark: .modified), "src, folder, expanded, has changes")
        let file = FileRow(
            entry: FileEntry(url: URL(fileURLWithPath: "/r/build.log"), isDirectory: false), depth: 1, isExpanded: false, isIgnored: true)
        XCTAssertEqual(file.accessibilityLabel(mark: .untracked), "build.log, untracked, ignored")
        var link = FileEntry(url: URL(fileURLWithPath: "/r/shared"), isDirectory: false)
        link.linkTarget = "../gone"
        link.isBrokenLink = true
        XCTAssertEqual(
            FileRow(entry: link, depth: 0, isExpanded: false, isIgnored: false).accessibilityLabel(mark: nil), "shared, link to ../gone, missing")
    }
}
