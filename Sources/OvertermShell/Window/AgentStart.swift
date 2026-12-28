import AppKit

/// What an agent was to be started with (`agentCommand`'s parameters):
/// kept by the pane whose agent was refused, for Try Again — in whichever
/// window the pane is by then.
package struct AgentStartRequest {
    package let agent: Agent
    package var base: String?
    package let directory: URL
    package var arguments = ""
    package var kubePin: KubeTerminalPin?
    package var kubeLost = false
    package var mode: String?
    package var isolation: AgentIsolation = .none

    package init(
        agent: Agent, base: String? = nil, directory: URL, arguments: String = "", kubePin: KubeTerminalPin? = nil, kubeLost: Bool = false,
        mode: String? = nil, isolation: AgentIsolation = .none
    ) {
        self.agent = agent
        self.base = base
        self.directory = directory
        self.arguments = arguments
        self.kubePin = kubePin
        self.kubeLost = kubeLost
        self.mode = mode
        self.isolation = isolation
    }
}

/// How an agent is started in a pane (`agentCommand`): its line, and what
/// is denied it — or why it isn't started, with nothing to type.
package struct AgentStart {
    /// Empty when `refused`: whoever types it unasked starts nothing.
    package let command: String
    package let launch: TerraformAgentGuard.Launch
    package let kills: AgentKillGuard.Launch
    package let policy: AgentPolicy.Launch
    package let sandbox: AgentSandbox.Launch
    package let refused: AgentRefusal?
    package let request: AgentStartRequest

    /// The line to type; nil when the agent isn't started.
    package var line: String? { refused == nil ? command : nil }

    package init(
        command: String, launch: TerraformAgentGuard.Launch, kills: AgentKillGuard.Launch, policy: AgentPolicy.Launch, sandbox: AgentSandbox.Launch,
        request: AgentStartRequest
    ) {
        self.command = command
        self.launch = launch
        self.kills = kills
        self.policy = policy
        self.sandbox = sandbox
        self.request = request
        refused = nil
    }

    /// Refused: nothing runs, so the pane claims no guard either.
    init(refused: AgentRefusal, request: AgentStartRequest) {
        command = ""
        launch = .none
        kills = .none
        policy = .none
        sandbox = .none
        self.request = request
        self.refused = refused
    }
}

extension TerminalWindowController {
    /// `pane` was given `start`: its header says what is denied its agent,
    /// or that it wasn't started. Before the pane's header is made.
    func note(_ start: AgentStart?, in pane: TerminalView) {
        pane.terraformAgentGuard = start?.launch ?? .none
        pane.killGuard = start?.kills ?? .none
        pane.policyGuard = start?.policy ?? .none
        pane.sandbox = start?.sandbox ?? .none
        blocks(of: pane).agentStart = start
        guard let start, let refused = start.refused else { return }
        blocks(of: pane).refusedStart = .init(refusal: refused, request: start.request)
    }

    /// Try Again on a pane whose first line was never typed (`FirstLine`). An
    /// agent's is made again: what is denied it goes by the marks and the
    /// settings of now, not of when the tab was opened.
    package func typeFirstLineAgain(in pane: TerminalView) {
        // The agent's command ends the line (`TaskSetup.firstLine`): only
        // that part is made again, the setup in front of it left as it is.
        guard let line = pane.untyped?.line, let was = blocks(of: pane).agentStart as? AgentStart, !was.command.isEmpty, line.hasSuffix(was.command) else {
            return pane.typeFirstLineAgain()
        }
        let before = String(line.dropLast(was.command.count))
        let start = agentCommand(was.request)
        note(start, in: pane)
        // Refused now: its own Try Again takes over, and nothing is typed —
        // the setup kept with it, run once the agent is started.
        guard let command = start.line else {
            if !before.isEmpty { blocks(of: pane).refusedStart?.before = before }
            return pane.forgetFirstLine()
        }
        pane.typeFirstLineAgain(as: before + command)
    }

    /// Try Again on a pane whose agent wasn't started: its file written
    /// again, then its line typed at the shell's prompt. Nothing is typed
    /// into a pane where something runs.
    package func startAgentAgain(in pane: TerminalView) {
        let blocks = blocks(of: pane)
        guard let request = blocks.refusedStart?.request as? AgentStartRequest else { return }
        guard !pane.needsConfirmClose else { return blocks.say(AgentRefusal.paneBusy, done: false) }
        let before = blocks.refusedStart?.before ?? ""
        let start = agentCommand(request)
        note(start, in: pane)
        guard let command = start.line else {
            if !before.isEmpty { blocks.refusedStart?.before = before }
            return blocks.say(AgentRefusal.again, done: false)
        }
        let line = before + command
        blocks.refusedStart = nil
        // An isolated run starts no agent of the person's: the line is recorded, not typed.
        if AppEnvironment.isIsolated { return restoredAgentCommands[ObjectIdentifier(pane)] = line + "\n" }
        pane.insertText(line)
        pane.pressReturn()
        window?.makeFirstResponder(pane)
    }
}
