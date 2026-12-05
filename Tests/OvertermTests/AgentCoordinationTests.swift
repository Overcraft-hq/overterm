import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// ERA-N8: the bridge's coordination tools — an agent's status line and
/// question as its own words (one line, visible, masked, capped), the calls
/// for the pane's tab only, and `git_worktrees`: branches and counts, the
/// changed files' names only when allowed, never a file's content.
@MainActor
final class AgentCoordinationTests: XCTestCase {
    private var scratch: URL!

    override func setUp() async throws {
        scratch = FileManager.default.temporaryDirectory.appendingPathComponent("coordination-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        AgentCoordinationMCP.tabOfPane = { MCPAsker.tab(ofPane: $0) }
        AgentCoordinationMCP.ask = { question, pane in await MCPApprovals.shared.ask(question: question, pane: pane) }
        AgentCoordinationMCP.asking = { MCPApprovals.shared.asksQuestion(pane: $0) }
        try? FileManager.default.removeItem(at: scratch)
    }

    private func text(_ answer: [String: Any]) -> String {
        ((answer["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    // MARK: Pure

    func testAStatusLineIsOneVisibleMaskedCappedLine() {
        XCTAssertEqual(AgentStatusLine.cleaned("  Running\n the   tests\t "), "Running the tests")
        XCTAssertNil(AgentStatusLine.cleaned(" \n\t "))
        let token = "ghp_" + "abcdefghijklmnopqrstuvwxyz0123456789AB"
        XCTAssertFalse(AgentStatusLine.cleaned("pushing with \(token)")!.contains(token))
        XCTAssertTrue(AgentStatusLine.cleaned("a\u{202E}b")!.contains("\\u{202E}"))
        let long = AgentStatusLine.cleaned(String(repeating: "x", count: 500))!
        XCTAssertEqual(long.count, AgentStatusLine.maxLength)
        XCTAssertTrue(long.hasSuffix("…"))
        let line = AgentStatusLine(text: "Running the tests", pane: "p", set: Date(timeIntervalSince1970: 0))
        XCTAssertEqual(line.shown(now: Date(timeIntervalSince1970: 180)), "Its agent says: “Running the tests” · 3 min ago")
    }

    func testAQuestionNeedsTwoToFourShortDistinctChoices() {
        func parse(_ arguments: [String: Any]) -> String? {
            if case .failure(let error) = AgentQuestion.parse(arguments) { return error.message }
            return nil
        }
        XCTAssertNotNil(parse(["choices": ["a", "b"]]))
        XCTAssertNotNil(parse(["question": "Which?", "choices": ["a"]]))
        XCTAssertNotNil(parse(["question": "Which?", "choices": ["a", "b", "c", "d", "e"]]))
        XCTAssertNotNil(parse(["question": "Which?", "choices": ["a", "A"]]))
        XCTAssertNotNil(parse(["question": "Which?", "choices": ["a", "Not now"]]))
        XCTAssertNotNil(parse(["question": "Which?", "choices": ["a", String(repeating: "b", count: 61)]]))
        XCTAssertNotNil(parse(["question": "Which?", "choices": ["a", 2]]))
        guard case .success(let question) = AgentQuestion.parse(["question": " Keep the old API?\n", "choices": ["Keep it", "Drop\nit"]]) else {
            return XCTFail("a good question")
        }
        XCTAssertEqual(question.question, "Keep the old API?")
        XCTAssertEqual(question.choices, ["Keep it", "Drop it"])
    }

    func testWorktreesTextNamesFilesOnlyWhenAllowed() {
        var mine = WorktreesText.Entry(folder: "wt-feat")
        mine.branch = "feat/pr"
        mine.isYours = true
        mine.ahead = 2
        mine.behind = 0
        var other = WorktreesText.Entry(folder: "wt-done")
        other.branch = "done"
        other.uncommitted = 1
        other.statuses = [AgentStatusLine(text: "Fixing the login", pane: "q", set: Date())]
        let hidden = WorktreesText.text([mine, other], base: "main", namesAllowed: false, total: 2)
        XCTAssertTrue(hidden.contains("- wt-feat [feat/pr] (yours)") && hidden.contains("2 ahead, 0 behind"), hidden)
        XCTAssertTrue(hidden.contains("An agent there says: “Fixing the login”") && hidden.contains(WorktreesText.statusNote), hidden)
        XCTAssertTrue(hidden.contains("aren't shared") && !hidden.contains("Files changed"), hidden)
        other.changed = ["a.swift", "b.swift"]
        other.changedTotal = 60
        let shown = WorktreesText.text([other], base: nil, namesAllowed: true, total: 1)
        XCTAssertTrue(shown.contains("Files changed (60): a.swift, b.swift, …"), shown)
        let z = " M a.swift\0R  new.swift\0old.swift\0?? a -> b.txt\0?? new/x.swift\0"
        XCTAssertEqual(WorktreesText.paths(porcelainZ: z), ["a.swift", "new.swift", "a -> b.txt", "new/x.swift"])
        XCTAssertEqual(WorktreesText.untracked(porcelainZ: z), 2)
        XCTAssertEqual(WorktreesText.paths(nameOnlyZ: "a\0b c\0"), ["a", "b c"])
        var cut = WorktreesText.Entry(folder: "big")
        cut.changed = ["a"]
        cut.changedTotal = 1
        cut.changedAtLeast = true
        XCTAssertTrue(WorktreesText.text([cut], base: nil, namesAllowed: true, total: 1).contains("Files changed (1+)"))
        XCTAssertEqual(WorktreesText.merged(["a", "b"], ["b", "c"]).names, ["a", "b", "c"])
    }

    // MARK: The calls

    func testSetStatusSetsAndClearsThePanesTabOnly() async throws {
        let tab = Tab(terminal: TerminalView(), agent: .claude)
        AgentCoordinationMCP.tabOfPane = { $0 == "pane-1" ? tab : nil }
        let set = text(try await AgentCoordinationMCP.call("set_status", ["text": "Running the tests"], pane: "pane-1"))
        XCTAssertTrue(set.contains("Running the tests"), set)
        XCTAssertEqual(tab.agentStatus?.text, "Running the tests")
        XCTAssertEqual(tab.agentStatus?.pane, "pane-1")
        XCTAssertTrue(TabItemView.tooltip(tab).hasPrefix(tab.title + "\nIts agent says: “Running the tests”"))
        let lost = try await AgentCoordinationMCP.call("set_status", ["text": "x"], pane: "pane-2")
        XCTAssertEqual(lost["isError"] as? Bool, true)
        _ = try await AgentCoordinationMCP.call("set_status", ["text": "  "], pane: "pane-1")
        XCTAssertNil(tab.agentStatus)
        XCTAssertEqual(TabItemView.tooltip(tab), tab.title)
    }

    func testAskUserReturnsTheChoicePressedOrSaysNothingWasChosen() async throws {
        let tab = Tab(terminal: TerminalView(), agent: .claude)
        AgentCoordinationMCP.tabOfPane = { _ in tab }
        AgentCoordinationMCP.asking = { _ in false }
        var asked: AgentQuestion?
        AgentCoordinationMCP.ask = { question, _ in
            asked = question
            return .allowed("Drop it")
        }
        let arguments: [String: Any] = ["question": "Keep the old API?", "choices": ["Keep it", "Drop it"]]
        let chose = text(try await AgentCoordinationMCP.call("ask_user", arguments, pane: "pane-1"))
        XCTAssertEqual(chose, AgentQuestion.answered("Drop it"))
        XCTAssertEqual(asked?.choices, ["Keep it", "Drop it"])
        AgentCoordinationMCP.ask = { _, _ in .declined }
        let dismissed = text(try await AgentCoordinationMCP.call("ask_user", arguments, pane: "pane-1"))
        XCTAssertEqual(dismissed, AgentQuestion.dismissed)
        AgentCoordinationMCP.ask = { _, _ in .timedOut }
        let late = try await AgentCoordinationMCP.call("ask_user", arguments, pane: "pane-1")
        XCTAssertEqual(late["isError"] as? Bool, true)
        AgentCoordinationMCP.asking = { _ in true }
        let already = text(try await AgentCoordinationMCP.call("ask_user", arguments, pane: "pane-1"))
        XCTAssertEqual(already, AgentQuestion.alreadyAsking)
        do {
            _ = try await AgentCoordinationMCP.call("ask_user", ["question": "Which?", "choices": ["only one"]], pane: "pane-1")
            XCTFail("one choice is refused")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("2 to 4"), error.message)
        }
    }

    func testTwoQuestionsAtOnceFromOnePaneAskOnce() async throws {
        let tab = Tab(terminal: TerminalView(), agent: .claude)
        AgentCoordinationMCP.tabOfPane = { _ in tab }
        AgentCoordinationMCP.asking = { _ in false }
        var asked = 0
        AgentCoordinationMCP.ask = { _, _ in
            asked += 1
            for _ in 0..<20 { await Task.yield() }
            return .allowed("Yes")
        }
        func ask() -> Task<String, Never> {
            Task { @MainActor in
                let answer = try? await AgentCoordinationMCP.call("ask_user", ["question": "Ship?", "choices": ["Yes", "No"]], pane: "pane-1")
                return answer.map { self.text($0) } ?? ""
            }
        }
        let first = ask()
        let second = ask()
        let answers = [await first.value, await second.value]
        XCTAssertEqual(asked, 1)
        XCTAssertTrue(answers.contains(AgentQuestion.alreadyAsking), "\(answers)")
    }

    func testAQuestionIsHeldAsAnMCPRequestAndAnsweredByAChoice() async {
        let approvals = MCPApprovals()
        approvals.inFront = { _ in false }
        guard case .success(let question) = AgentQuestion.parse(["question": "Ship?", "choices": ["Yes", "Not yet"]]) else { return XCTFail() }
        let asking = Task { await approvals.ask(question: question, pane: "pane-q") }
        for _ in 0..<100 where approvals.pending.isEmpty { await Task.yield() }
        XCTAssertTrue(approvals.asksQuestion(pane: "pane-q"))
        XCTAssertEqual(approvals.pending.first?.question?.choices, ["Yes", "Not yet"])
        XCTAssertEqual(approvals.pending.first?.confirmation.detail, "Ship?")
        if let id = approvals.pending.first?.id { approvals.answer(id, typed: "Not yet") }
        let outcome = await asking.value
        XCTAssertEqual(outcome, .allowed("Not yet"))
        XCTAssertFalse(approvals.asksQuestion(pane: "pane-q"))
    }

    // MARK: git_worktrees

    private func git(_ arguments: [String], in folder: URL) async throws {
        _ = try await Git.run(["-c", "user.name=t", "-c", "user.email=t@t"] + arguments, in: folder)
    }

    func testGitWorktreesListsBranchesAndNamesOnlyWhenAllowed() async throws {
        let repo = scratch.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git(["init", "-q", "-b", "main"], in: repo)
        try "a\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try await git(["add", "."], in: repo)
        try await git(["commit", "-q", "-m", "init"], in: repo)
        let feat = scratch.appendingPathComponent("wt-feat")
        let other = scratch.appendingPathComponent("wt-other")
        try await git(["worktree", "add", "-q", "-b", "feat", feat.path], in: repo)
        try await git(["worktree", "add", "-q", "-b", "other", other.path], in: repo)
        try "secret content\n".write(to: other.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)
        try await git(["add", "."], in: other)
        try await git(["commit", "-q", "-m", "b"], in: other)
        try "changed\n".write(to: other.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)

        let key = other.resolvingSymlinksInPath().standardizedFileURL.path
        let scene = GitMCP.Scene(
            checkout: feat, worktrees: nil, pullRequest: nil, statuses: [key: [AgentStatusLine(text: "Adding b", pane: "q")]])
        guard let repository = await GitMCP.repository(of: feat) else { return XCTFail("the repository") }
        let hidden = await GitMCP.worktrees(scene, repo: repository, names: false)
        XCTAssertTrue(hidden.contains("Worktrees of this repository: 3"), hidden)
        XCTAssertTrue(hidden.contains("- wt-feat [feat] (yours)"), hidden)
        XCTAssertTrue(hidden.contains("- wt-other [other]") && hidden.contains("1 ahead, 0 behind"), hidden)
        XCTAssertTrue(hidden.contains("1 file changed, uncommitted"), hidden)
        XCTAssertTrue(hidden.contains("An agent there says: “Adding b”"), hidden)
        XCTAssertFalse(hidden.contains("b.txt"), hidden)
        let named = await GitMCP.worktrees(scene, repo: repository, names: true)
        XCTAssertTrue(named.contains("Files changed (2): b.txt, a.txt"), named)
        XCTAssertFalse(named.contains("secret content") || named.contains("changed\n"), named)
    }
}
