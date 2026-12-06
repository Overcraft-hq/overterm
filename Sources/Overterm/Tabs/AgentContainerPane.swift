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

    package init(name: String, worktree: String, image: String, agent: Agent? = nil) {
        self.name = name
        self.worktree = worktree
        self.image = image
        self.agent = agent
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
            "Not built yet: Claude Code's sign-in inside the container (/login there), its attention signals, forwarded ports, Tab Info's processes",
            "When the container's shell ends this pane closes; if Docker refuses the command, the shell left here is this Mac's",
        ].joined(separator: ". ") + "."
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
    package static func notes(imageBuilt: Bool, image: String, hasTask: Bool, hasPin: Bool) -> [String] {
        var notes = [
            "Network: open — the internet, and every service on this Mac's loopback through host.docker.internal; the network policy isn't built yet",
            AgentContainerTools.note,
            "Claude Code isn't signed in inside the container yet: /login there the first time",
        ]
        if hasTask { notes.append("The task's text isn't sent on its own: Overterm can't see the agent start inside a container yet") }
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
    /// Each pane's MCP config in its container's folder, removed with it.
    private var configs: [String: URL] = [:]
    /// A container's last pane closed: stop it.
    package var lastClosed: ((AgentContainerPane) -> Void)?

    package func register(_ pane: AgentContainerPane, tag: String, config: URL? = nil) {
        panes[tag] = pane
        if let config { configs[tag] = config }
    }

    package func contains(_ tag: String) -> Bool { panes[tag] != nil }

    package func pane(_ tag: String) -> AgentContainerPane? { panes[tag] }

    /// How many panes are in `container` now.
    package func count(in container: String) -> Int { panes.values.filter { $0.name == container }.count }

    /// The pane is gone: its config file, and — the container's last — the
    /// word to stop it.
    package func closed(_ tag: String) {
        if let config = configs.removeValue(forKey: tag) { try? FileManager.default.removeItem(at: config) }
        guard let pane = panes.removeValue(forKey: tag) else { return }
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
