import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// `task_start`: a second agent proposed on a card that opens New Task
/// filled in — the arguments it takes, the agent's words made visible, no
/// chains, a No that holds, an isolation that never starts weaker, and
/// nothing started but by the person's Create.
@MainActor
final class AgentTaskTests: XCTestCase {
    private var root: URL!
    private let process = ActivityProcessID(pid: 4242, start: 1_000_000)

    override func setUp() async throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("agent-task-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        AgentTaskMCP.reset()
    }

    override func tearDown() async throws {
        AgentTaskMCP.reset()
        try? FileManager.default.removeItem(at: root)
    }

    // MARK: The arguments

    private func parsed(_ arguments: [String: Any]) -> AgentTaskProposal? { try? AgentTaskProposal.parse(arguments).get() }
    private func refusal(_ arguments: [String: Any]) -> String? {
        if case .failure(let refusal) = AgentTaskProposal.parse(arguments) { return refusal.message }
        return nil
    }

    func testOnlyItsFourArgumentsAreTaken() {
        XCTAssertEqual(
            parsed(["branch": "fix/login", "base": "feat/login", "agent": "codex", "task": "Fix it"]),
            AgentTaskProposal(branch: "fix/login", base: "feat/login", agent: .codex, text: "Fix it"))
        for extra in ["permission_mode", "arguments", "setup", "copy", "isolation", "network", "repository", "pane", "tab", "layout"] {
            let said = refusal(["branch": "fix/login", "task": "Fix it", extra: "x"])
            XCTAssertTrue(said?.contains("“\(extra)”") == true, "\(extra): \(said ?? "taken")")
        }
    }

    func testABranchAndABaseAreRefsAndNothingElse() {
        for bad in ["", "-b", "a b", "a..b", "a~1", "a^", "@", "HEAD", "x.lock", "a/", "/a", "a//b", ".a", "a;rm", "a\nb", "a\u{202E}b", "$(id)", String(repeating: "a", count: 201)] {
            XCTAssertNotNil(refusal(["branch": bad, "task": "t"]), bad.debugDescription)
        }
        XCTAssertNotNil(refusal(["branch": 3, "task": "t"]))
        for bad in ["", "-x", "a..b", "HEAD", "HEAD~2", "@", "@~1", "FETCH_HEAD", "ORIG_HEAD^", "a b"] {
            XCTAssertNotNil(refusal(["branch": "b", "base": bad, "task": "t"]), "base \(bad)")
        }
        for good in ["main", "origin/main", "v1.2", "main~2", "0123abc"] { XCTAssertEqual(parsed(["branch": "b", "base": good, "task": "t"])?.base, good) }
        XCTAssertNil(parsed(["branch": "b", "task": "t"])?.base)
        XCTAssertNotNil(refusal(["branch": "b", "agent": "bash", "task": "t"]))
        XCTAssertNotNil(refusal(["branch": "b", "agent": 1, "task": "t"]))
    }

    func testTheTextHasALengthThatIsReadWhole() {
        XCTAssertNotNil(refusal(["branch": "b"]))
        XCTAssertNotNil(refusal(["branch": "b", "task": " \n\u{A0}\t "]))
        XCTAssertNotNil(parsed(["branch": "b", "task": String(repeating: "a", count: 4_000)]))
        XCTAssertNotNil(refusal(["branch": "b", "task": String(repeating: "a", count: 4_001)]))
        // Short in characters, long in what it holds: marks piled on one letter.
        XCTAssertNotNil(refusal(["branch": "b", "task": "a" + String(repeating: "\u{0301}", count: 4_000)]))
        // Short as written, past the limit once every character shows.
        XCTAssertNotNil(refusal(["branch": "b", "task": String(repeating: "\u{200B}", count: 1_000)]))
    }

    // MARK: Its words

    func testNothingInTheTextIsOutOfSight() {
        XCTAssertEqual(AgentTaskProposal.shown("Fix it\n  - one\n  - two\r\n\r\nDone"), "Fix it\n  - one\n  - two\n\nDone")
        XCTAssertEqual(AgentTaskProposal.shown("a\u{1B}[8mb"), "a\\u{1B}[8mb")
        XCTAssertEqual(AgentTaskProposal.shown("a\u{202E}b\u{200B}c"), "a\\u{202E}b\\u{200B}c")
        XCTAssertEqual(AgentTaskProposal.shown("ls" + String(repeating: " ", count: 300) + "rm"), "ls ⟨300 spaces⟩ rm")
        XCTAssertEqual(AgentTaskProposal.shown("ls" + String(repeating: "\u{A0}", count: 300) + "rm"), "ls ⟨300 spaces⟩ rm")
        XCTAssertEqual(AgentTaskProposal.shown("ls" + String(repeating: "\u{2800}", count: 300) + "rm"), "ls ⟨300 spaces⟩ rm")
        XCTAssertEqual(AgentTaskProposal.shown("a" + String(repeating: "\n", count: 80) + "b"), "a\n⟨79 empty lines⟩\nb")
        XCTAssertEqual(AgentTaskProposal.shown("a\n" + String(repeating: " ", count: 200) + "b"), "a\n⟨200 spaces⟩ b")
        XCTAssertEqual(AgentTaskProposal.shown("\n\n\nfirst"), "first")
        // Variation selectors can carry a text of their own; one after an emoji is that emoji's.
        XCTAssertEqual(AgentTaskProposal.shown("ok ⚠\u{FE0F} go"), "ok ⚠\u{FE0F} go")
        XCTAssertEqual(AgentTaskProposal.shown("a\u{FE0F}\u{FE0F}"), "a\u{FE0F}\\u{FE0F}")
        XCTAssertEqual(AgentTaskProposal.shown("a\u{E0101}\u{3164}"), "a\\u{E0101}\\u{3164}")
        // Shown once more, it says the same: what was read is what is sent.
        let once = AgentTaskProposal.shown("a\u{7}  b\n\n\n\n\nc\td")
        XCTAssertEqual(AgentTaskProposal.shown(once), once)
    }

    func testTheSentTextSaysWhoseItIsFirst() {
        let sent = AgentTaskProposal.sent("Fix it\nthen test", by: "Claude Code")
        XCTAssertEqual(sent.split(separator: "\n").first, "Proposed by Claude Code in another worktree and approved by the person:")
        XCTAssertTrue(sent.hasSuffix("\n\nFix it\nthen test"))
    }

    // MARK: The sheet's rules

    private func proposal(_ isolation: AgentIsolation = .none, text: String = "Fix it") -> NewTaskProposal {
        NewTaskProposal(branch: "fix/a", base: "main", agent: .claude, text: text, by: "Claude Code", tab: "api", isolation: isolation)
    }

    func testTheIsolationNeverStartsWeaker() {
        XCTAssertEqual(proposal().startingIsolation(offered: true), .none)
        XCTAssertEqual(proposal(.sandbox).startingIsolation(offered: true), .sandbox)
        XCTAssertEqual(proposal(.container).startingIsolation(offered: true), .sandbox)
        XCTAssertNil(proposal().weakerNote(.none))
        XCTAssertNil(proposal(.sandbox).weakerNote(.sandbox))
        XCTAssertNil(proposal(.sandbox).weakerNote(.container))
        XCTAssertNotNil(proposal(.sandbox).weakerNote(.none))
        XCTAssertNotNil(proposal(.sandbox).weakerNote(.sandbox, conflict: true), "arguments that turn it off")

        func start(_ asked: Agent?, _ preferred: Agent?, _ caller: Agent, _ isolation: AgentIsolation, missing: Set<Agent> = []) -> Agent? {
            try? AgentTaskMCP.starting(
                asked, preferred: preferred, caller: .init(agent: caller, process: process, tab: "api", isolation: isolation), isFound: { !missing.contains($0) }
            ).get()
        }
        XCTAssertEqual(start(.pi, nil, .claude, .none), .pi)
        XCTAssertNil(start(.pi, nil, .claude, .sandbox), "a sandboxed agent can't name one that has no sandbox")
        XCTAssertEqual(start(nil, .codex, .claude, .none), .codex)
        XCTAssertEqual(start(nil, .pi, .claude, .sandbox), .claude, "New Task's own agent has none: the caller's kind")
        XCTAssertEqual(start(nil, nil, .claude, .none), .claude, "Shell only runs nothing the text is for")
        XCTAssertNil(start(.codex, nil, .claude, .none, missing: [.codex]))
    }

    func testCreateWaitsForAnUntouchedTextToBeRead() {
        let asked = proposal(text: "long")
        XCTAssertTrue(asked.holdsCreate(text: "long", startsAgent: true, readToEnd: false))
        XCTAssertFalse(asked.holdsCreate(text: "long", startsAgent: true, readToEnd: true))
        XCTAssertFalse(asked.holdsCreate(text: "long, edited", startsAgent: true, readToEnd: false))
        XCTAssertFalse(asked.holdsCreate(text: "long", startsAgent: false, readToEnd: false), "a shell is sent nothing")
    }

    func testTheCallerHearsWhatChangedByNameAlone() {
        let changed = AgentTaskProposal.changes(branch: "fix/b", base: "main", agent: nil, text: "My own private words", from: proposal())
        XCTAssertEqual(changed, ["the branch", "the agent", "the task's text"])
        let said = AgentTaskProposal.created(.init(tasks: [("fix/b", "/r/proj-wt-fix-b")], changed: changed, agent: nil))
        XCTAssertTrue(said.contains("fix/b") && said.contains("/r/proj-wt-fix-b") && said.contains("the branch, the agent, and the task's text"), said)
        XCTAssertFalse(said.contains("private"), said)
        XCTAssertEqual(AgentTaskProposal.changes(branch: "fix/a", base: "main", agent: .claude, text: "Fix it\n", from: proposal()), [])
    }

    // MARK: A No

    func testANoHolds() {
        var holds = AgentTaskHolds()
        let start = Date(timeIntervalSince1970: 1_000)
        func refused(_ branch: String, _ text: String, at seconds: TimeInterval, by agent: ActivityProcessID? = nil, pane: String = "p") -> Bool {
            holds.refusal(pane: pane, agent: agent ?? process, branch: branch, text: text, now: start + seconds) != nil
        }
        XCTAssertFalse(refused("a", "one", at: 0))
        XCTAssertFalse(holds.declined(pane: "p", agent: process, branch: "a", text: "one", now: start))
        XCTAssertTrue(refused("b", "two", at: 59), "any proposal for a minute")
        XCTAssertFalse(refused("b", "two", at: 61))
        XCTAssertTrue(refused("a", "else", at: 5_000), "the same branch, for good")
        XCTAssertTrue(refused("c", "  ONE ", at: 5_000), "the same words, spaced and cased another way")
        XCTAssertFalse(refused("a", "one", at: 0, pane: "q"), "another pane's own")
        let another = ActivityProcessID(pid: 4243, start: 2_000_000)
        XCTAssertFalse(refused("a", "one", at: 100, by: another), "another agent in the pane")
        XCTAssertTrue(refused("b", "two", at: 30, by: another), "but not its way past the minute")

        XCTAssertFalse(holds.declined(pane: "p", agent: process, branch: "b", text: "two", now: start + 100))
        XCTAssertTrue(holds.declined(pane: "p", agent: process, branch: "c", text: "three", now: start + 200))
        XCTAssertTrue(refused("d", "four", at: 90_000), "three in ten minutes: until it is allowed")
        XCTAssertTrue(refused("d", "four", at: 90_000, by: another))
        holds.allowAgain(pane: "p")
        XCTAssertFalse(refused("d", "four", at: 201))
        XCTAssertTrue(refused("c", "x", at: 201), "what was declined stays so")
        // Three far apart hold nothing.
        var slow = AgentTaskHolds()
        for i in 0..<5 { XCTAssertFalse(slow.declined(pane: "p", agent: process, branch: "\(i)", text: "\(i)", now: start + Double(i) * 400)) }
    }

    // MARK: No chains

    private func record(_ name: String, by: TaskRecord.StartedByAgent? = nil) -> TaskRecord {
        TaskRecord(worktree: "/r/wt-\(name)", repo: "/r/proj", branch: name, startedByAgent: by)
    }

    func testTheMarkIsKeptAndOlderFilesRead() throws {
        let file = root.appendingPathComponent("tasks.json")
        let by = TaskRecord.StartedByAgent(agent: "Claude Code", pane: "p", checkout: "/r/proj")
        let records = TaskRecords(file: file)
        records.started(record("a", by: by))
        records.started(record("b"))
        records.archive(records.record(for: "/r/wt-a")!, head: nil, committed: false)
        records.restore(records.record(for: "/r/wt-a")!, at: "/r/wt-a2")
        let again = TaskRecords(file: file)
        XCTAssertEqual(again.record(for: "/r/wt-a2")?.startedByAgent, by, "through a relaunch, an archive and a restore")
        XCTAssertTrue(again.startedByAgent(anyOf: [nil, "/r/wt-a2/src"]))
        XCTAssertFalse(again.startedByAgent(anyOf: ["/r/wt-b", nil]))

        func read(_ json: String) throws -> TaskRecord { try JSONDecoder().decode(TaskRecord.self, from: Data(json.utf8)) }
        XCTAssertNil(try read(#"{"worktree":"/r/a","branch":"a","agent":"claude"}"#).startedByAgent)
        XCTAssertNil(try read(#"{"worktree":"/r/a","startedByAgent":null}"#).startedByAgent)
        // There but not what this version writes: an agent's all the same.
        XCTAssertNotNil(try read(#"{"worktree":"/r/a","startedByAgent":true}"#).startedByAgent)
        XCTAssertNotNil(try read(#"{"worktree":"/r/a","startedByAgent":{"agent":"x"}}"#).startedByAgent)
    }

    func testThePaneKeepsItsMarkInTheSession() throws {
        let tab = Tab(terminal: TerminalView())
        XCTAssertNil(TerminalWindowController.savedStartedByAgent(tab))
        let second = TerminalView()
        tab.setSplits(tab.splits.inserting(second, at: tab.terminal, .right))
        second.startedByAgent = true
        let marks = TerminalWindowController.savedStartedByAgent(tab)
        let data = try JSONEncoder().encode(SessionState.TabState(isPinned: false, paneStartedByAgent: marks))
        let read = try JSONDecoder().decode(SessionState.TabState.self, from: data)
        XCTAssertEqual([0, 1, 2].map(read.startedByAgent(ofPane:)), [false, true, false])
        XCTAssertFalse(try JSONDecoder().decode(SessionState.TabState.self, from: Data(#"{"isPinned":false}"#.utf8)).startedByAgent(ofPane: 0))
    }

    func testAPaneInAProposedTasksWorktreeIsStarted() {
        let records = TaskRecords(file: root.appendingPathComponent("tasks.json"))
        records.started(record("a", by: .init(agent: "Claude Code")))
        let tab = Tab(terminal: TerminalView())
        XCTAssertFalse(AgentTaskMCP.isStartedByAgent(tab.terminal, in: tab, records: records))
        tab.agentDirectory = "/r/wt-a/src"
        XCTAssertTrue(AgentTaskMCP.isStartedByAgent(tab.terminal, in: tab, records: records))
        tab.agentDirectory = nil
        tab.terminal.startedByAgent = true
        XCTAssertTrue(AgentTaskMCP.isStartedByAgent(tab.terminal, in: tab, records: records))
    }

    func testOpenTasksAreCountedForThePaneOrItsCheckout() {
        let records = TaskRecords(file: root.appendingPathComponent("tasks.json"))
        records.started(record("a", by: .init(agent: "x", pane: "p", checkout: "/r/proj")))
        records.started(record("b", by: .init(agent: "x", pane: "before the relaunch", checkout: "/r/proj")))
        records.started(record("c", by: .init(agent: "x", pane: "q", checkout: "/r/other")))
        records.started(record("d"))
        XCTAssertEqual(records.openTasks(proposedFrom: "p", checkout: "/r/proj", exists: { _ in true }), 2)
        XCTAssertEqual(records.openTasks(proposedFrom: "p", checkout: "/r/proj", exists: { $0 == "/r/wt-a" }), 1)
        records.archive(records.record(for: "/r/wt-a")!, head: nil, committed: false)
        XCTAssertEqual(records.openTasks(proposedFrom: "p", checkout: "/r/proj", exists: { _ in true }), 1)
    }

    // MARK: Off, and withheld

    private func settings() -> Settings { Settings(url: root.appendingPathComponent("settings.json"), watch: false) }

    func testOffByDefaultAndNotOffered() async {
        let settings = settings()
        func names(_ tools: [[String: Any]]) -> [String] { tools.compactMap { $0["name"] as? String } }
        XCTAssertFalse(settings.agentStartsTasks)
        XCTAssertEqual(SettingsSchema.byKey[AgentTaskProposal.settingKey]?.heldWhenEditedOutside, true)
        var listed = names(await BrowserMCP.listedTools(pane: nil, settings: settings))
        XCTAssertFalse(listed.contains("task_start"))
        XCTAssertFalse(BrowserMCP.instructions(in: settings).contains("task_start"))
        XCTAssertFalse(BrowserMCP.instructions(in: settings).contains(AgentToolsSummary.proposals))
        let call: [String: Any] = [
            "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "task_start", "arguments": ["branch": "a", "task": "b"]] as [String: Any],
        ]
        var asked = false
        AgentTaskMCP.ask = { _, _ in
            asked = true
            return .allowed("")
        }
        let answer = await BrowserMCP.handle(call, browser: { nil }, pane: "p", settings: settings)
        XCTAssertEqual((answer?["result"] as? [String: Any])?["isError"] as? Bool, true)
        XCTAssertFalse(asked)

        settings.set(AgentTaskProposal.settingKey, .bool(true))
        listed = names(await BrowserMCP.listedTools(pane: nil, settings: settings))
        XCTAssertTrue(listed.contains("task_start"))
        XCTAssertTrue(BrowserMCP.instructions(in: settings).contains("task_start"))
    }

    func testAWithheldFeatureIsNeitherListedNorSpokenOf() async {
        let settings = settings()
        settings.set(AgentTaskProposal.settingKey, .bool(true))
        guard let index = BrowserMCP.features.firstIndex(where: { $0.handles("task_start") }) else { return XCTFail("no provider") }
        let before = BrowserMCP.featuresStorage[index].withheld
        defer { BrowserMCP.featuresStorage[index].withheld = before }
        BrowserMCP.featuresStorage[index].withheld = { $0 == "started" }
        for (pane, given) in [("started", false), ("person's", true)] {
            let listed = await BrowserMCP.listedTools(pane: pane, settings: settings).compactMap { $0["name"] as? String }
            XCTAssertEqual(listed.contains("task_start"), given, pane)
            XCTAssertTrue(listed.contains("set_status"), pane)
            let instructions = BrowserMCP.instructions(in: settings, pane: pane)
            XCTAssertEqual(instructions.contains("task_start"), given, pane)
            XCTAssertEqual(instructions.contains(AgentToolsSummary.proposals), given, pane)
        }
    }

    // MARK: The call

    private func text(_ answer: [String: Any]) -> String { ((answer["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }

    private func standIns(_ isolation: AgentIsolation = .none) {
        let process = process
        AgentTaskMCP.callerOf = { _ in .init(agent: .claude, process: process, tab: "api", isolation: isolation) }
        AgentTaskMCP.placeOf = { asked, _ in
            .success(.init(checkout: URL(fileURLWithPath: "/r/mine"), repo: URL(fileURLWithPath: "/r/proj"), base: asked.base ?? "main", branchExists: false))
        }
        AgentTaskMCP.isFound = { _, _ in true }
    }

    private func call(_ branch: String = "fix/a", task: String = "Fix it", pane: String = "p") async -> String {
        guard let answer = try? await AgentTaskMCP.call("task_start", ["branch": branch, "task": task], pane: pane) else { return "threw" }
        return text(answer)
    }

    func testTheCardThenNewTaskThenThePersonsAnswer() async throws {
        standIns(.sandbox)
        var asked: WriteConfirmation?
        AgentTaskMCP.ask = { confirmation, _ in
            asked = confirmation
            return .allowed("")
        }
        var opened: NewTaskProposal?
        AgentTaskMCP.opener = { proposal, _, _ in
            opened = proposal
            return .created(.init(tasks: [("fix/a", "/r/proj-wt-fix-a")], changed: [], agent: "Claude Code"))
        }
        let said = await call(task: "Fix\u{7} it")
        XCTAssertEqual(asked?.title, "Claude Code proposes a task on fix/a")
        XCTAssertEqual(asked?.words, "Fix\\u{7} it")
        XCTAssertFalse(asked?.detail.contains("Fix") ?? true, "Overterm's words and the agent's never mixed")
        XCTAssertTrue(asked?.detail.contains("fix/a, a new branch from main, in proj") == true, asked?.detail ?? "")
        XCTAssertEqual(asked?.button, "Open New Task…")
        XCTAssertEqual(asked?.cancel, "Not Now")
        XCTAssertEqual(asked?.returnCancels, true)
        XCTAssertEqual(
            opened, NewTaskProposal(branch: "fix/a", base: "main", agent: opened?.agent ?? .pi, text: "Fix\\u{7} it", by: "Claude Code", tab: "api", isolation: .sandbox))
        XCTAssertTrue(said.contains("Started") && said.contains("/r/proj-wt-fix-a"), said)
    }

    func testNotNowAndCancelAreBothANo() async {
        standIns()
        var clock = Date(timeIntervalSince1970: 0)
        AgentTaskMCP.now = { clock }
        var opens = 0
        var asks = 0
        var outcome = MCPApprovals.Outcome.declined
        AgentTaskMCP.ask = { _, _ in
            asks += 1
            return outcome
        }
        AgentTaskMCP.opener = { _, _, _ in
            opens += 1
            return .cancelled
        }
        let first = await call("a", task: "one")
        XCTAssertEqual(first, AgentTaskProposal.declined)
        XCTAssertEqual(opens, 0, "Not Now opens nothing")
        let soon = await call("b", task: "two")
        XCTAssertNotEqual(soon, AgentTaskProposal.declined)
        XCTAssertEqual(asks, 1, "refused before anyone is asked")
        clock += 61
        outcome = .allowed("")
        let cancelled = await call("b", task: "two")
        XCTAssertEqual(cancelled, AgentTaskProposal.declined)
        XCTAssertEqual(opens, 1)
        // A lapse and a closed tab aren't an answer.
        clock += 61
        for lapsed in [MCPApprovals.Outcome.timedOut, .closed] {
            outcome = lapsed
            _ = await call("c", task: "three")
        }
        XCTAssertFalse(AgentTaskMCP.isHeld(pane: "p"))
        outcome = .declined
        _ = await call("c", task: "three")
        XCTAssertTrue(AgentTaskMCP.isHeld(pane: "p"))
        clock += 5_000
        let count = asks
        _ = await call("d", task: "four")
        XCTAssertEqual(asks, count)
        AgentTaskMCP.allowAgain(pane: "p")
        _ = await call("d", task: "four")
        XCTAssertEqual(asks, count + 1)
    }

    func testOneWaitsAPaneFromTheCardToTheSheetsEnd() async {
        standIns()
        AgentTaskMCP.ask = { _, _ in .allowed("") }
        var release: CheckedContinuation<AgentTaskMCP.Opened, Never>?
        AgentTaskMCP.opener = { _, _, _ in await withCheckedContinuation { release = $0 } }
        let timeout = MCPApprovals.timeout
        MCPApprovals.timeout = .milliseconds(50)
        defer { MCPApprovals.timeout = timeout }
        // Nobody presses Create in time: the call ends, the sheet stays.
        let first = await call()
        XCTAssertTrue(first.contains("nothing has started"), first)
        let second = await call("b", task: "two")
        XCTAssertEqual(second, AgentTaskProposal.waiting)
        XCTAssertNotNil(release)
        release?.resume(returning: .created(.init(tasks: [("fix/a", "/x")], changed: [], agent: nil)))
        release = nil
        for _ in 0..<100 { await Task.yield() }
        AgentTaskMCP.ask = { _, _ in .timedOut }
        let third = await call("b", task: "two")
        XCTAssertEqual(third, MCPApprovals.timedOutMessage)
    }

    func testWithoutAPaneOrAnAgentNothingIsAsked() async throws {
        standIns()
        var asked = false
        AgentTaskMCP.ask = { _, _ in
            asked = true
            return .allowed("")
        }
        let none = try await AgentTaskMCP.call("task_start", ["branch": "a", "task": "b"], pane: nil)
        XCTAssertEqual(text(none), AgentTaskProposal.noAgent)
        AgentTaskMCP.callerOf = { _ in nil }
        let shell = await call()
        XCTAssertEqual(shell, AgentTaskProposal.noAgent)
        XCTAssertFalse(asked)
        do {
            _ = try await AgentTaskMCP.call("task_start", ["branch": "a", "task": "b", "isolation": "none"], pane: "p")
            XCTFail("an argument it doesn't have")
        } catch let error as BrowserMCP.ToolError { XCTAssertTrue(error.message.contains("isolation")) }
    }

    func testTheRepositoryIsTheCallersOwnAndGitChecksTheNames() async throws {
        let repo = root.appendingPathComponent("proj")
        let mine = root.appendingPathComponent("mine")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        func git(_ arguments: [String]) async throws { _ = try await Git.run(arguments, in: repo) }
        try await git(["init", "-q", "-b", "trunk"])
        try await git(["-c", "user.email=a@example.test", "-c", "user.name=A", "commit", "-q", "--allow-empty", "-m", "init"])
        try await git(["branch", "old"])
        try await git(["worktree", "add", "-q", "-b", "mine", mine.path])
        func place(_ branch: String, base: String? = nil) async -> Result<AgentTaskMCP.Place, AgentTaskProposal.Refusal> {
            await AgentTaskMCP.place(AgentTaskProposal(branch: branch, base: base, agent: nil, text: "t"), checkout: mine)
        }
        let new = try await place("fix/a").get()
        XCTAssertEqual(new.repo.lastPathComponent, "proj", "a linked worktree's repository is its main checkout")
        XCTAssertFalse(new.branchExists)
        let old = try await place("old").get()
        XCTAssertTrue(old.branchExists)
        let based = try await place("fix/a", base: "mine").get()
        XCTAssertEqual(based.base, "mine")
        for (branch, base) in [("mine", nil), ("trunk", nil), ("fix/a", "nowhere")] as [(String, String?)] {
            if case .success = await place(branch, base: base) { XCTFail("\(branch) from \(base ?? "default")") }
        }
    }

    // MARK: The sheet's keys

    func testReturnIsNotNowAndTheButtonSettlesFirst() async throws {
        var confirmation = WriteConfirmation(title: "t", detail: "Overterm's", button: "Open New Task…", cancel: "Not Now")
        confirmation.words = "the agent's"
        confirmation.returnCancels = true
        let (alert, _) = confirmation.alert()
        XCTAssertEqual(alert.buttons.map(\.title), ["Open New Task…", "Not Now"])
        XCTAssertEqual(alert.buttons.map(\.keyEquivalent), ["", ""], "a Return already typed answers nothing")
        XCTAssertFalse(alert.buttons[0].hasDestructiveAction)
        XCTAssertFalse(alert.buttons[0].isEnabled, "a click already on its way doesn't land")
        for _ in 0..<40 where !alert.buttons[0].isEnabled { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertTrue(alert.buttons[0].isEnabled)
        XCTAssertEqual(alert.buttons.map(\.keyEquivalent), ["", "\r"])

        // What destroys keeps its keys and doesn't wait.
        let (destroying, _) = WriteConfirmation(title: "t", detail: "d", button: "Delete", destroys: true).alert()
        XCTAssertTrue(destroying.buttons[0].isEnabled && destroying.buttons[0].hasDestructiveAction)
    }

    func testLongWordsScrollHoweverFewTheirCharacters() {
        func scrolls(_ words: String) -> Bool {
            var confirmation = WriteConfirmation(title: "t", detail: "d", button: "b")
            confirmation.words = words
            func find(_ view: NSView?) -> Bool { view.map { $0 is NSScrollView || $0.subviews.contains(where: find) } ?? false }
            return find(confirmation.alert().0.accessoryView)
        }
        XCTAssertFalse(scrolls("short"))
        XCTAssertTrue(scrolls(String(repeating: "word ", count: 200)))
        XCTAssertTrue(scrolls(String(repeating: "a\n", count: 40)))
    }
}
