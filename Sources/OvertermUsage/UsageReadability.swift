import Foundation

/// What the Usage pane can and can't read, per agent the app starts
/// (AGT-U10): said in the pane rather than left for someone to wonder why
/// opencode or pi never shows up. Pure.
package enum UsageReadability {
    package struct Line: Equatable, Sendable, Identifiable {
        package let agent: Agent
        /// Whether anything of its usage is read on this Mac.
        package let readable: Bool
        package let text: String

        package var id: String { agent.rawValue }
    }

    /// The provider whose card stands for the agent, when it has one.
    package static func provider(_ agent: Agent) -> UsageSnapshot.Provider? {
        switch agent {
        case .claude: .claude
        case .codex: .codex
        case .gemini: .gemini
        case .opencode, .pi: nil
        }
    }

    /// One agent: what is read of it, or plainly that nothing is.
    package static func line(_ agent: Agent) -> Line {
        switch agent {
        case .claude:
            Line(agent: agent, readable: true, text: "Claude Code — its limits from ~/.claude.json, its spend from its logs.")
        case .codex:
            Line(agent: agent, readable: true, text: "Codex — its limits and spend from its session logs.")
        case .gemini:
            Line(agent: agent, readable: false, text: "Gemini CLI — usage not readable: it keeps its usage on its own servers.")
        case .opencode, .pi:
            Line(agent: agent, readable: false, text: "\(agent.productName) — usage not readable: Overterm reads no limits or spend for it.")
        }
    }

    /// Every agent, in the app's order: the empty pane's list.
    package static var all: [Line] { Agent.allCases.map(line) }

    /// The agents without a card among `shown`: a readable one that has
    /// written nothing yet says so, the rest why there is none.
    package static func missing(shown: [UsageSnapshot.Provider]) -> [Line] {
        Agent.allCases.compactMap { agent in
            if let provider = provider(agent), shown.contains(provider) { return nil }
            let line = line(agent)
            guard line.readable else { return line }
            return Line(agent: agent, readable: true, text: "\(agent.productName) — nothing written on this Mac yet; it shows once it has run.")
        }
    }
}
