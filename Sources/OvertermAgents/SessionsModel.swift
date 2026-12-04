import Foundation

/// The Sessions panel: Claude Code's, Codex's and opencode's conversations
/// run in this repository's worktrees, newest first, which of them are
/// running in a tab now, and the panel's filter (AGT-N5).
@MainActor
package final class SessionsModel: ObservableObject {
    package init() {}

    @Published package private(set) var sessions: [AgentSession] = []
    /// Session id → the tab it is running in.
    @Published package private(set) var running: [String: Tab.ID] = [:]
    @Published package private(set) var loading = false
    /// What the panel's filter field says: words looked for in each
    /// session's title, last prompt, folder and agent (`AgentSessionFilter`).
    @Published package var filter = ""

    /// How many sessions are listed: a page more each "Show older".
    @Published package private(set) var limit = SessionsModel.page
    package nonisolated static let page = 60

    /// Whether older sessions may be left out: the list came back full.
    package var canShowOlder: Bool { sessions.count >= limit }

    /// One page more at the next read (the caller reads again).
    package func showOlder() { limit += Self.page }

    /// The agents whose conversations the panel lists, in the app's order.
    package nonisolated static let listed: [Agent] = [.claude, .codex, .opencode]

    /// The panel with nothing in it: whose sessions it looked for, by name
    /// (AGT-U10).
    package nonisolated static func empty(in folder: String) -> String {
        "No \(names(listed)) sessions in \(folder) yet"
    }

    /// The filter kept nothing. A word naming an agent says whose sessions
    /// there are none of — "No Claude sessions" —; an agent the panel
    /// doesn't read says so instead. Pure.
    package nonisolated static func noMatch(_ filter: String) -> String {
        let words = filter.split(whereSeparator: \.isWhitespace).map(String.init)
        let agents = words.compactMap(agent(named:))
        let rest = words.filter { agent(named: $0) == nil }.joined(separator: " ")
        guard let agent = agents.first else { return "No session matches “\(filter)”" }
        guard listed.contains(agent) else { return "\(agent.productName)'s conversations aren't listed here." }
        return rest.isEmpty ? "No \(agent.name) sessions here" : "No \(agent.name) session matches “\(rest)”"
    }

    /// An agent by the word a person would type for it: its name or command.
    nonisolated static func agent(named word: String) -> Agent? {
        let word = word.lowercased()
        return Agent.allCases.first { $0.name.lowercased() == word || $0.rawValue == word }
    }

    /// "Claude, Codex or opencode".
    nonisolated static func names(_ agents: [Agent]) -> String {
        let names = agents.map(\.name)
        guard names.count > 1 else { return names.first ?? "agent" }
        return names.dropLast().joined(separator: ", ") + " or " + names[names.count - 1]
    }

    /// The sessions the filter keeps.
    package var shown: [AgentSession] { sessions.filter { AgentSessionFilter.matches($0, filter) } }

    /// The agents whose conversations the panel doesn't read: said, not
    /// left for someone to wonder (D-24).
    package nonisolated static let unread = "pi's and Gemini CLI's conversations aren't listed here."

    /// A tab's Claude (or opencode) process: where it runs and how it was started.
    package struct RunningClaude: Sendable {
        package let tab: Tab.ID
        package let directory: String
        /// The session its `--resume`/`-r` (Claude) or `--session`/`-s`
        /// (opencode) picks back up, off argv's raw words (`PaneAgent.resumes`).
        package let resumes: String?
        package var agent: Agent = .claude

        package init(tab: Tab.ID, directory: String, resumes: String?, agent: Agent = .claude) {
            self.tab = tab
            self.directory = directory
            self.resumes = resumes
            self.agent = agent
        }
    }

    /// The sessions again, and which tab runs each: every tab's Claude a
    /// lookup in the app's census (docs/design/activity/analysis.md, 7.8)
    /// — one snapshot for every tab, the window's light tick while it
    /// shows —, where each pane of each tab had a scan of its own. The
    /// lookup and the session files are read off the main thread.
    package func refresh(directories: [String], tabs: [Tab], census: ActivitySampler = .app) async {
        let asked = tabs.map { tab in (id: tab.id, tags: tab.terminals.map(\.processTag)) }
        loading = true
        defer { loading = false }
        // A pane not paired yet is paired from the lookup's snapshot and
        // read again (`PaneAgent.pairing`); the session files once.
        let claudes = await PaneAgent.pairing(census: census) {
            let (agents, snapshot) = PaneAgent.lookupAndSnapshot(asked, census: census, only: .claude, folders: true)
            // A tab's opencode too, its folder waited for as Claude's is
            // (the census's snapshot of this same tick, looked up again).
            let opencodes = PaneAgent.lookup(asked, census: census, only: .opencode, folders: true)
            let codexes = PaneAgent.lookup(asked, census: census, only: .codex, folders: true)
            return (
                Self.claudes(asked.map(\.id), agents) + Self.running(asked.map(\.id), opencodes, kind: .opencode)
                    + Self.running(asked.map(\.id), codexes, kind: .codex), snapshot
            )
        }
        let limit = limit
        let sessions = await PaneAgent.offMain { Self.list(in: directories, limit: limit) }
        self.sessions = sessions
        self.running = Self.running(sessions, claudes)
    }

    /// Every agent's sessions this panel reads, newest first, `limit` in
    /// all: Claude Code's and opencode's (`AgentSessions`), Codex's
    /// (`CodexSessions`). Blocking.
    package nonisolated static func list(in directories: [String], limit: Int = 60) -> [AgentSession] {
        let sessions = AgentSessions.list(in: directories, limit: limit) + CodexSessions.list(in: directories, limit: limit)
        return Array(sessions.sorted { $0.updated > $1.updated }.prefix(limit))
    }

    /// Of each tab's agent, the Claude ones whose folder is known, in the
    /// tabs' order. Pure.
    package nonisolated static func claudes(_ tabs: [Tab.ID], _ agents: [Tab.ID: PaneAgent]) -> [RunningClaude] {
        running(tabs, agents, kind: .claude)
    }

    /// Of each tab's agent, the `kind` ones whose folder is known. Pure.
    package nonisolated static func running(_ tabs: [Tab.ID], _ agents: [Tab.ID: PaneAgent], kind: Agent) -> [RunningClaude] {
        tabs.compactMap { tab in
            guard let agent = agents[tab], agent.kind == kind, let folder = agent.folder else { return nil }
            return RunningClaude(tab: tab, directory: folder, resumes: agent.resumes, agent: kind)
        }
    }

    /// Which session each running agent is: the one its command resumed
    /// (`--resume <id>`), else its agent's newest one in its directory.
    package nonisolated static func running(_ sessions: [AgentSession], _ claudes: [RunningClaude]) -> [String: Tab.ID] {
        var result: [String: Tab.ID] = [:]
        for claude in claudes {
            if let id = claude.resumes, sessions.contains(where: { $0.id == id && $0.agent == claude.agent }) {
                result[id] = claude.tab
                continue
            }
            let directory = URL(fileURLWithPath: claude.directory).standardizedFileURL.path
            if let newest = sessions.first(where: { $0.agent == claude.agent && $0.directory == directory && result[$0.id] == nil }) {
                result[newest.id] = claude.tab
            }
        }
        return result
    }
}
