import AppKit

/// A second agent, proposed by the first (`task_start`): a branch and what
/// to do on it, on a card that opens New Task filled in, where the person
/// presses Create. Off until `agents.startTasks` is turned on. It starts
/// nothing and hands the caller nothing but the branch, the folder and the
/// person's answer: no way to read, type into or stop the other agent.
///
/// Who asks is the pane's token, never an argument. An agent started this
/// way is given no `task_start` (`isStartedByAgent`), so there are no
/// chains; one proposal waits a pane, and a No holds (`AgentTaskHolds`).
@MainActor
package enum AgentTaskMCP {
    package static let names = [AgentTaskProposal.toolName]

    package static let instructions =
        "A second agent (Overterm): when part of the work is a task of its own, task_start proposes it — a branch and what the agent there should do — on a card for the person, who opens New Task filled in, changes what they like and presses Create. It starts nothing by itself and gives you no way to reach that agent. Propose only what the person asked for or plainly wants done separately, one at a time; after a No, go on without it."

    package static let tools: [[String: Any]] = [
        [
            "name": AgentTaskProposal.toolName,
            "description":
                "Proposes a second agent on its own worktree and branch of your repository. A card shows the person your text; Open New Task… fills in Overterm's New Task sheet, and only their Create starts it. Waits until they create it or say no (up to 10 minutes on the card, and 10 in the sheet), then returns the branch, the worktree's folder and what they changed. You can't choose its permissions, arguments, setup or isolation, and can't reach that agent afterwards. One proposal at a time; a declined one isn't asked again.",
            "inputSchema": [
                "type": "object",
                "properties": [
                    "branch": ["type": "string", "description": "The task's branch: a new name, or an existing branch to check out as it is."],
                    "task": [
                        "type": "string", "maxLength": AgentTaskProposal.maxText,
                        "description": "What that agent should do, complete in itself: it knows nothing of your conversation. The person reads all of it.",
                    ] as [String: Any],
                    "base": [
                        "type": "string", "description": "Where a new branch starts: a branch, tag or commit by name, not HEAD. Default: New Task's own.",
                    ],
                    "agent": [
                        "type": "string", "enum": Agent.allCases.map(\.rawValue), "description": "Which agent. Default: the person's own choice for New Task.",
                    ] as [String: Any],
                ] as [String: Any],
                "required": ["branch", "task"],
            ] as [String: Any],
        ]
    ]

    /// Sets the provider, after the others the shell has (`OvertermFeatures.install`).
    package nonisolated static func install() {
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { names.contains($0) }, enabled: { $0.agentStartsTasks }, unavailable: AgentTaskProposal.unavailable,
                tools: { tools }, instructions: { _ in instructions },
                call: { name, arguments, context in try await call(name, arguments, pane: context.pane) },
                said: { AgentText.scrub($0.localizedDescription) },
                withheld: { pane in pane.map(isStartedByAgent) ?? false }, feature: AgentToolsSummary.proposals))
    }

    // MARK: What a call needs of the app — a test's stand-ins

    /// The pane, as it is when the call comes.
    package struct Caller {
        package var agent: Agent
        package var process: ActivityProcessID
        /// Its tab's title, on one line with every character visible.
        package var tab: String
        package var isolation: AgentIsolation

        package init(agent: Agent, process: ActivityProcessID, tab: String, isolation: AgentIsolation) {
            self.agent = agent
            self.process = process
            self.tab = tab
            self.isolation = isolation
        }
    }

    /// Where the task would be made.
    package struct Place: Equatable {
        /// The checkout the caller works in, and its repository's main one.
        package var checkout: URL
        package var repo: URL
        package var base: String
        package var branchExists: Bool

        package init(checkout: URL, repo: URL, base: String, branchExists: Bool) {
            self.checkout = checkout
            self.repo = repo
            self.base = base
            self.branchExists = branchExists
        }
    }

    package enum Opened: Equatable, Sendable {
        case created(AgentTaskProposal.Made)
        case cancelled
        /// It couldn't be opened, and why.
        case refused(String)
    }

    package static var callerOf: (String) async -> Caller? = { await caller(pane: $0) }
    package static var placeOf: (AgentTaskProposal, String) async -> Result<Place, AgentTaskProposal.Refusal> = { await place($0, pane: $1) }
    package static var ask: (WriteConfirmation, String) async -> MCPApprovals.Outcome = { confirmation, pane in
        await MCPApprovals.shared.request(confirmation, pane: pane, proposesTask: true)
    }
    package static var opener: (NewTaskProposal, Place, String) async -> Opened = { await open($0, place: $1, pane: $2) }
    package static var isFound: (Agent, String) -> Bool = { agent, pane in
        TerminalWindowController.locate(pane: pane)?.0.findAgent(agent).isNotFound != true
    }
    package static var now: () -> Date = Date.init

    /// Every stand-in put back, nothing held or waiting (the tests).
    package static func reset() {
        callerOf = { await caller(pane: $0) }
        placeOf = { await place($0, pane: $1) }
        ask = { confirmation, pane in await MCPApprovals.shared.request(confirmation, pane: pane, proposesTask: true) }
        opener = { await open($0, place: $1, pane: $2) }
        isFound = { agent, pane in TerminalWindowController.locate(pane: pane)?.0.findAgent(agent).isNotFound != true }
        now = Date.init
        holds = AgentTaskHolds()
        waiting = []
    }

    private static var holds = AgentTaskHolds()
    /// The panes with a proposal on a card or in New Task: from the call to
    /// the sheet's end, which may be after the call was answered.
    private static var waiting: Set<String> = []

    // MARK: The call

    package static func call(_ name: String, _ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard names.contains(name) else { throw BrowserMCP.ToolError(message: "Unknown tool: \(name).") }
        let asked: AgentTaskProposal
        switch AgentTaskProposal.parse(arguments) {
        case .success(let parsed): asked = parsed
        case .failure(let refusal): throw BrowserMCP.ToolError(message: refusal.message)
        }
        guard let pane else { return BrowserMCP.errorResult(AgentTaskProposal.noAgent) }
        guard !isStartedByAgent(pane) else { return BrowserMCP.errorResult(AgentTaskProposal.noChains) }
        // Held from here, before anything is awaited: two calls at once can't both ask.
        guard waiting.insert(pane).inserted else { return BrowserMCP.errorResult(AgentTaskProposal.waiting) }
        var inSheet = false
        defer { if !inSheet { waiting.remove(pane) } }

        guard let caller = await callerOf(pane) else { return BrowserMCP.errorResult(AgentTaskProposal.noAgent) }
        if let held = holds.refusal(pane: pane, agent: caller.process, branch: asked.branch, text: asked.text, now: now()) {
            return BrowserMCP.errorResult(held)
        }
        let place: Place
        switch await placeOf(asked, pane) {
        case .success(let found): place = found
        case .failure(let refusal): return BrowserMCP.errorResult(refusal.message)
        }
        // The folder the pane works in was read again: it may be a proposed task's now.
        guard !isStartedByAgent(pane), !TaskRecords.shared.startedByAgent(anyOf: [place.checkout.path]) else {
            return BrowserMCP.errorResult(AgentTaskProposal.noChains)
        }
        guard TaskRecords.shared.openTasks(proposedFrom: pane, checkout: TaskRecord.key(place.checkout)) < AgentTaskProposal.maxOpen else {
            return BrowserMCP.errorResult(AgentTaskProposal.tooManyOpen)
        }
        let agent: Agent
        switch starting(asked.agent, preferred: Settings.shared.defaultTaskAgent, caller: caller, isFound: { isFound($0, pane) }) {
        case .success(let picked): agent = picked
        case .failure(let refusal): return BrowserMCP.errorResult(refusal.message)
        }

        let by = caller.agent.productName
        var confirmation = WriteConfirmation(
            title: AgentTaskProposal.title(by: by, branch: asked.branch),
            detail: AgentTaskProposal.detail(
                branch: asked.branch, from: place.branchExists ? nil : place.base, repository: place.repo.lastPathComponent, starts: agent.productName),
            button: AgentTaskProposal.button, cancel: AgentTaskProposal.notNow)
        confirmation.words = asked.text
        confirmation.returnCancels = true
        switch await ask(confirmation, pane) {
        case .allowed: break
        case .declined:
            declined(asked, by: caller, pane: pane)
            return BrowserMCP.textResult(AgentTaskProposal.declined)
        case .timedOut: return BrowserMCP.errorResult(MCPApprovals.timedOutMessage)
        case .closed: return BrowserMCP.errorResult(MCPApprovals.closedMessage)
        }

        let proposal = NewTaskProposal(
            branch: asked.branch, base: place.base, agent: agent, text: asked.text, by: by, tab: caller.tab, isolation: caller.isolation)
        inSheet = true
        let sheet = Task { @MainActor in
            let opened = await opener(proposal, place, pane)
            waiting.remove(pane)
            if opened == .cancelled { declined(asked, by: caller, pane: pane) }
            return opened
        }
        switch await answer(of: sheet, within: MCPApprovals.timeout) {
        case .created(let made): return BrowserMCP.textResult(AgentTaskProposal.created(made))
        case .cancelled: return BrowserMCP.textResult(AgentTaskProposal.declined)
        case .refused(let why): return BrowserMCP.errorResult(why)
        case nil: return BrowserMCP.textResult(AgentTaskProposal.stillOpen(MCPApprovals.timeoutWords))
        }
    }

    /// Which agent the task starts with: the one asked for, else New Task's
    /// own, else the caller's kind — never one that can't be kept in as the
    /// caller is, nor one that isn't there. Pure over `isFound`.
    package static func starting(_ asked: Agent?, preferred: Agent?, caller: Caller, isFound: (Agent) -> Bool) -> Result<Agent, AgentTaskProposal.Refusal> {
        func fits(_ agent: Agent) -> Bool { caller.isolation == .none || AgentSandbox.offered(agent) }
        if let asked {
            guard fits(asked) else {
                return .failure(.init("You run in a sandbox and \(asked.productName) has none: a task you propose starts with an agent that takes one."))
            }
            guard isFound(asked) else { return .failure(.init("\(asked.productName) isn't on the person's PATH.")) }
            return .success(asked)
        }
        for agent in [preferred, caller.agent].compactMap({ $0 }) where fits(agent) && isFound(agent) { return .success(agent) }
        return .failure(.init("No agent was found that the task could start with."))
    }

    /// `sheet`'s answer, nil when it took longer than `timeout` — it stays open.
    private static func answer(of sheet: Task<Opened, Never>, within timeout: Duration) async -> Opened? {
        let once = Once()
        return await withCheckedContinuation { continuation in
            once.continuation = continuation
            Task { @MainActor in once.resume(await sheet.value) }
            Task { @MainActor in
                try? await Task.sleep(for: timeout)
                once.resume(nil)
            }
        }
    }

    @MainActor private final class Once {
        var continuation: CheckedContinuation<Opened?, Never>?
        func resume(_ value: Opened?) {
            continuation?.resume(returning: value)
            continuation = nil
        }
    }

    // MARK: A No

    private static func declined(_ asked: AgentTaskProposal, by caller: Caller, pane: String) {
        let held = holds.declined(pane: pane, agent: caller.process, branch: asked.branch, text: asked.text, now: now())
        if held { showHeld(true, pane: pane) }
    }

    /// The header's Allow Again.
    package static func allowAgain(pane: String) {
        holds.allowAgain(pane: pane)
        showHeld(false, pane: pane)
    }

    package static func isHeld(pane: String) -> Bool { holds.isHeld(pane: pane) }

    /// The pane closed.
    package static func forget(pane: String) { holds.forget(pane: pane) }

    private static func showHeld(_ held: Bool, pane: String) {
        guard let (controller, tab) = TerminalWindowController.locate(pane: pane) else { return }
        controller.blocks(of: tab.terminals.first { $0.processTag == pane }).taskProposalsHeld = held
    }

    // MARK: The pane

    /// Whether `pane`'s agent was started by a proposal: the pane's own
    /// mark, or a folder of its in the worktree of a task that was one —
    /// a tab opened there later, or after a relaunch.
    package static func isStartedByAgent(_ pane: String) -> Bool {
        guard let (_, tab) = TerminalWindowController.locate(pane: pane), let terminal = tab.terminals.first(where: { $0.processTag == pane }) else { return false }
        return isStartedByAgent(terminal, in: tab, records: .shared)
    }

    package static func isStartedByAgent(_ pane: TerminalView, in tab: Tab, records: TaskRecords) -> Bool {
        pane.startedByAgent
            || records.startedByAgent(anyOf: [pane.workingDirectory, tab.workingDirectory, tab.agentDirectory, tab.checkoutSource?.root.path])
    }

    private static func caller(pane: String) async -> Caller? {
        guard let (_, tab) = TerminalWindowController.locate(pane: pane), let terminal = tab.terminals.first(where: { $0.processTag == pane }),
            let running = await PaneAgent.read([(id: tab.id, tags: [pane])], folders: false)[tab.id]
        else { return nil }
        let title = VisibleText.displayed(String(tab.title.map { $0.isNewline || $0 == "\t" ? " " : $0 }))
        return Caller(agent: running.kind, process: running.identity, tab: title, isolation: terminal.sandbox.isolation ?? .none)
    }

    /// The caller's repository and the branch and base in it, asked of git.
    private static func place(_ asked: AgentTaskProposal, pane: String) async -> Result<Place, AgentTaskProposal.Refusal> {
        guard let checkout = await TerminalWindowController.paneCheckout(pane) else { return .failure(.init("Your pane works in no checkout Overterm knows.")) }
        return await place(asked, checkout: checkout)
    }

    package static func place(_ asked: AgentTaskProposal, checkout: URL) async -> Result<Place, AgentTaskProposal.Refusal> {
        let listed = (try? await Git.run(["worktree", "list", "--porcelain"], in: checkout, timeout: 10)).map(Worktree.parse(porcelain:)) ?? []
        guard let main = listed.first(where: \.isMain) else { return .failure(.init("Your checkout's repository couldn't be read.")) }
        let repo = main.path
        guard (try? await Git.run(["check-ref-format", "--branch", asked.branch], in: repo, timeout: 10)) != nil else {
            return .failure(.init("Git doesn't take \(asked.branch) as a branch name."))
        }
        if let taken = listed.first(where: { $0.branch == asked.branch }) {
            return .failure(.init("\(asked.branch) is already checked out in \(taken.path.path): name a new branch."))
        }
        let folder = TaskCreator.worktreePath(repo: repo, branch: asked.branch, location: Settings.shared.worktreeLocation)
        guard !FileManager.default.fileExists(atPath: folder.path) else {
            return .failure(.init("\(folder.path) already exists, where \(asked.branch)'s worktree would go: name another branch."))
        }
        let exists = (try? await Git.run(["rev-parse", "--verify", "--quiet", "refs/heads/\(asked.branch)"], in: repo, timeout: 10)) != nil
        if let base = asked.base, !(await TaskFields.resolves(base, in: repo)) {
            return .failure(.init("No branch, tag or commit is called \(base) in your repository."))
        }
        return .success(Place(checkout: checkout, repo: repo, base: asked.base ?? TerminalWindowController.newTaskBase(main: main), branchExists: exists))
    }

    // MARK: New Task

    /// New Task filled in, in the caller's window with its tab selected;
    /// answered once the sheet is gone.
    private static func open(_ proposal: NewTaskProposal, place: Place, pane: String) async -> Opened {
        // Read again at the press: the card may have waited ten minutes.
        guard Settings.shared.agentStartsTasks else { return .refused("Proposing tasks was turned off in Overterm before the person opened it: nothing was started.") }
        let checkout = await TerminalWindowController.paneCheckout(pane)
        guard let (controller, tab) = TerminalWindowController.locate(pane: pane), controller.window != nil else {
            return .refused("Your pane closed before the person opened it: nothing was started.")
        }
        // The card named one repository: never another the pane moved to since.
        guard checkout?.standardizedFileURL.path == place.checkout.standardizedFileURL.path else {
            return .refused("Your pane moved to another checkout while the card waited: nothing was opened. Ask again from there.")
        }
        controller.window?.makeKeyAndOrderFront(nil)
        controller.store.select(tab)
        let startedBy = TaskRecord.StartedByAgent(agent: proposal.by, pane: pane, checkout: TaskRecord.key(place.checkout))
        return await withCheckedContinuation { continuation in
            var opened = Opened.cancelled
            controller.presentNewTask(
                repo: place.repo, base: proposal.base, proposal: proposal, startedBy: startedBy,
                made: { request in opened = .created(made(request, from: proposal, repo: place.repo)) },
                ended: { continuation.resume(returning: opened) })
        }
    }

    private static func made(_ request: NewTaskRequest, from proposal: NewTaskProposal, repo: URL) -> AgentTaskProposal.Made {
        let siblings = request.agents.count > 1 ? AgentComparison.branches(request.branch, agents: request.agents).map(\.branch) : [request.branch]
        return AgentTaskProposal.Made(
            tasks: siblings.map { ($0, TaskCreator.worktreePath(repo: repo, branch: $0, location: Settings.shared.worktreeLocation).path) },
            changed: AgentTaskProposal.changes(
                branch: request.branch, base: request.base, agent: request.agents.count > 1 ? nil : request.agent, text: request.task, from: proposal),
            agent: request.agent?.productName)
    }
}

extension TerminalWindowController {
    /// Which of `tab`'s panes another agent's proposal made, in reading
    /// order; nil when none is.
    package static func savedStartedByAgent(_ tab: Tab) -> [Bool]? {
        let marks = tab.terminals.map(\.startedByAgent)
        return marks.contains(true) ? marks : nil
    }
}
