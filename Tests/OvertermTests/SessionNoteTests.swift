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

/// NOTE-N3: an agent session's result as a note — its path, its text, and
/// its line in the branch's note.
final class SessionNoteTests: XCTestCase {
    private let utc = TimeZone(identifier: "UTC")!
    private let date = Date(timeIntervalSince1970: 1_796_000_000)  // 2026-11-30 00:53 UTC

    func testPathIsUnderSessionsAndNeverWritesOverANote() {
        let path = SessionNote.path(repo: "overterm", branch: "feat/notes", date: date, timeZone: utc)
        XCTAssertEqual(path, "Sessions/overterm/feat-notes 2026-11-30 0053.md")
        let taken: Set<String> = [path, "Sessions/overterm/feat-notes 2026-11-30 0053 2.md"]
        XCTAssertEqual(
            SessionNote.path(repo: "overterm", branch: "feat/notes", date: date, timeZone: utc) { taken.contains($0) },
            "Sessions/overterm/feat-notes 2026-11-30 0053 3.md")
        XCTAssertEqual(SessionNote.linkTarget(path), "Sessions/overterm/feat-notes 2026-11-30 0053")
    }

    private func facts() -> SessionNote.Facts {
        SessionNote.Facts(
            repo: "overterm", branch: "feat/notes", checkout: "/tmp/wt", task: "Save the session\n# not a heading", agent: .claude,
            session: "abc-123", base: "origin/main",
            commits: [.init(sha: "1a2b3c4", subject: "notes: say `it`")],
            files: [
                .init(path: "a.swift", added: 3, removed: 1), .init(path: "logo.png"), .init(path: "new.md", isNew: true),
            ],
            pullRequest: .init(number: 12, state: .open),
            cost: .read(dollars: 1.234, tokens: 12_000, model: "claude-x", started: date, last: date.addingTimeInterval(42 * 60)), saved: date)
    }

    func testTextSaysTaskCommitsFilesAndCost() {
        let text = SessionNote.text(facts(), timeZone: utc)
        XCTAssertTrue(text.hasPrefix("---\nrepo: overterm\nbranch: feat/notes\n"), text)
        XCTAssertTrue(text.contains("agent: Claude Code\nsession: abc-123\nsaved: 2026-11-30 00:53\ntags: [session]\n---\n# Save the session\n"), text)
        XCTAssertTrue(text.contains("Branch [[Branches/overterm/feat-notes|feat/notes]] from `origin/main` · pull request #12 (open)"), text)
        XCTAssertTrue(text.contains("> Save the session\n> # not a heading"), "the task quoted, its heading inert")
        XCTAssertTrue(text.contains("- `1a2b3c4` notes: say `it`"), text)
        XCTAssertTrue(text.contains("3 files · +3 −1 against `origin/main`, uncommitted changes included"), text)
        XCTAssertTrue(text.contains("- `a.swift` +3 −1\n- `logo.png` (binary)\n- `new.md` (new, not committed)"), text)
        XCTAssertTrue(text.contains("≈ $1.23 at list prices · 12K tokens · `claude-x` · 42 min"), text)
        XCTAssertTrue(text.contains("not your bill"), "the money is an estimate, said so")
    }

    func testTextWithNothingSaysSo() {
        var empty = facts()
        empty.task = ""
        empty.commits = []
        empty.files = []
        empty.cost = .notRead(.gemini)
        let text = SessionNote.text(empty, timeZone: utc)
        XCTAssertTrue(text.contains("# feat/notes\n"), "titled by its branch")
        XCTAssertTrue(text.contains("_No task text was kept for this worktree._"))
        XCTAssertTrue(text.contains("_None since `origin/main`._"))
        XCTAssertTrue(text.contains("_No file changed._"))
        XCTAssertTrue(text.contains("Overterm reads only Claude Code's and Codex's own logs"))
        XCTAssertEqual(SessionNote.costLine(.notFound(.codex)), "_No Codex session log was found for this folder._")
    }

    func testFrontmatterQuotesWhatYAMLWouldMisread() {
        var odd = facts()
        odd.branch = "fix: \"it\""
        let text = SessionNote.text(odd, timeZone: utc)
        XCTAssertTrue(text.contains("branch: \"fix: \\\"it\\\"\"\n"), text)
    }

    func testLinkLineAndLinking() {
        let line = SessionNote.linkLine(path: "Sessions/overterm/feat-notes 2026-11-30 0053.md", facts: facts(), timeZone: utc)
        XCTAssertEqual(line, "- [[Sessions/overterm/feat-notes 2026-11-30 0053|2026-11-30 00:53]] — Claude Code · 1 commit · 3 files")

        // No section: made at the end.
        XCTAssertEqual(SessionNote.linking("- one", into: "# b\n\nWhy.\n"), "# b\n\nWhy.\n\n## Sessions\n\n- one\n")
        XCTAssertEqual(SessionNote.linking("- one", into: ""), "## Sessions\n\n- one\n")
        // The section's end, before the next heading; the rest kept.
        let note = "# b\n\n## Sessions\n\n- one\n\n## Tasks\n- [ ] x\n"
        XCTAssertEqual(SessionNote.linking("- two", into: note), "# b\n\n## Sessions\n\n- one\n- two\n\n## Tasks\n- [ ] x\n")
        // An empty section, and one last in the note.
        XCTAssertEqual(SessionNote.linking("- one", into: "## Sessions\n"), "## Sessions\n\n- one\n")
        XCTAssertEqual(SessionNote.linking("- two", into: "## Sessions\n\n- one\n"), "## Sessions\n\n- one\n- two\n")
        // A heading inside a fence isn't the section.
        let fenced = "```\n## Sessions\n```\n"
        XCTAssertEqual(SessionNote.linking("- one", into: fenced), fenced + "\n## Sessions\n\n- one\n")
    }

    func testGitAnswersRead() {
        XCTAssertEqual(
            SessionNote.commits(log: "1a2b\tFirst\n3c4d\tSecond\twith tab\n"),
            [.init(sha: "1a2b", subject: "First"), .init(sha: "3c4d", subject: "Second\twith tab")])
        let files = SessionNote.files(numstatZ: "3\t1\tb.swift\0-\t-\timg.png\0", untrackedZ: "a.md\0b.swift\0")
        XCTAssertEqual(
            files,
            [.init(path: "a.md", isNew: true), .init(path: "b.swift", added: 3, removed: 1), .init(path: "img.png")])
    }

    func testDuration() {
        XCTAssertEqual(SessionNote.duration(30), "under a minute")
        XCTAssertEqual(SessionNote.duration(42 * 60), "42 min")
        XCTAssertEqual(SessionNote.duration(125 * 60), "2 h 5 min")
        XCTAssertEqual(SessionNote.duration(120 * 60), "2 h")
    }
}
