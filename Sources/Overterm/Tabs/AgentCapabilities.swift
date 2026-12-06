import Foundation

/// Settings ▸ Agents' table (AGT-N7): what each agent gets from Overterm,
/// side by side, made from the launch code itself — `AgentLaunch.make`
/// with and without the bridge and its files, the Terraform guard's own
/// decision (`terraformGuardStorage`, set by the Terraform feature) — so the
/// table can't say something a launch doesn't do. Pure but for the hook.
package struct AgentCapabilities: Equatable, Sendable, Identifiable {
    /// What Terraform's write guard does for the agent where it applies.
    package enum Guard: Equatable, Sendable {
        /// Its deny rules are on the launch, their matching read in the
        /// CLI's source.
        case guarded
        /// Its deny rules are on the launch, but whether they hold at run
        /// time is the CLI's documentation's word only.
        case unverified
        /// The CLI has no way to deny one command for one launch.
        case notPossible

        package var word: String {
            switch self {
            case .guarded: "Guarded"
            case .unverified: "Guarded, unverified"
            case .notPossible: "Not possible"
            }
        }
    }

    package let agent: Agent
    /// What Overterm types to start it, Settings' arguments included.
    package let launchLine: String
    /// Whether it gets Overterm's tools (the MCP bridge), and how — or why not.
    package let bridge: Bool
    package let bridgeHow: String
    /// How Overterm learns it is waiting for you.
    package let waiting: String
    /// Whether the Inbox shows its question's choices as buttons; a reply
    /// in words is offered to every agent waiting without them (AGT-N4).
    package let inboxChoices: Bool
    package let inbox: String
    /// Terraform's guard; nil when the Terraform feature isn't there.
    package let terraform: Guard?
    package let terraformNote: String
    /// The mass kill guard (`AgentKillGuard`, ACT-N3), where it is on.
    package let kills: Guard
    package let killsNote: String
    /// The policy profiles (`AgentPolicy`, ERA-N6), those on.
    package let policy: Guard
    package let policyNote: String
    /// Its own sandbox (`AgentSandbox`): whether a task's Isolation turns
    /// it on, and how — or why not. Read from the launch it makes.
    package let sandbox: Bool
    package let sandboxHow: String

    package var id: String { agent.rawValue }

    /// Terraform's guard for an agent, from `TerraformAgentGuard` (set by
    /// `TerraformFeature.install`): what it would do in a checkout with a
    /// production root.
    package nonisolated(unsafe) static var terraformGuardStorage: (@MainActor (Agent) -> (Guard, String))?

    /// The agents whose questions `AgentPrompt` reads as numbered choices
    /// (`❯`, Codex's `›`, Gemini's `●`): their cards get buttons.
    /// opencode's dialog has no numbers and pi asks nothing.
    package static let choicesRead: Set<Agent> = [.claude, .codex, .gemini]

    /// The signal each sends on its own, unasked: Claude Code OSC 777,
    /// Codex OSC 9 (`AgentLaunch`'s note). opencode's is off by default and
    /// lives in its own config, which Overterm doesn't change.
    package static func ownSignal(_ agent: Agent) -> String? {
        switch agent {
        case .claude: "its own OSC 777 notification"
        case .codex: "its own OSC 9 notification"
        case .opencode, .pi, .gemini: nil
        }
    }

    /// One agent's row from the facts its launch is made from (`facts`:
    /// `AgentLaunchFiles.facts`, Settings' arguments and whether the
    /// bridge serves now).
    package static func make(
        _ agent: Agent, facts: AgentLaunch.Facts, terraform: (Guard, String)?, kills: (Guard, String)? = nil, policy: (Guard, String)? = nil,
        loopback: Bool = true
    ) -> AgentCapabilities {
        let networkWord =
            agent == .codex
            ? (loopback ? "the network open — Codex has no switch for local ports alone" : "the network closed") + " (agents.sandboxLoopback)"
            : "local ports " + (loopback ? "open" : "closed") + " (agents.sandboxLoopback)"
        let kills = kills ?? AgentKillGuard.support(for: agent)
        let policy = policy ?? AgentPolicy.support(for: agent, on: AgentPolicyProfile.allCases)
        let launch = AgentLaunch.make(agent, facts)
        // The bridge: what a launch adds when it serves, against one when
        // it doesn't.
        var serving = facts
        serving.serving = true
        var plain = facts
        plain.serving = false
        let with = AgentLaunch.make(agent, serving)
        let without = AgentLaunch.make(agent, plain)
        let bridge = with != without
        let bridgeHow: String
        if bridge {
            bridgeHow =
                (added(with, over: without).map { "Yes — \($0)" } ?? "Yes")
                + (facts.serving ? "" : " (not now: the bridge isn't serving)")
        } else if agent == .gemini, facts.geminiSystemDefaultsInUse {
            bridgeHow = "No — a Gemini system defaults file is installed, and Overterm doesn't replace it"
        } else {
            bridgeHow = "No — nothing it takes for one launch"
        }
        // Waiting: a switch the launch turns on, else the agent's own
        // signal, else the screen read.
        var bare = plain
        bare.geminiDefaults = nil
        bare.piNotify = nil
        let switched = AgentLaunch.make(agent, plain) != AgentLaunch.make(agent, bare)
        let waiting: String
        if switched, let how = added(AgentLaunch.make(agent, plain), over: AgentLaunch.make(agent, bare)) {
            waiting = "OSC 777, turned on for the launch (\(how))"
        } else if let own = ownSignal(agent) {
            waiting = own
        } else {
            waiting = "Nothing sent — Overterm reads its question off the screen"
        }
        let sandboxAdded = AgentSandbox.added(agent, facts: facts)
        var sandboxHow =
            sandboxAdded.map { "Yes — its own sandbox through \($0), when New Task's Isolation asks for it; \(networkWord)" }
            ?? AgentSandbox.whyNot(agent)
        if sandboxAdded != nil, let flag = AgentSandbox.conflict(agent, arguments: facts.arguments) {
            sandboxHow = "Not with these arguments — " + AgentSandbox.conflictNote(agent, flag: flag)
        }
        let choices = choicesRead.contains(agent)
        let inbox = choices ? "Yes — its choices as buttons, or a reply typed" : "A reply typed — its choices aren't read"
        return AgentCapabilities(
            agent: agent, launchLine: launch.line(agent.command), bridge: bridge, bridgeHow: bridgeHow, waiting: waiting,
            inboxChoices: choices, inbox: inbox, terraform: terraform?.0, terraformNote: terraform?.1 ?? "Terraform isn't part of this build",
            kills: kills.0, killsNote: kills.1, policy: policy.0, policyNote: policy.1, sandbox: sandboxAdded != nil, sandboxHow: sandboxHow)
    }

    /// What `with` adds over `without`, named: the variables by name, else
    /// the first word of the arguments added.
    static func added(_ with: AgentLaunch, over without: AgentLaunch) -> String? {
        let names = with.environment.filter { !without.environment.contains($0) }.compactMap { $0.split(separator: "=").first.map(String.init) }
        if let name = names.first { return name }
        let extra = with.arguments.hasPrefix(without.arguments) ? String(with.arguments.dropFirst(without.arguments.count)) : with.arguments
        return extra.split(separator: " ").first.map(String.init)
    }

    /// Every agent's row as a launch now would make it: Settings'
    /// arguments, the bridge as it serves, its files written.
    @MainActor package static func all(settings: Settings = .shared) -> [AgentCapabilities] {
        Agent.allCases.map { agent in
            let facts = AgentLaunchFiles.facts(for: agent, arguments: settings.launchArguments(for: agent), serving: BrowserBridge.shared.isServing, hooks: BrowserBridge.shared.takesHooks)
            let admin = agent == .gemini && AgentLaunchFiles.geminiAdminPoliciesDefined()
            let on = AgentPolicyProfile.allCases.filter { settings.agentPolicyProfiles.contains($0) }
            return make(
                agent, facts: facts, terraform: terraformGuardStorage?(agent), kills: AgentKillGuard.support(for: agent, geminiAdminPolicies: admin),
                policy: AgentPolicy.support(for: agent, on: on, geminiAdminPolicies: admin), loopback: settings.agentSandboxLoopback)
        }
    }
}
