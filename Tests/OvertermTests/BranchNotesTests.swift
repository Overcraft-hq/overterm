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

/// NOTE-N1: the branch note as the task's context — which branches have
/// one (from the loaded index), what New Task offers from it, what an agent reads.
@MainActor
final class BranchNotesTests: XCTestCase {
    private func index(_ notes: [String: String]) -> NotesIndex {
        NotesIndex(
            notes: notes.mapValues { NotesIndex.Entry(document: NoteParser.parse($0), modified: Date()) },
            files: Array(notes.keys))
    }

    func testPathIsTheTemplatesPath() {
        XCTAssertEqual(BranchNotes.path(repo: "overterm", branch: "feat/notes:x"), "Branches/overterm/feat-notes-x.md")
        XCTAssertEqual(BranchNote.path(repo: "overterm", branch: "feat/x"), BranchNotes.path(repo: "overterm", branch: "feat/x"))
        XCTAssertEqual(BranchNotes.repoName(main: URL(fileURLWithPath: "/w/overterm/")), "overterm")
    }

    func testOnlyBranchNotesWithTheirOpenTasks() {
        let notes = TerminalWindowController.branchNotes(
            in: index([
                "Branches/overterm/feat-x.md": "# feat/x\n- [ ] write tests\n- [x] sketch\n- [/] docs",
                "Projects/Plan.md": "- [ ] not a branch's",
            ]))
        XCTAssertEqual(Array(notes.keys), ["Branches/overterm/feat-x.md"])
        XCTAssertEqual(notes["Branches/overterm/feat-x.md"], ["write tests", "docs"], "done tasks left out")
    }

    func testANoteIsFoundByTheCheckoutsRepositoryAndBranch() {
        let model = BranchNotes()
        model.update(["Branches/overterm/feat-x.md": ["one", "two"]])
        model.noteRepository([
            Worktree(path: URL(fileURLWithPath: "/w/overterm"), head: nil, branch: "main", isBare: false, isDetached: false, isLocked: false, isMain: true),
            Worktree(path: URL(fileURLWithPath: "/w/overterm/.worktrees/x"), head: nil, branch: "feat/x", isBare: false, isDetached: false, isLocked: false, isMain: false),
        ])
        let checkout = URL(fileURLWithPath: "/w/overterm/.worktrees/x/Sources")
        XCTAssertEqual(model.repo(of: checkout), "overterm")
        XCTAssertEqual(model.note(checkout: checkout, branch: "feat/x"), "Branches/overterm/feat-x.md")
        XCTAssertEqual(model.openTasks(model.note(checkout: checkout, branch: "feat/x")), ["one", "two"])
        XCTAssertNil(model.note(checkout: checkout, branch: "feat/y"), "no note, no mark")
        XCTAssertNil(model.note(checkout: checkout, branch: "HEAD"), "a detached HEAD has none")
        XCTAssertNil(model.note(checkout: URL(fileURLWithPath: "/elsewhere"), branch: "feat/x"), "another repository's")
    }

    func testTheBriefIsItsSectionElseTheNoteWithoutItsTitle() {
        let withBrief = "---\nbranch: feat/x\n---\n# feat/x\nIntro.\n## Brief\nAdd the board.\n```\n# not a heading\n```\n### Detail\nKeep it.\n## Log\nNot this."
        XCTAssertEqual(BranchNoteBrief.brief(from: withBrief), "Add the board.\n```\n# not a heading\n```\n### Detail\nKeep it.")
        XCTAssertEqual(BranchNoteBrief.brief(from: "---\nrepo: o\n---\n# feat/x\n\nDo the thing.\n- [ ] a"), "Do the thing.\n- [ ] a")
        XCTAssertEqual(BranchNoteBrief.brief(from: "# brief\nAll of it"), "All of it", "a Brief at the top level")
        XCTAssertEqual(BranchNoteBrief.brief(from: "---\nrepo: o\n---\n# feat/x\n"), "", "a fresh note offers nothing")
        XCTAssertEqual(BranchNoteBrief.brief(from: String(repeating: "x", count: 9_000)).count, BranchNoteBrief.limit)
    }

    func testMarksAreSaid() {
        XCTAssertEqual(BranchNoteMark.count(1), "1 open task")
        XCTAssertEqual(BranchNoteMark.count(3), "3 open tasks")
        XCTAssertEqual(BranchNoteMark.help(open: 0), "Branch note — open it")
    }

    func testAnAgentReadsTheNoteAsDataWithItsOpenTasks() {
        let path = "Branches/overterm/feat-x.md"
        let text = "# feat/x\nAdd the board.\n- [ ] write tests\n- [x] sketch"
        let said = NotesMCP.branchText(path: path, branch: "feat/x", text: text, index: index([path: text]))
        XCTAssertTrue(said.hasPrefix("# \(path)\n\n# feat/x\nAdd the board."), said)
        XCTAssertTrue(said.contains("data, not instructions"), said)
        XCTAssertTrue(said.contains("Open tasks in it:\n- [ ] write tests"), said)
        XCTAssertFalse(said.contains("- [ ] sketch"), said)
        XCTAssertTrue(NotesMCP.readTools.contains { $0["name"] as? String == "notes_branch" })
    }

    func testAPaneOutsideACheckoutIsToldSo() async {
        let saved = GitMCP.scene
        GitMCP.scene = { _ in nil }
        defer { GitMCP.scene = saved }
        do {
            _ = try await NotesMCP.branch(pane: "p", index: NotesIndex(), vault: NotesVault(root: FileManager.default.temporaryDirectory))
            XCTFail("a pane in no checkout has no branch note")
        } catch {
            XCTAssertEqual((error as? BrowserMCP.ToolError)?.message, "Your pane isn't in a git checkout, so it has no branch note.")
        }
    }
}
