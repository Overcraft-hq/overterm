import Foundation

/// Which conversation a restored pane's agent goes on with.
package enum AgentBeginning: Equatable, Sendable {
    /// Its own, by its id.
    case own
    /// The last one of its folder.
    case last
    /// The person picks, in the agent's own list.
    case choose
    /// None: it begins anew.
    case new
}

/// The agents that ran when Overterm quit, all windows' panes together,
/// and what each goes on with. An agent's "last conversation of this
/// folder" is one conversation: two panes given it write into the same
/// one, and the other pane's is lost from sight. So it is only for a pane
/// that was alone in its folder with its agent; where others were there
/// and nobody knows which conversation was whose, the person picks. Pure.
package enum AgentRestore {
    package struct Kept: Equatable, Sendable {
        package let agent: Agent
        /// Where it starts again; a container's is apart from this Mac's.
        package let folder: String
        package let session: String?

        package init(agent: Agent, folder: String, session: String? = nil) {
            self.agent = agent
            self.folder = folder
            self.session = session
        }
    }

    /// Whether it has a list of a folder's conversations to pick from as it
    /// starts: `claude --resume`, `codex resume` and `pi --resume`, each
    /// without an id. opencode and Gemini CLI list theirs only once running.
    package static func hasList(_ agent: Agent) -> Bool { agent.chooseCommand != nil }

    package static func beginnings(_ kept: [Kept]) -> [AgentBeginning] {
        var taken: Set<String> = []
        return kept.indices.map { index in
            let pane = kept[index]
            let alike = kept.indices.filter { kept[$0].agent == pane.agent && kept[$0].folder == pane.folder }
            let known = pane.session.flatMap { pane.agent.resumeCommand(session: $0) }
            // Only Claude Code says which conversation it is in now; another's
            // id is the one it was started with, older than its last.
            if let known, pane.agent == .claude || alike.count > 1, taken.insert(known).inserted { return .own }
            if alike.count == 1 { return .last }
            if hasList(pane.agent) { return .choose }
            return alike.first == index ? .last : .new
        }
    }
}

extension Agent {
    /// Picks one conversation back up by its id; nil for an id that isn't
    /// one (never typed into a shell), and where the CLI takes none.
    package func resumeCommand(session id: String) -> String? {
        switch self {
        case .claude: ClaudeSession.isValidID(id) ? "claude --resume \(id)" : nil
        case .opencode: OpencodeSessions.isValidID(id) ? "opencode --session \(id)" : nil
        // Codex's rollout's UUID (`CodexSessions`).
        case .codex: UUID(uuidString: id) != nil ? "codex resume \(id)" : nil
        case .pi, .gemini: nil
        }
    }

    /// Opens its list of this folder's conversations; nil where it has none.
    package var chooseCommand: String? {
        switch self {
        case .claude: "claude --resume"
        case .codex: "codex resume"
        case .pi: "pi --resume"
        case .opencode, .gemini: nil
        }
    }
}
