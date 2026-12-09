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

@MainActor
final class OvergitModelTests: XCTestCase {
    private var repo: URL!
    /// A plain `swift test` run shares the app's real defaults, and
    /// `toggle` writes which sections are open. Put it back.
    private var savedSections: [String]?

    override func setUp() async throws {
        savedSections = AppEnvironment.defaults.stringArray(forKey: "overgitSections")
        repo = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-overgit-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git(["init", "-q", "-b", "main"])
        try "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try await git(["add", "-A"])
        try await git(["commit", "-q", "-m", "Add a"])
        try await git(["tag", "v1.0"])
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: repo)
        if let savedSections {
            AppEnvironment.defaults.set(savedSections, forKey: "overgitSections")
        } else {
            AppEnvironment.defaults.removeObject(forKey: "overgitSections")
        }
    }

    private func git(_ arguments: [String]) async throws {
        _ = try await Git.run(["-c", "user.email=t@t", "-c", "user.name=T"] + arguments, in: repo)
    }

    func testReadsTheOpenSectionsOfARealRepository() async {
        let model = OvergitModel()
        model.visible = true
        model.setRoot(repo)
        await model.refresh()
        XCTAssertTrue(model.isRepository)
        XCTAssertEqual(model.commits.map(\.subject), ["Add a"])
        XCTAssertEqual(model.graph.count, 1)
        XCTAssertEqual(model.branches.map(\.name), ["main"])
        XCTAssertNil(model.error)
    }

    /// The point of the whole design: a section nobody opened costs
    /// nothing.
    func testAShutSectionIsNotRead() async {
        let model = OvergitModel()
        model.visible = true
        model.setRoot(repo)
        await model.refresh()
        XCTAssertTrue(model.tags.isEmpty, "Tags is shut by default")

        model.toggle(.tags)
        await model.refresh()
        XCTAssertEqual(model.tags.map(\.name), ["v1.0"])

        // Shutting it keeps what it read — reopening should not blink.
        model.toggle(.tags)
        XCTAssertEqual(model.tags.map(\.name), ["v1.0"])
    }

    /// Nothing is read at all while the panel is not the one on screen.
    func testAPanelThatIsNotShowingReadsNothing() async {
        let model = OvergitModel()
        model.setRoot(repo)
        await model.refresh()
        XCTAssertTrue(model.commits.isEmpty)
        XCTAssertFalse(model.isRepository)

        model.visible = true
        await model.refresh()
        XCTAssertEqual(model.commits.count, 1)
    }

    func testOutsideARepository() async throws {
        let plain = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-plain-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: plain) }
        let model = OvergitModel()
        model.visible = true
        model.setRoot(plain)
        await model.refresh()
        XCTAssertFalse(model.isRepository)
        XCTAssertTrue(model.commits.isEmpty)
        XCTAssertNil(model.error, "not being a repository is not an error to show")
    }

    /// A tab switch moves the root; what the old one's git said must not
    /// land in the new one's panel.
    func testTheRootIsClearedWhenItMoves() async {
        let model = OvergitModel()
        model.visible = true
        model.setRoot(repo)
        await model.refresh()
        XCTAssertFalse(model.commits.isEmpty)
        model.setRoot(FileManager.default.temporaryDirectory)
        XCTAssertTrue(model.commits.isEmpty, "the old checkout's history goes with it")
        XCTAssertNil(model.selected)
    }

    /// `worktrees` and `pullRequests` are the window's, not git's: the
    /// panel shows them but never reads them.
    func testTheSectionsThatAreNotRead() {
        XCTAssertFalse(OvergitModel.Section.worktrees.isRead)
        XCTAssertFalse(OvergitModel.Section.pullRequests.isRead)
        XCTAssertTrue(OvergitModel.Section.commits.isRead)
    }

    /// `worktrees` was a panel of its own; somebody who left the sidebar
    /// there lands in Overgit, where their worktrees went.
    func testTheOldWorktreesPanelMapsToOvergit() {
        XCTAssertEqual(SidebarPanel(stored: "worktrees"), .git)
        XCTAssertEqual(SidebarPanel(stored: "snippets"), .snippets)
        XCTAssertEqual(SidebarPanel(stored: nil), .files)
        XCTAssertEqual(SidebarPanel(stored: "nonsense"), .files)
    }

    func testTheKeyboardStandsOnSectionsAndTheOpenCommits() async {
        let model = OvergitModel()
        model.visible = true
        model.setRoot(repo)
        if !model.isExpanded(.commits) { model.toggle(.commits) }
        await model.refresh()
        let sha = try? XCTUnwrap(model.commits.first?.sha)
        XCTAssertTrue(model.keyItems().contains(.commit(sha ?? "")), "an open Commits' commits can be stood on")
        model.keyFocus = .section(.commits)
        model.moveKeyFocus(by: 1)
        XCTAssertEqual(model.keyFocus, .commit(sha ?? ""))
        XCTAssertEqual(model.selected, sha, "a commit stood on is selected")
        XCTAssertEqual(model.keyCommit?.subject, "Add a")
        model.setKeySectionOpen(false)
        XCTAssertEqual(model.keyFocus, .section(.commits), "← on a commit closes its section and stands on its title")
        XCTAssertFalse(model.isExpanded(.commits))
        XCTAssertFalse(model.keyItems().contains(.commit(sha ?? "")))
        model.setKeySectionOpen(true)
        XCTAssertTrue(model.isExpanded(.commits))
    }

    /// GIT-U9: past the setting's count, "Older commits…" reads the next
    /// page after the last one listed; a refresh keeps the pages read, and
    /// another checkout starts from the setting's count again.
    func testOlderCommitsReadTheNextPage() async throws {
        let saved = Settings.shared.value("general.overgitCommits")
        Settings.shared.set("general.overgitCommits", .int(50))
        defer { Settings.shared.set("general.overgitCommits", saved) }
        let script = "for i in $(seq 2 120); do git -c user.email=t@t -c user.name=T commit -q --allow-empty -m \"Commit $i\"; done"
        _ = try await Git.run(URL(fileURLWithPath: "/bin/sh"), ["-c", script], in: repo)

        let model = OvergitModel()
        model.visible = true
        model.setRoot(repo)
        if !model.isExpanded(.commits) { model.toggle(.commits) }
        await model.refresh()
        XCTAssertEqual(model.commits.count, 50)
        XCTAssertTrue(model.hasOlderCommits)
        let items = model.keyItems()
        XCTAssertEqual(items.firstIndex(of: .olderCommits), items.firstIndex(of: .commit(model.commits[49].sha)).map { $0 + 1 }, "the row under the last commit can be stood on")

        model.keyFocus = .olderCommits
        await model.readOlderCommits()
        XCTAssertEqual(model.commits.count, 100)
        XCTAssertEqual(model.graph.count, 100, "the graph laid out again over the whole list")
        XCTAssertEqual(model.commits[50].subject, "Commit 70", "the page follows on from the last one listed")
        XCTAssertEqual(model.keyFocus, .commit(model.commits[50].sha), "the keyboard goes on to the first commit it brought")
        XCTAssertTrue(model.hasOlderCommits)

        await model.readOlderCommits()
        XCTAssertEqual(model.commits.map(\.subject).last, "Add a")
        XCTAssertEqual(model.commits.count, 120)
        XCTAssertFalse(model.hasOlderCommits, "nothing older: the row goes")
        XCTAssertFalse(model.keyItems().contains(.olderCommits))
        XCTAssertEqual(Set(model.commits.map(\.sha)).count, 120, "none twice")

        await model.refresh()
        XCTAssertEqual(model.commits.count, 120, "a refresh keeps the pages read")

        model.setRoot(nil)
        XCTAssertEqual(model.olderPages, 0)
        model.setRoot(repo)
        await model.refresh()
        XCTAssertEqual(model.commits.count, 50, "another checkout starts from the setting's count")
    }

    /// GIT-U9: "Older commits…" pressed while another read runs (a commit
    /// the watcher saw): that read's follow-up brings the page, and the
    /// keyboard still goes on to the first commit it brought — it was left
    /// on a row that had gone.
    func testOlderCommitsPressedDuringAReadStillMoveTheKeyboard() async throws {
        let saved = Settings.shared.value("general.overgitCommits")
        Settings.shared.set("general.overgitCommits", .int(50))
        defer { Settings.shared.set("general.overgitCommits", saved) }
        let script = "for i in $(seq 2 60); do git -c user.email=t@t -c user.name=T commit -q --allow-empty -m \"Commit $i\"; done"
        _ = try await Git.run(URL(fileURLWithPath: "/bin/sh"), ["-c", script], in: repo)

        let model = OvergitModel()
        model.visible = true
        model.setRoot(repo)
        if !model.isExpanded(.commits) { model.toggle(.commits) }
        await model.refresh()
        XCTAssertEqual(model.commits.count, 50)
        model.keyFocus = .olderCommits

        // A read is running when the row is pressed.
        let running = Task { await model.refresh() }
        await Task.yield()
        await model.readOlderCommits()
        await running.value
        // The follow-up read runs in a task of its own.
        let deadline = Date().addingTimeInterval(10)
        while (model.commits.count != 60 || model.isReading), Date() < deadline { try await Task.sleep(nanoseconds: 20_000_000) }
        XCTAssertEqual(model.commits.count, 60)
        XCTAssertEqual(model.commits[50].subject, "Commit 10", "the page follows on from the last one listed")
        XCTAssertEqual(model.keyFocus, .commit(model.commits[50].sha), "the keyboard goes on to the first commit it brought")
        XCTAssertEqual(model.keyCommit?.subject, "Commit 10")
    }

    /// GIT-U1: Changes' rows in the order drawn, and where Space leaves the keyboard.
    func testChangesRowsAndWhereSpaceLeavesTheKeyboard() {
        let files = GitStatus.parse(porcelainZ: "M  a.swift\0 M b.swift\0MM c.swift\0UU d.swift\0?? e.txt\0")
        let conflicts = ConflictProgress(operation: .merge, unresolved: files.filter { $0.kind == .conflicted }, known: ["d.swift"], markers: [:])
        let items = OvergitChangeList.keyItems(files: files, conflicts: conflicts)
        XCTAssertEqual(
            items,
            [
                .conflict("d.swift"), .change("a.swift", staged: true), .change("c.swift", staged: true),
                .change("b.swift", staged: false), .change("c.swift", staged: false), .change("e.txt", staged: false),
            ])
        // Down the list: the next of its group, else the one before, else the file where it went.
        XCTAssertEqual(OvergitChangeList.after(toggling: .change("b.swift", staged: false), in: items), .change("c.swift", staged: false))
        XCTAssertEqual(OvergitChangeList.after(toggling: .change("e.txt", staged: false), in: items), .change("c.swift", staged: false))
        XCTAssertEqual(OvergitChangeList.after(toggling: .conflict("d.swift"), in: items), .change("d.swift", staged: true))

        let model = OvergitModel()
        if !model.isExpanded(.changes) { model.toggle(.changes) }
        model.keyFocus = .section(.changes)
        model.moveKeyFocus(by: 1, changes: items)
        XCTAssertEqual(model.keyFocus, .conflict("d.swift"))
        XCTAssertEqual(model.keyFile(in: files, conflicts: conflicts)?.path, "d.swift")
        model.moveKeyFocus(by: 2, changes: items)
        XCTAssertEqual(model.keyFile(in: files, conflicts: conflicts)?.path, "c.swift")
        model.setKeySectionOpen(false)
        XCTAssertEqual(model.keyFocus, .section(.changes), "← on a file closes Changes and stands on its title")
        XCTAssertFalse(model.keyItems(changes: items).contains(.conflict("d.swift")))
        model.toggle(.changes)
    }

    /// One list, two menus: the right click's and `m`'s.
    func testTheRowMenusAreOneList() {
        let file = GitStatus.parse(porcelainZ: " M b.swift\0")[0]
        let model = OvergitModel()
        let diff = DiffModel()
        XCTAssertEqual(
            OvergitMenuEntry.titles(OvergitMenus.change(file, staged: false, diff: diff, model: model, onOpen: {})),
            ["Stage", "Open Diff", "—", "Discard Changes…"])
        let menu = OvergitMenuEntry.menu(OvergitMenus.change(file, staged: true, diff: diff, model: model, onOpen: {}))
        XCTAssertEqual(menu.items.map(\.title), ["Unstage", "Open Diff", "", "Discard Changes…"])
        // Discard asks — the same question whichever menu chose it.
        (menu.items.last as? ClosureMenuItem).map { _ = $0.target?.perform($0.action) }
        XCTAssertEqual(model.discarding?.path, "b.swift")
    }
}
