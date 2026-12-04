import XCTest

@testable import Overterm
@testable import OvertermShell

/// AGT-N6: an agent's work handed to another for a review — the brief's
/// parts, its cuts, and which reviewers come first. Pure: no agent's real
/// files are read.
final class AgentReviewBriefTests: XCTestCase {
    private func work(commits: [String] = ["Add the export", "Stream rows"], diff: String? = "diff --git a/x b/x\n+one\n") -> AgentReviewBrief.Work {
        AgentReviewBrief.Work(
            agent: .claude, tabTitle: "billing", folder: "/tmp/fake-acme", branch: "billing-export", base: "origin/main", commits: commits,
            stat: " x | 1 +\n 1 file changed, 1 insertion(+)", diff: diff, prompt: "make the export stream", reply: "Done: it streams.")
    }

    func testTheBriefSaysWhereTheWorkIsAndWhatItTouched() {
        let text = AgentReviewBrief.text(work())
        XCTAssertTrue(text.hasPrefix("Work on branch billing-export since it left origin/main (2 commits, and what is not committed yet):"), text)
        XCTAssertTrue(text.contains("- Add the export\n- Stream rows"))
        XCTAssertTrue(text.contains("1 file changed"))
        XCTAssertEqual(AgentReviewBrief.subject(work()), "Claude Code's work in “billing”")
        let message = AgentReviewBrief.message(work())
        XCTAssertTrue(message.contains("Claude Code") && message.contains("Don't change any files"), message)
    }

    func testWithoutABaseOnlyWhatIsNotCommitted() {
        var uncommitted = work(commits: [])
        uncommitted.base = nil
        XCTAssertTrue(AgentReviewBrief.text(uncommitted).hasPrefix("What is not committed yet on branch billing-export:"))
        XCTAssertTrue(AgentReviewBrief.parts(uncommitted).last?.text.hasPrefix("The diff (against HEAD):") == true)
    }

    func testThePartsAreWhatItWasAskedWhatItSaidAndTheDiff() {
        let parts = AgentReviewBrief.parts(work())
        XCTAssertEqual(parts.map(\.title), ["What it was asked", "What it said last", "The diff"])
        XCTAssertTrue(parts[0].text.contains("make the export stream"))
        XCTAssertTrue(parts[1].text.contains("Done: it streams."))
        XCTAssertTrue(parts[2].text.contains("```diff\ndiff --git a/x b/x\n+one\n```"), parts[2].text)
        XCTAssertTrue(parts.allSatisfy(\.on))

        var bare = work(diff: nil)
        bare.prompt = "  "
        bare.reply = nil
        XCTAssertTrue(AgentReviewBrief.parts(bare).isEmpty, "only parts with something in them")
        XCTAssertFalse(bare.isEmpty, "commits alone are work")
        XCTAssertTrue(AgentReviewBrief.Work(agent: .codex, tabTitle: "t", folder: "/tmp").isEmpty)
    }

    func testACutDiffAndLongWordsSaySo() {
        var cut = work()
        cut.diffCut = true
        XCTAssertTrue(AgentReviewBrief.parts(cut).last?.text.hasSuffix("… the rest of the diff left out.") == true)
        let long = String(repeating: "a", count: AgentReviewBrief.maxQuote) + "END"
        XCTAssertTrue(AgentReviewBrief.quote(long, end: true).hasSuffix("END"), "a reply's end is what it concluded")
        XCTAssertFalse(AgentReviewBrief.quote(long, end: false).contains("END"), "a prompt's start is what was asked")
        let many = (0..<(AgentReviewBrief.maxCommits + 3)).map { "commit \($0)" }
        XCTAssertTrue(AgentReviewBrief.text(work(commits: many)).contains("- … 3 older ones"))
    }

    func testADifferentAgentInTheSameCheckoutReviewsFirst() {
        let order = AgentReviewBrief.reviewerOrder(
            reviewed: .claude,
            candidates: [
                (agent: .codex, sameCheckout: false), (agent: .claude, sameCheckout: true), (agent: .codex, sameCheckout: true),
                (agent: .claude, sameCheckout: false),
            ])
        XCTAssertEqual(order, [2, 1, 0, 3])
    }

    func testOnlyClaudeAndCodexSessionsAreRead() {
        XCTAssertTrue(AgentReviewBrief.readsSession(.claude) && AgentReviewBrief.readsSession(.codex))
        XCTAssertFalse(AgentReviewBrief.readsSession(.opencode) || AgentReviewBrief.readsSession(.pi) || AgentReviewBrief.readsSession(.gemini))
        var pi = work()
        pi.agent = .pi
        XCTAssertTrue(AgentReviewBrief.text(pi).contains("pi's conversation isn't read here"), AgentReviewBrief.text(pi))
        XCTAssertFalse(AgentReviewBrief.text(work()).contains("isn't read here"))
    }
}

/// The window's half: what is read of a checkout for the review.
@MainActor
final class AgentReviewWorkTests: XCTestCase {
    func testABranchsCommitsAndDiffSinceItsBaseUncommittedToo() async throws {
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-review-\(UUID().uuidString)")
            .resolvingSymlinksInPath()
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: repo) }
        func git(_ arguments: [String]) async throws {
            _ = try await Git.run(["-c", "user.email=t@t", "-c", "user.name=T"] + arguments, in: repo)
        }
        let file = repo.appendingPathComponent("a.txt")
        try "one\n".write(to: file, atomically: true, encoding: .utf8)
        try await git(["init", "-q", "-b", "main"])
        try await git(["add", "-A"])
        try await git(["commit", "-q", "-m", "Start"])

        // On the base itself: only what isn't committed.
        try "one\nlocal\n".write(to: file, atomically: true, encoding: .utf8)
        let readOnMain = await TerminalWindowController.reviewWork(agent: .pi, title: "t", folder: repo.path)
        let onMain = try XCTUnwrap(readOnMain)
        XCTAssertNil(onMain.0.base)
        XCTAssertEqual(onMain.0.branch, "main")
        XCTAssertTrue(onMain.0.diff?.contains("+local") == true, onMain.0.diff ?? "nil")
        try await git(["checkout", "-q", "--", "a.txt"])

        try await git(["checkout", "-q", "-b", "feat/x"])
        try "one\ntwo\n".write(to: file, atomically: true, encoding: .utf8)
        try await git(["commit", "-qam", "Add two"])
        try "one\ntwo\nthree\n".write(to: file, atomically: true, encoding: .utf8)
        let readBranch = await TerminalWindowController.reviewWork(agent: .pi, title: "t", folder: repo.path)
        let read = try XCTUnwrap(readBranch)
        let work = read.0
        XCTAssertEqual(URL(fileURLWithPath: read.1).lastPathComponent, repo.lastPathComponent)
        XCTAssertEqual(work.branch, "feat/x")
        XCTAssertEqual(work.base, "main")
        XCTAssertEqual(work.commits, ["Add two"])
        XCTAssertTrue(work.diff?.contains("+two") == true && work.diff?.contains("+three") == true, work.diff ?? "nil")
        XCTAssertTrue(work.stat?.contains("a.txt") == true, work.stat ?? "nil")
        XCTAssertNil(work.prompt, "pi's session isn't read")

        let outside = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-review-none-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: outside, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: outside) }
        let none = await TerminalWindowController.reviewWork(agent: .pi, title: "t", folder: outside.path)
        XCTAssertNil(none, "outside a checkout there is nothing")
    }
}
