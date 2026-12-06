#if E2E
import AppKit
import Foundation

/// The agent container while it runs, on the scenario's fake engine: Claude
/// Code's identity on the repository's volume, the task's port block
/// published at the same numbers and its listener on the pane's pill, the
/// agent's notification marking the tab, `docker top` for Tab Info, Suspend
/// Tab as `docker pause`, and the launch sweep of this app's leftovers.
/// Never the user's Docker; the exec line is kept, never typed.
extension E2ERunner {
    func agentContainerRuntimeChecks(_ fake: FakeDockerEngine) async {
        let repo = scratch.appendingPathComponent("ot-agent-runtime", isDirectory: true)
        let worktree = repo.appendingPathComponent(".worktrees/feat-run", isDirectory: true)
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "{}\n".write(to: repo.appendingPathComponent("package.json"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "feat/run", worktree.path], in: repo)
        fake.operatingSystem = "Docker Desktop"
        defer { fake.operatingSystem = "Overterm's fake engine" }
        if !fake.allImages.contains(where: { $0.RepoTags?.contains(AgentContainers.image) == true }) { fake.addImage(AgentContainers.image, size: 1) }
        let block = TaskPortReservations.shared.reserve(worktree: worktree, repo: repo, name: "feat/run", ports: TaskPorts(enabled: true, size: 3))
        guard let block else { return check("the task's port block is reserved", false) }
        let others = app.store.selected

        let opened: Tab?
        do {
            opened = try await app.openInContainer(worktree: worktree, task: "feat/run", agent: .claude, startAgent: false)
        } catch {
            return check("Open in Container for the runtime checks", false, error.localizedDescription)
        }
        guard let tab = opened, let record = AgentContainers.record(for: worktree), let asked = fake.created(record.id) else {
            return check("the container is made and recorded", false)
        }
        let pane = tab.terminal

        // 1. Identity: the repository's volume at Claude's folder, CLAUDE_CONFIG_DIR naming it; this app's owner label.
        let volume = AgentContainerSpec.claudeVolumeName(repository: record.repository)
        let mounted = asked.HostConfig?.Mounts?.first { $0.Type == "volume" }
        check(
            "Claude Code's folder is the repository's volume, labelled, nothing of this Mac's ~/.claude",
            mounted?.Source == volume && mounted?.Target == "/home/agent/.claude" && mounted?.VolumeOptions?.Labels?["overterm.agent-identity"] == "1"
                && asked.Env?.contains("CLAUDE_CONFIG_DIR=/home/agent/.claude") == true && fake.volumeNames.contains(volume)
                && !(asked.HostConfig?.Mounts ?? []).contains { $0.Type == "bind" && $0.Source.hasSuffix("/.claude") }
                && record.identityVolume == volume && asked.Labels?["overterm.owner"] == AgentContainers.owner,
            "\(String(describing: mounted)) \(asked.Env ?? [])")
        check(
            "its chip's help says where the sign-in is kept",
            AgentSandbox.said(pane.sandbox, agent: .claude)?.help.contains(volume) == true)

        // 3. Ports: the block published at the same numbers, passed by name, its listener on the pill.
        let bindings = asked.HostConfig?.PortBindings ?? [:]
        check(
            "the port block is published on 127.0.0.1 at the same numbers",
            block.range.allSatisfy { bindings["\($0)/tcp"]?.first?.HostPort == "\($0)" && bindings["\($0)/tcp"]?.first?.HostIp == "127.0.0.1" }
                && record.ports == Array(block.range), "\(bindings)")
        let line = pane.containerCommand ?? ""
        check("its exec passes PORT by name", line.contains(" -e PORT ") && !line.contains("PORT=\(block.start)"), line)
        let hex = String(block.start, radix: 16, uppercase: true)
        fake.setExecAnswer(record.name, AgentContainerListening.command, stdout: "  0: 00000000:\(hex) 00000000:0000 0A 0 0 0\n")
        let pilled = await eventually(8) {
            tab.ports(of: pane).contains { $0.port == block.start && $0.container == record.name }
                && tab.containerPorts.contains { $0.port == block.start }
        }
        check(
            "a server on $PORT inside is the pane's pill and the tab's port, at localhost",
            pilled && tab.ports(of: pane).first { $0.port == block.start }?.url?.absoluteString == "http://localhost:\(block.start)",
            "\(tab.ports(of: pane).map(\.port)) \(tab.containerPorts.map(\.port))")

        // 2. Attention: the agent's OSC 777 through the pane's terminal marks the tab.
        if let others, others !== tab { app.store.select(others) }
        pane.insertText(#"printf '\033]777;notify;Claude Code;Claude needs your permission\007'"#)
        pane.pressReturn()
        check(
            "a contained pane's notification marks its tab as needing you",
            await eventually(8) { tab.activity.mark == .waiting }, "\(tab.activity.mark)")

        // 4. Tab Info: docker top's rows.
        fake.setTop(record.name, titles: ["UID", "PID", "PPID", "C", "STIME", "TTY", "TIME", "CMD"], processes: [["1000", "41", "1", "0", "10:00", "pts/0", "00:00:02", "claude --mcp-config x"]])
        let tops = await app.agentContainerTops(of: tab)
        check(
            "Tab Info reads what runs in the container with docker top",
            tops.first?.container == record.name && tops.first?.processes.first?.command == "claude --mcp-config x"
                && fake.requests.contains { $0.contains("/containers/\(record.id)/top") }, "\(tops)")

        // 5. Suspend as pause, Resume as unpause.
        app.suspendTab(tab)
        check("Suspend Tab pauses its container", await eventually(8) { fake.summary(record.id)?.state == .paused }, "\(String(describing: fake.summary(record.id)?.state))")
        app.resumeTab(tab)
        check("Resume Tab unpauses it", await eventually(8) { fake.summary(record.id)?.state == .running }, "\(String(describing: fake.summary(record.id)?.state))")

        // 4. The launch sweep: this app's unrecorded container removed; another app's, and the recorded one, kept.
        let crashed = fake.add(name: "overterm-crashed", image: AgentContainers.image, labels: ["overterm.agent-container": "1", "overterm.owner": AgentContainers.owner])
        let theirs = fake.add(name: "overterm-theirs", image: AgentContainers.image, labels: ["overterm.agent-container": "1", "overterm.owner": "another-app"])
        let swept = await AgentContainers.sweepAtLaunch(on: TerminalWindowController.agentContainerEngine)
        check(
            "the launch sweep removes only this app's container no record wants",
            swept == ["overterm-crashed"] && fake.summary(crashed) == nil && fake.summary(theirs) != nil && fake.summary(record.id) != nil
                && fake.volumeNames.contains(volume), "\(swept)")
        try? await TerminalWindowController.agentContainerEngine?.remove(agentContainer: theirs)

        app.closeTabsWithoutAsking([tab])
        _ = await eventually(5) { !self.app.store.tabs.contains { $0 === tab } }
        if let found = app.worktrees.worktrees.first(where: { $0.branch == "feat/run" }) {
            await app.removeWorktree(found, force: true, repo: repo, leftovers: WorktreeLeftovers.Choice())
        } else {
            try? await git(["worktree", "remove", "--force", worktree.path], in: repo)
            await app.pruneAgentContainers()
        }
        TaskPortReservations.shared.release(worktree: worktree)
    }
}
#endif
