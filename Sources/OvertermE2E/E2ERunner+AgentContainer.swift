#if E2E
import AppKit
import Foundation

/// An agent's container for a scratch worktree, made on the scenario's fake
/// engine (`AgentContainers`): what the engine was asked, the record in the
/// run's own support folder, Overterm's git there given the options both
/// sides need, the container on the page, then removed with its record.
/// Never the user's Docker; nothing is built or pulled.
extension E2ERunner {
    func agentContainerChecks(_ fake: FakeDockerEngine) async {
        let repo = scratch.appendingPathComponent("ot-agent-shop", isDirectory: true)
        let worktree = repo.appendingPathComponent(".worktrees/feat-x", isDirectory: true)
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "feat/x", worktree.path], in: repo)
        guard let checkout = try? await AgentContainers.checkout(of: worktree) else {
            return check("an agent container's worktree is read", false)
        }
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(fake.socket), context: nil, source: "OVERTERM_DOCKER_HOST"))
        let name = AgentContainerSpec.containerName(repository: checkout.repository, branch: "feat/x")
        let spec = AgentContainerSpec(
            name: name, image: AgentContainers.image, checkout: checkout, task: "feat/x", identity: .init(name: "e2e", email: "e2e@overterm"),
            mcpFolder: AgentContainers.mcpFolder(name).path)
        check("its spec refuses nothing", spec.refusal == nil, spec.refusal ?? "")
        check(
            "Copy as docker run says the same container",
            spec.line().contains("--init --user 1000:1000") && spec.line().contains("readonly") && !spec.line().contains("docker.sock"), spec.line())

        let refused = await (try? AgentContainers.make(spec, on: engine)) == nil
        check(
            "an engine that isn't Docker Desktop is said, nothing made",
            refused && !fake.requests.contains { $0.contains("/containers/create?name=\(name)") } && !ContainerWorktrees.shared.all.contains(checkout.worktree))

        fake.operatingSystem = "Docker Desktop"
        defer { fake.operatingSystem = "Overterm's fake engine" }
        let record: AgentContainerRecord
        do {
            record = try await AgentContainers.make(spec, on: engine)
        } catch {
            return check("an agent container is made on the fake engine", false, error.localizedDescription)
        }
        let asked = fake.created(record.id)
        let mounts = asked?.HostConfig?.Mounts ?? []
        check(
            "made as the spec says: uid 1000, --init, no capabilities, git's doors read-only",
            asked?.User == "1000:1000" && asked?.HostConfig?.Init == true && asked?.HostConfig?.CapDrop == ["ALL"]
                && ["config", "hooks", "info"].allSatisfy { part in mounts.contains { $0.Source == checkout.commonDir + "/" + part && $0.ReadOnly == true } }
                && mounts.allSatisfy { $0.Source == $0.Target || $0.Target == AgentContainerSpec.mcpMount }
                && asked?.Labels?["overterm.agent-container"] == "1",
            "\(mounts.map { "\($0.Source) \($0.ReadOnly ?? false)" })")
        check(
            "recorded in the run's own folder",
            AgentContainerStore().load().contains(record) && AgentContainerStore().file.path.hasPrefix(AppEnvironment.supportDirectory.path),
            AgentContainerStore().file.path)
        let option = try? await Git.run(["config", "--get", "core.checkStat"], in: worktree, success: [0, 1])
        let elsewhere = try? await Git.run(["config", "--get", "core.checkStat"], in: repo, success: [0, 1])
        check(
            "Overterm's git there runs with checkStat=minimal, and only there",
            option?.trimmingCharacters(in: .whitespacesAndNewlines) == "minimal" && elsewhere == "", "\(option ?? "nil") \(elsewhere ?? "nil")")
        check("the page lists it", await eventually(5) { DockerModel.shared.container(name) != nil })

        try? await engine.start(agentContainer: record.id)
        check("it starts", fake.summary(record.id)?.state == .running)
        do {
            try await AgentContainers.remove(record, on: engine)
        } catch {
            check("it is removed", false, error.localizedDescription)
        }
        let after = try? await Git.run(["config", "--get", "core.checkStat"], in: worktree, success: [0, 1])
        check(
            "removed: gone from the engine and the records, its git plain again",
            fake.summary(record.id) == nil && !AgentContainerStore().load().contains(record) && after == ""
                && !ContainerWorktrees.shared.all.contains(checkout.worktree), after ?? "nil")
        check("and from the page", await eventually(5) { DockerModel.shared.container(name) == nil })
    }

    /// The container as a task: New Task with Isolation = container on the
    /// scenario's fake engine — the image asked for first and its build
    /// recorded (never run), the requests in order, the tab's line kept
    /// (never typed: an isolated run reaches no `docker`), the chip, the
    /// tools its agent gets, a split in the same container, a restore that
    /// attaches again or says the container is gone, and the container
    /// stopped with its last pane and removed with its worktree.
    func agentContainerTaskChecks(_ fake: FakeDockerEngine) async {
        let repo = scratch.appendingPathComponent("ot-agent-linux", isDirectory: true)
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "{}\n".write(to: repo.appendingPathComponent("package.json"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        let wasShowing = app.store.showingOverlay
        // A tab in the main checkout keeps the window on this repository.
        app.newTab(in: repo, agent: nil, startAgent: false)
        let mainTab = app.store.selected
        await app.worktrees.refresh()
        func requests(from start: Int) -> [String] { Array(fake.requests.dropFirst(start)) }
        func index(_ list: [String], _ method: String, _ part: String) -> Int? { list.firstIndex { $0.hasPrefix(method + " ") && $0.contains(part) } }

        // Offered only where Docker Desktop answers; the image read through the Engine API.
        let other = await TerminalWindowController.agentContainerOffer()
        check("an engine that isn't Docker Desktop isn't offered", { if case .refused = other { true } else { false } }(), "\(other)")
        fake.operatingSystem = "Docker Desktop"
        defer { fake.operatingSystem = "Overterm's fake engine" }
        let unbuilt = await TerminalWindowController.agentContainerOffer()
        check("Docker Desktop without the image: offered, the image said unbuilt", unbuilt == .ready(imageBuilt: false), "\(unbuilt)")
        check(
            "New Task offers it for Claude Code in a Linux project, off by default",
            AgentContainerOffer.choices(sandbox: true, container: AgentContainerOffer.offer(agent: .claude, macOSProject: AgentSandbox.isMacOSProject(repo), docker: unbuilt))
                == [.none, .sandbox, .container])

        // New Task, the image not built: the worktree made, no container, the build offered.
        var start = fake.requests.count
        var stopped: AgentContainerNotOpened?
        do {
            _ = try await app.createTask(repo: repo, branch: "feat/boxed", base: "main", agent: .claude, startAgent: false, isolation: .container)
        } catch let problem as AgentContainerNotOpened {
            stopped = problem
        } catch {
            check("a task without the image stops at the image", false, error.localizedDescription)
        }
        await app.worktrees.refresh()
        guard let first = app.worktrees.worktrees.first(where: { $0.branch == "feat/boxed" }) else {
            return check("the task's worktree is made first", false, app.worktrees.worktrees.map(\.path.path).joined(separator: ","))
        }
        check(
            "without the image: the worktree is there, nothing made on the engine, Build Image offered",
            stopped?.imageMissing == true && index(requests(from: start), "POST", "/containers/create") == nil && app.tabs(in: first).isEmpty,
            stopped?.localizedDescription ?? "not stopped")

        // Build Image…: docker build of the bundled context, handed to Docker's command path — recorded here, never run.
        var built: [String] = []
        let run = app.dockerPage.actions?.run
        app.dockerPage.actions?.run = { command, _ in built.append(command) }
        let handed = app.buildAgentContainerImage()
        app.dockerPage.actions?.run = run ?? { _, _ in }
        check(
            "Build Image hands docker build of the app's context to a tab",
            handed && built.count == 1 && built[0].hasPrefix("DOCKER_HOST=") && built[0].contains("docker build -t overterm/agent:3 ")
                && built[0].contains("/agent-container"), built.joined(separator: " | "))
        fake.addImage(AgentContainers.image, size: 300 << 20)
        let ready = await TerminalWindowController.agentContainerOffer()
        check("the image built: the engine says so", ready == .ready(imageBuilt: true), "\(ready)")

        // Open in Container on that worktree: image, create, start, then the tab.
        start = fake.requests.count
        let opened: Tab?
        do {
            opened = try await app.openInContainer(worktree: first.path, task: "feat/boxed", agent: .claude, startAgent: false)
        } catch {
            return check("Open in Container opens the worktree's container", false, error.localizedDescription)
        }
        guard let tab = opened, let record = AgentContainers.record(for: first.path) else {
            return check("Open in Container opens a tab and keeps its record", false)
        }
        let asked = requests(from: start)
        let order = [
            index(asked, "GET", "/info"), index(asked, "GET", "/images/json"), index(asked, "POST", "/containers/create?name=\(record.name)"), index(asked, "POST", "/containers/\(record.id)/start"),
        ]
        check(
            "the engine is asked in order: info, the image, create, start",
            order.allSatisfy { $0 != nil } && order.compactMap { $0 } == order.compactMap { $0 }.sorted() && fake.summary(record.id)?.state == .running,
            asked.joined(separator: " | "))
        let pane = tab.terminal
        let line = pane.containerCommand ?? ""
        let token = BrowserBridge.shared.token(forPane: pane.processTag)
        check(
            "the tab's line is the exec into its container, then Claude Code, then a shell",
            line.hasPrefix("DOCKER_HOST=") && line.contains("docker exec -it -w \(DockerCommands.quote(record.worktree)) ")
                && line.contains(" \(record.name) bash -lc '") && line.contains("claude") && line.hasSuffix("; bash -l; true' && exit")
                && line.contains("OVERTERM_MCP_CONFIG=/home/agent/.overterm/mcp/$OVERTERM_TAB_ID.json") && !line.contains(token), line)
        check(
            "its pane knows its container, its tab its agent, and the session keeps both",
            pane.sandbox
                == .contained(
                    AgentContainerPane(
                        name: record.name, worktree: record.worktree, image: AgentContainers.image, agent: .claude, identityVolume: record.identityVolume, ports: record.ports ?? [],
                        codexVolume: record.codexVolume))
                && tab.agent == .claude && tab.resume(of: pane)?.isolation == .container, "\(pane.sandbox)")
        check("the chip says the network is open", AgentSandbox.said(pane.sandbox)?.text == "container · network: open, this Mac's local services too")
        if wasShowing != nil { app.hideOverlay(focus: false) }
        app.store.select(tab)
        Self.accessibilityTree(true)
        let drawn = await eventually(5) {
            Self.accessibilityElementTexts(self.window.contentView ?? NSView()).contains { $0.contains("container · network: open") }
        }
        check("its pane's header says it", drawn)
        Self.accessibilityTree(false)

        // MCP: the pane's own config in the container's folder, and the browser's and API client's tools alone.
        if BrowserBridge.shared.isServing {
            let file = AgentContainers.mcpFolder(record.name).appendingPathComponent("\(pane.processTag).json")
            let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            check(
                "its MCP config reaches the bridge by host.docker.internal, the token by name",
                text.contains("http://host.docker.internal:") && text.contains("/mcp/\(pane.processTag)") && text.contains("${OVERTERM_MCP_TOKEN}")
                    && !text.contains(token) && line.contains(" -e OVERTERM_MCP_TOKEN ") && line.contains("--mcp-config \"$OVERTERM_MCP_CONFIG\""), text)
            let mounted = fake.created(record.id)?.HostConfig?.Mounts?.first { $0.Target == AgentContainerSpec.mcpMount }
            check("that folder is mounted read-only", mounted?.Source == AgentContainers.mcpFolder(record.name).path && mounted?.ReadOnly == true)
        }
        func listed(_ tag: String?) async -> [String] {
            let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil }, pane: tag)
            return ((answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]])?.compactMap { $0["name"] as? String } ?? []
        }
        let inside = await listed(pane.processTag)
        let outside = await listed(mainTab?.terminal.processTag)
        check(
            "a containerised agent is listed the browser's and the API client's tools only",
            inside.allSatisfy(AgentContainerTools.allows) && outside.count >= inside.count && !inside.contains { $0.hasPrefix("docker_") },
            "\(inside.count) of \(outside.count)")

        // A split: another shell in the same container.
        app.split(pane, .right)
        let split = tab.terminals.first { $0 !== pane }
        check(
            "a split execs into the same container, a shell",
            split.map {
                $0.sandbox
                    == .contained(
                        AgentContainerPane(
                            name: record.name, worktree: record.worktree, image: AgentContainers.image, identityVolume: record.identityVolume, ports: record.ports ?? [],
                            codexVolume: record.codexVolume))
            } == true
                && split?.containerCommand?.hasSuffix(" \(record.name) bash -lc 'bash -l; true' && exit") == true
                && AgentContainerPanes.shared.count(in: record.name) == 2, split?.containerCommand ?? "no split")
        if let split { app.removePane(split, from: tab) }

        // A restore: the container still there, attached again with the agent's resume.
        guard let saved = app.sessionState.tabs.first(where: { $0.customTitle == nil && $0.workingDirectory.map { FileTreeModel.realPath(URL(fileURLWithPath: $0)) } == record.worktree })
        else { return check("the session keeps the container's tab", false, "\(app.sessionState.tabs.map(\.workingDirectory))") }
        check("the session keeps its pane as a container's", saved.resume(ofPane: 0)?.isolation == .container && saved.resume(ofPane: 0)?.agent == .claude)
        var lost: [KubeTerminalLost] = []
        start = fake.requests.count
        let again = app.rebuildTab(saved, island: nil, after: app.store.tabs.last, resumesAgents: true, kube: nil, lost: &lost)
        let resumed = await eventually(5) { again.flatMap { self.app.restoredAgentCommands[ObjectIdentifier($0.terminal)] } != nil }
        let resumedLine = again.flatMap { app.restoredAgentCommands[ObjectIdentifier($0.terminal)] } ?? ""
        check(
            "restored: started again and attached with claude --continue, nothing on this Mac",
            resumed && resumedLine.contains("docker exec -it") && resumedLine.contains(" \(record.name) bash -lc 'claude --continue")
                && index(requests(from: start), "POST", "/containers/\(record.id)/start") != nil
                && again?.terminal.sandbox.isolation == .container, resumedLine)
        if let again { app.closeTabsWithoutAsking([again]) }

        // Its last pane closed: stopped, its record kept for the next exec.
        app.closeTabsWithoutAsking([tab])
        check(
            "its last pane closed: the container stops, and stays recorded",
            await eventually(5) { fake.summary(record.id)?.state == .exited } && AgentContainers.record(for: first.path) == record,
            "\(String(describing: fake.summary(record.id)?.state))")

        // The container gone under a saved pane: said, and no agent started on this Mac.
        let engine = TerminalWindowController.agentContainerEngine
        try? await engine?.remove(agentContainer: record.id)
        let orphan = app.rebuildTab(saved, island: nil, after: app.store.tabs.last, resumesAgents: true, kube: nil, lost: &lost)
        let said = await eventually(5) { if case .containerGone? = orphan?.terminal.sandbox { true } else { false } }
        check(
            "restored without its container: the pane says so, nothing is started",
            said && orphan.flatMap { self.app.restoredAgentCommands[ObjectIdentifier($0.terminal)] } == nil
                && AgentSandbox.said(orphan?.terminal.sandbox ?? .none)?.text == "no container" && AgentContainers.record(for: first.path) == nil,
            "\(String(describing: orphan?.terminal.sandbox))")
        if let orphan { app.closeTabsWithoutAsking([orphan]) }

        // New Task whole, the image there: worktree, container made and started, the tab named after the branch.
        start = fake.requests.count
        let task: Tab?
        do {
            task = try await app.createTask(
                repo: repo, branch: "feat/boxed-2", base: "main", agent: .claude, task: "say hello", startAgent: false, isolation: .container)
        } catch {
            return check("New Task with Isolation = container", false, error.localizedDescription)
        }
        await app.worktrees.refresh()
        guard let task, let second = app.worktrees.worktrees.first(where: { $0.branch == "feat/boxed-2" }), let made = AgentContainers.record(for: second.path)
        else { return check("New Task makes the worktree's container", false) }
        let taskAsked = requests(from: start)
        let created = index(taskAsked, "POST", "/containers/create?name=\(made.name)")
        let started = index(taskAsked, "POST", "/containers/\(made.id)/start")
        check(
            "New Task: the container made for the new worktree, then started, then its tab",
            created != nil && started != nil && (created ?? 0) < (started ?? 0) && task.customTitle == "feat/boxed-2"
                && fake.created(made.id)?.WorkingDir == made.worktree && fake.created(made.id)?.Labels?["overterm.task"] == "feat/boxed-2"
                && task.terminal.sandbox.isolation == .container, taskAsked.joined(separator: " | "))
        let option = try? await Git.run(["config", "--get", "core.checkStat"], in: second.path, success: [0, 1])
        check("Overterm's own git there takes the container's options", option?.trimmingCharacters(in: .whitespacesAndNewlines) == "minimal")

        // The worktree removed (Finish Task's and Archive Task's removal): its container stopped and removed.
        app.closeTabsWithoutAsking(app.tabs(in: second))
        _ = await eventually(5) { self.app.tabs(in: second).isEmpty }
        start = fake.requests.count
        await app.removeWorktree(second, force: true, repo: repo, leftovers: WorktreeLeftovers.Choice())
        let removal = requests(from: start)
        check(
            "the worktree removed: its container stopped and removed, its record and git options with it",
            !FileManager.default.fileExists(atPath: made.worktree) && fake.summary(made.id) == nil
                && index(removal, "DELETE", "/containers/\(made.id)") != nil && AgentContainerStore().load().isEmpty
                && !ContainerWorktrees.shared.all.contains(made.worktree)
                && !FileManager.default.fileExists(atPath: AgentContainers.mcpFolder(made.name).deletingLastPathComponent().path),
            removal.joined(separator: " | "))

        await app.removeWorktree(first, force: true, repo: repo, leftovers: WorktreeLeftovers.Choice())
        if let mainTab { app.closeTabsWithoutAsking([mainTab]) }
        if let wasShowing, app.store.showingOverlay != wasShowing { app.showOverlay(wasShowing) }
    }
}
#endif
