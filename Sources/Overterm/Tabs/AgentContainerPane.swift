import Foundation

/// A pane whose shell is in an agent's container (docs/architecture.md,
/// Agent containers): what its header's chip, the session and the bridge
/// need to know of it. The container itself is Docker's
/// (`AgentContainerSpec`, `AgentContainers`); this is the pane's fact.
package struct AgentContainerPane: Equatable, Sendable {
    /// The container's name (`overterm-<repository>-<branch>`).
    package var name: String
    /// The worktree it works in, at its host path.
    package var worktree: String
    /// The image it was made from.
    package var image: String
    /// The agent started in this pane; nil for a shell there (a split).
    package var agent: Agent?
    /// Claude Code's identity volume, when the container has one: its
    /// sign-in is kept there, a repository's for all its tasks.
    package var identityVolume: String?
    /// Its ports published at the same number on this Mac (the task's
    /// port block); empty for none.
    package var ports: [Int]

    package init(name: String, worktree: String, image: String, agent: Agent? = nil, identityVolume: String? = nil, ports: [Int] = []) {
        self.name = name
        self.worktree = worktree
        self.image = image
        self.agent = agent
        self.identityVolume = identityVolume
        self.ports = ports
    }

    /// Its agent, where the pane's foreground (`names`, this Mac's
    /// processes) is the `docker` that execs into it: the agent runs in the
    /// container, out of this Mac's process tree, so the screen check
    /// (`AgentScreenCheck`) would never look. Pure.
    package func foregroundAgent(names: [String]) -> Agent? {
        guard let agent, names.contains(where: { $0 == "docker" || $0 == "com.docker.cli" }) else { return nil }
        return agent
    }

    /// The chip's words. Stage 1's network is Docker's default, and the
    /// chip says what that means until the network policy is built.
    package static let chip = "container · network: open, this Mac's local services too"

    /// The chip's help: what the container holds, its network, the tools
    /// its agent gets, and what isn't built yet.
    package var help: String {
        [
            "In the Linux container \(name) (\(image)), as the user agent (uid 1000, no sudo): this worktree and the repository's shared .git are mounted at their own paths — its config, hooks and info read-only — and nothing else of this Mac's files: no home folder, no credentials, no Docker socket",
            "Network: Docker's default — the internet is open, and so is every service on this Mac's loopback through host.docker.internal (a database, another worktree's server, Overterm's bridge). The network policy isn't built yet",
            AgentContainerTools.note,
            identityVolume.map {
                "Claude Code's sign-in, settings and transcripts are kept in the Docker volume \($0), this repository's: /login once in its first container — never this Mac's ~/.claude or keychain"
            }
                ?? "Claude Code's sign-in isn't kept for this container (it was made before the identity volume): /login in it, or remove it on Docker's page and Open in Container makes one that keeps it",
            "Its notifications and progress reach this tab through docker exec's terminal, as a local agent's do; its questions are read off the screen too",
            ports.isEmpty
                ? "No ports are published: give the repository a port block (Task Scripts) and a new container publishes it"
                : "Ports \(Self.span(ports)) are published on this Mac's 127.0.0.1 at the same numbers ($PORT inside is localhost:$PORT here); a server must listen on 0.0.0.0 in the container, not localhost",
            "Suspend Tab pauses the container (docker pause) once every pane in it is suspended",
            "When the container's shell ends this pane closes; if Docker refuses the command, the shell left here is this Mac's",
        ].joined(separator: ". ") + "."
    }

    /// `42000–42009`, or the ports by commas when they aren't a run. Pure.
    package static func span(_ ports: [Int]) -> String {
        let sorted = ports.sorted()
        guard let first = sorted.first, let last = sorted.last else { return "" }
        if sorted.count > 1, last - first == sorted.count - 1 { return "\(first)–\(last)" }
        return sorted.map(String.init).joined(separator: ", ")
    }

    /// The chip of a pane whose container couldn't be reached at a restore.
    package static let goneChip = "no container"

    package static func goneHelp(_ why: String) -> String {
        "\(why) This is this Mac's shell, and no agent was started in it. Open in Container on the worktree makes its container again."
    }
}

/// Which of Overterm's tools a containerised agent gets (the container
/// analysis, decision 11): the browser and the API client — its own tab's,
/// its own checkout's. Everything else reaches what the container was made
/// to keep from it: the user's database connections and their keychain
/// passwords, Docker (the socket's equal), the whole notes vault, the
/// clusters, Terraform, this Mac's processes and git on the host. Pure.
package enum AgentContainerTools {
    package static let prefixes = ["browser_", "api_"]

    package static func allows(_ tool: String) -> Bool { prefixes.contains { tool.hasPrefix($0) } }

    package static func filtered(_ tools: [[String: Any]]) -> [[String: Any]] {
        tools.filter { allows($0["name"] as? String ?? "") }
    }

    /// Said to an agent that calls one anyway.
    package static func refusal(_ tool: String) -> String {
        "\(tool) isn't available to an agent in a container: it gets Overterm's browser and API client tools only."
    }

    /// In the chip's help and New Task's note.
    package static let note =
        "Overterm's tools for it: the browser and the API client only — Database, Docker, Notes, Kubernetes, Terraform, Activity and git's are off for a containerised agent"
}

/// Whether New Task offers the container for a task, and why not (Decision
/// Y15: the container for Linux projects, the host sandbox for macOS
/// ones). Pure: the facts come in.
package enum AgentContainerOffer: Equatable, Sendable {
    /// What Docker said when asked.
    package enum Docker: Equatable, Sendable {
        /// Settings ▸ Docker is off.
        case off
        /// No engine answered.
        case notAnswering
        /// An engine answered that isn't Docker Desktop (`AgentContainers.engineRefusal`).
        case refused(String)
        /// Docker Desktop answers; whether the image is built there.
        case ready(imageBuilt: Bool)
    }

    case offered(imageBuilt: Bool)
    case unavailable(String)

    package var isOffered: Bool { if case .offered = self { true } else { false } }

    /// The agents in the image so far.
    package static let agents: Set<Agent> = [.claude]

    package static func offer(agent: Agent?, macOSProject: Bool, docker: Docker?) -> AgentContainerOffer {
        guard let agent else { return .unavailable("A container is for an agent's task") }
        guard agents.contains(agent) else { return .unavailable("Not yet — \(agent.productName) isn't in the container's image; only Claude Code is") }
        if macOSProject {
            return .unavailable(
                "Linux projects only — this is a macOS project (a Package.swift or an Xcode project), which doesn't build in a Linux container; the sandbox on this Mac is offered instead"
            )
        }
        switch docker {
        case nil: return .unavailable("Asking Docker…")
        case .off: return .unavailable("Docker is off in Settings ▸ Docker")
        case .notAnswering: return .unavailable("Docker Desktop isn't answering — start it, then open New Task again")
        case .refused(let why): return .unavailable(why)
        case .ready(let built): return .offered(imageBuilt: built)
        }
    }

    /// The Isolation choices New Task lists for one agent, in order.
    package static func choices(sandbox: Bool, container: AgentContainerOffer) -> [AgentIsolation] {
        [.none] + (sandbox ? [.sandbox] : []) + (container.isOffered ? [.container] : [])
    }

    /// New Task's notes under a picked container, in order.
    package static func notes(imageBuilt: Bool, image: String, hasTask: Bool, hasPin: Bool, hasPorts: Bool = false) -> [String] {
        var notes = [
            "Network: open — the internet, and every service on this Mac's loopback through host.docker.internal; the network policy isn't built yet",
            AgentContainerTools.note,
            "Claude Code signs in once a repository: /login in its first container, kept in a Docker volume of its own — never this Mac's ~/.claude or keychain",
        ]
        if hasTask { notes.append("The task's text isn't sent on its own: Overterm can't see the agent start inside a container yet") }
        if hasPorts { notes.append("The port block is published on this Mac's 127.0.0.1 at the same numbers: a server must listen on 0.0.0.0 inside") }
        if hasPin { notes.append("The Kubernetes context isn't pinned there: the container has no kubeconfig") }
        if !imageBuilt { notes.append("The image \(image) isn't built on this engine yet: Build Image… first (a few minutes, in a tab)") }
        return notes
    }
}

/// The panes that are in a container now, by their tags: the bridge reads
/// it to give a containerised agent its own tool list
/// (`AgentContainerTools`), and the last pane of a container closing is
/// told to whoever stops it (`lastClosed`, the window's).
@MainActor
package final class AgentContainerPanes {
    package static let shared = AgentContainerPanes()

    private var panes: [String: AgentContainerPane] = [:]
    /// The panes suspended now (Suspend Tab), by tag.
    private var suspended: Set<String> = []
    /// The containers Overterm paused for a suspension.
    package private(set) var paused: Set<String> = []
    /// Each pane's MCP config in its container's folder, removed with it.
    private var configs: [String: URL] = [:]
    /// A container's last pane closed: stop it.
    package var lastClosed: ((AgentContainerPane) -> Void)?

    package func register(_ pane: AgentContainerPane, tag: String, config: URL? = nil) {
        panes[tag] = pane
        if let config { configs[tag] = config }
    }

    package func contains(_ tag: String) -> Bool { panes[tag] != nil }

    /// Whether `name` is an agent container a pane is in now.
    package func isAgentContainer(_ name: String) -> Bool { panes.values.contains { $0.name == name } }

    /// The panes in `container`, by tag.
    package func tags(in container: String) -> [String] { panes.filter { $0.value.name == container }.map(\.key).sorted() }

    /// A pane suspended or resumed: the containers that are now wholly
    /// suspended — every pane in them — to pause, and those that were
    /// paused and have a pane back, to unpause. Each said once.
    package func suspension(of tags: [String], suspended now: Bool) -> (pause: [String], unpause: [String]) {
        for tag in tags where panes[tag] != nil {
            if now { suspended.insert(tag) } else { suspended.remove(tag) }
        }
        let touched = Set(tags.compactMap { panes[$0]?.name })
        var pause: [String] = []
        var unpause: [String] = []
        for name in touched.sorted() {
            let all = Set(self.tags(in: name))
            if !all.isEmpty, all.isSubset(of: suspended), !paused.contains(name) {
                paused.insert(name)
                pause.append(name)
            } else if !all.isSubset(of: suspended), paused.contains(name) {
                paused.remove(name)
                unpause.append(name)
            }
        }
        return (pause, unpause)
    }

    package func pane(_ tag: String) -> AgentContainerPane? { panes[tag] }

    /// How many panes are in `container` now.
    package func count(in container: String) -> Int { panes.values.filter { $0.name == container }.count }

    /// The pane is gone: its config file, and — the container's last — the
    /// word to stop it.
    package func closed(_ tag: String) {
        if let config = configs.removeValue(forKey: tag) { try? FileManager.default.removeItem(at: config) }
        suspended.remove(tag)
        guard let pane = panes.removeValue(forKey: tag) else { return }
        if count(in: pane.name) == 0 { paused.remove(pane.name) }
        if count(in: pane.name) == 0 { lastClosed?(pane) }
    }

    /// A pane's Claude Code MCP config for the inside of a container: the
    /// bridge at Docker Desktop's name for this Mac, the token by name —
    /// expanded by Claude from the exec's environment, never written.
    package nonisolated static func config(port: UInt16, tag: String) -> [String: Any] {
        [
            "mcpServers": [
                AgentLaunch.serverName: [
                    "type": "http", "url": "http://host.docker.internal:\(port)/mcp/\(tag)",
                    "headers": ["Authorization": "Bearer ${\(BrowserBridge.tokenVariable)}"],
                ]
            ]
        ]
    }

    /// Writes `tag`'s config into `folder` (the container's own MCP folder
    /// on the host, mounted read-only inside), 0600; the file, or nil.
    package nonisolated static func writeConfig(port: UInt16, tag: String, into folder: URL) -> URL? {
        let file = folder.appendingPathComponent("\(tag).json")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            let data = try JSONSerialization.data(withJSONObject: config(port: port, tag: tag), options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
            try data.write(to: file, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
            return file
        } catch {
            return nil
        }
    }
}
