#if E2E
import AppKit
import Foundation

/// An agent container's network and Codex in it, on the scenario's fake
/// engine: New Task with "allowed hosts only" — the internal network, the
/// egress made, joined and started before the agent's container, its config
/// with the allowed hosts and the bridge's port, the chip saying which, the
/// bridge reached through the egress —, and Codex in a container on its own
/// volume with the container as its sandbox. Never the user's Docker; the
/// exec lines are kept, never typed.
extension E2ERunner {
    func agentContainerNetworkChecks(_ fake: FakeDockerEngine) async {
        let repo = scratch.appendingPathComponent("ot-agent-network", isDirectory: true)
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "{}\n".write(to: repo.appendingPathComponent("package.json"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        fake.operatingSystem = "Docker Desktop"
        defer { fake.operatingSystem = "Overterm's fake engine" }
        if !fake.allImages.contains(where: { $0.RepoTags?.contains(AgentContainers.image) == true }) { fake.addImage(AgentContainers.image, size: 1) }
        check(
            "the network setting starts open, the allowed hosts the defaults",
            Settings.shared.agentContainerNetwork == .open && Settings.shared.agentContainerAllowedHosts == AgentContainerEgress.defaultAllowedHosts)
        check(
            "New Task offers the container for Codex too",
            AgentContainerOffer.offer(agent: .codex, macOSProject: false, docker: .ready(imageBuilt: true)) == .offered(imageBuilt: true))

        // New Task, allowed hosts only.
        let start = fake.requests.count
        let made: Tab?
        do {
            made = try await app.createTask(
                repo: repo, branch: "feat/fenced", base: "main", agent: .claude, startAgent: false, isolation: .container, containerNetwork: .allowed)
        } catch {
            return check("New Task with allowed hosts only", false, error.localizedDescription)
        }
        await app.worktrees.refresh()
        guard let tab = made, let worktree = app.worktrees.worktrees.first(where: { $0.branch == "feat/fenced" }),
            let record = AgentContainers.record(for: worktree.path), let egressID = record.egress
        else { return check("New Task makes the container behind its egress", false, "\(String(describing: AgentContainers.record(for: repo)))") }
        let asked = Array(fake.requests.dropFirst(start)).filter { $0.hasPrefix("POST ") }
        let net = asked.firstIndex { $0.contains("/networks/create") }
        let egressMade = asked.firstIndex { $0.contains("/containers/create?name=\(record.name)-egress") }
        let joined = asked.firstIndex { $0.contains("/networks/\(record.name)-net/connect") }
        let agentMade = asked.firstIndex { $0.contains("/containers/create?name=\(record.name)") && !$0.contains("-egress") }
        let egressStarted = asked.firstIndex { $0.contains("/containers/\(egressID)/start") }
        let agentStarted = asked.firstIndex { $0.contains("/containers/\(record.id)/start") }
        let order = [net, egressMade, joined, agentMade, egressStarted, agentStarted]
        check(
            "its network, its egress made and joined, then its own container; the egress started first",
            order.allSatisfy { $0 != nil } && order.compactMap { $0 } == order.compactMap { $0 }.sorted(), asked.joined(separator: " | "))
        let network = fake.network(named: record.name + "-net")
        let egress = fake.created(egressID)
        let own = fake.created(record.id)
        check(
            "the network is internal", network?.Internal == true,
            "\(String(describing: network?.Internal)) \(String(describing: network?.Name)) \(fake.networkNames)")
        check(
            "the agent's container only on it, behind the proxy, publishing nothing",
            own?.HostConfig?.NetworkMode == record.name + "-net" && (own?.HostConfig?.PortBindings ?? [:]).isEmpty
                && own?.Env?.contains("HTTPS_PROXY=http://egress:3128") == true,
            "\(String(describing: own?.HostConfig?.NetworkMode)) \(String(describing: own?.HostConfig?.PortBindings))")
        check(
            "the egress on the bridge, read-only, every capability dropped",
            egress?.HostConfig?.NetworkMode == "bridge" && egress?.HostConfig?.ReadonlyRootfs == true && egress?.HostConfig?.CapDrop == ["ALL"],
            "\(String(describing: egress?.HostConfig?.NetworkMode)) \(String(describing: egress?.HostConfig?.ReadonlyRootfs)) \(String(describing: egress?.HostConfig?.CapDrop))")
        let config = AgentContainers.egressFolder(record.name).appendingPathComponent("config.json")
        let text = (try? String(contentsOf: config, encoding: .utf8)) ?? ""
        let port = BrowserBridge.shared.isServing ? BrowserBridge.shared.port.map(Int.init) : nil
        check(
            "the egress's config: the mode, the allowed hosts, the bridge's port of this launch",
            text.contains("\"allowed\"") && text.contains("api.anthropic.com") && (port.map { text.contains("\"bridgePort\" : \($0)") } ?? true), text)
        let pane = tab.terminal
        check("the chip says allowed hosts only", AgentSandbox.said(pane.sandbox)?.text == "container · network: allowed hosts only")
        let line = pane.containerCommand ?? ""
        if BrowserBridge.shared.isServing {
            let file = AgentContainers.mcpFolder(record.name).appendingPathComponent("\(pane.processTag).json")
            let mcp = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            check(
                "the bridge is reached through the egress, never host.docker.internal",
                mcp.contains("http://egress:8765/mcp/\(pane.processTag)") && !mcp.contains("host.docker.internal")
                    && line.contains("OVERTERM_MCP_URL=http://egress:8765/mcp/"), mcp + " | " + line)
        }

        // Codex in a container: its own volume, the container as its sandbox.
        let codexTab: Tab?
        do {
            codexTab = try await app.openInContainer(worktree: worktree.path, task: "feat/fenced", agent: .codex, startAgent: false)
        } catch {
            return check("Open in Container with Codex", false, error.localizedDescription)
        }
        let codexLine = codexTab?.terminal.containerCommand ?? ""
        let volume = AgentContainerSpec.codexVolumeName(repository: record.repository)
        check(
            "Codex runs in the same container, its sandbox the container's",
            codexLine.contains(" \(record.name) bash -lc 'codex") && codexLine.contains("--sandbox danger-full-access")
                && codexTab?.terminal.sandbox.isolation == .container, codexLine)
        check(
            "Codex's home is the repository's own volume, never this Mac's ~/.codex",
            own?.HostConfig?.Mounts?.contains { $0.Type == "volume" && $0.Source == volume && $0.Target == "/home/agent/.codex" } == true
                && own?.Env?.contains("CODEX_HOME=/home/agent/.codex") == true
                && !(own?.HostConfig?.Mounts ?? []).contains { $0.Type == "bind" && $0.Source.hasSuffix("/.codex") },
            "\(own?.HostConfig?.Mounts?.map(\.Target) ?? [])")

        // Removed with its worktree: the agent's container, its egress, its network.
        app.closeTabsWithoutAsking(app.tabs(in: worktree))
        _ = await eventually(5) { self.app.tabs(in: worktree).isEmpty }
        await app.removeWorktree(worktree, force: true, repo: repo, leftovers: WorktreeLeftovers.Choice())
        check(
            "the worktree removed: its container, its egress and its network go",
            await eventually(5) { fake.summary(record.id) == nil && fake.summary(egressID) == nil && fake.network(named: record.name + "-net") == nil }
                && AgentContainers.record(for: worktree.path) == nil)
    }
}
#endif
