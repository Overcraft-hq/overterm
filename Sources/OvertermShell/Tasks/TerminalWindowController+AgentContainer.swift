import AppKit
import Combine
import Overterm
import OvertermDocker

/// A task's worktree was made, but its container's tab wasn't opened: said
/// with where the worktree is, since New Task's sheet is done with it.
package struct AgentContainerNotOpened: LocalizedError {
    package var worktree: URL
    package var reason: String
    /// The image isn't built on the engine: Build Image… is offered.
    package var imageMissing = false

    package var errorDescription: String? {
        "The worktree is at \(worktree.path), but its container wasn’t opened: \(reason) Open in Container on the worktree tries again."
    }
}

/// An agent's container as a tab (docs/architecture.md, Agent containers,
/// "As a task"): the image's build typed into a tab, New Task's and Open in
/// Container's order — image, container, tab —, the pane whose shell is a
/// `docker exec` into it, a split in the same container, a restore that
/// attaches again, and the container's end with its worktree's.
extension TerminalWindowController {
    /// The engine agent containers are made on: Docker's page's when it is
    /// connected, else one for the same endpoint. Nil with Docker off.
    package static var agentContainerEngine: DockerEngine? {
        guard Settings.shared.dockerEnabled else { return nil }
        if let engine = DockerModel.shared.engine { return engine }
        return AppEnvironment.dockerEndpoint(setting: Settings.shared.dockerEndpoint, context: Settings.shared.dockerContext).map {
            DockerEngine(endpoint: $0)
        }
    }

    /// What New Task is told of Docker, asked as its sheet opens.
    package static func agentContainerOffer() async -> AgentContainerOffer.Docker {
        guard Settings.shared.dockerEnabled else { return .off }
        return await AgentContainers.offer(on: agentContainerEngine)
    }

    // MARK: The image

    /// Build Image…: `docker build` of the bundled context in a tab, by
    /// Docker's command path — a person sees it and can run it again; a
    /// scenario records it. Whether it was handed over.
    @discardableResult
    package func buildAgentContainerImage() -> Bool {
        guard let context = AgentContainers.buildContext, FileManager.default.fileExists(atPath: context.appendingPathComponent("Dockerfile").path) else {
            tell("The image’s files aren’t in this build", "Overterm’s agent-container folder (its Dockerfile) wasn’t found in the app’s Resources.")
            return false
        }
        let command = AgentContainers.buildCommand(context: context, endpoint: Self.agentContainerEngine?.endpoint ?? DockerModel.shared.endpoint)
        if let run = dockerPage.actions?.run { run(command, nil) } else { runDockerCommand(command, in: nil) }
        return true
    }

    /// Said when a task's container wasn't opened: the image's build
    /// offered where that is why.
    package func tellAgentContainerNotOpened(_ problem: AgentContainerNotOpened) {
        guard problem.imageMissing else { return tell("The container wasn’t opened", problem.localizedDescription) }
        chooseDocker(
            "The container’s image isn’t built yet",
            "The worktree is at \(problem.worktree.path). Its container needs the image \(AgentContainers.image), which this engine doesn’t have. Build Image… runs docker build in a tab — a few minutes the first time: it downloads Debian, mise and Claude Code. When it is done, choose Open in Container on the worktree.",
            ["Build Image…"]
        ) { [weak self] _ in self?.buildAgentContainerImage() }
    }

    // MARK: The tab

    /// What starts `agent` inside a container: its command (or, restored,
    /// what it goes on with: `resume`) with Settings ▸ Agents'
    /// arguments, the mode's and the task's, and the bridge by the pane's
    /// own config there. Nothing of this Mac's files is named: no hooks
    /// file, no sandbox settings (the container is the boundary).
    package func containerAgentLine(_ agent: Agent, resume: AgentBeginning? = nil, arguments: String = "", mode: String? = nil) -> String {
        let facts = AgentLaunch.Facts(arguments: Settings.shared.launchArguments(for: agent, mode: mode), serving: BrowserBridge.shared.isServing)
        var launch = AgentLaunch.make(agent, facts)
        let extra = TaskPreset.argumentsLine(arguments)
        if !extra.isEmpty { launch.arguments = (launch.arguments + " " + extra).trimmingCharacters(in: .whitespaces) }
        // Codex's own sandbox can't start in the container (bubblewrap
        // needs namespaces the container doesn't give): the container is
        // its sandbox, unless the person's arguments chose one.
        if let added = AgentContainerLaunch.added(agent, arguments: launch.arguments) {
            launch.arguments = (launch.arguments + " " + added).trimmingCharacters(in: .whitespaces)
        }
        return resume.map { AgentResume(agent: agent).command(launch, beginning: $0) } ?? agent.command(launch)
    }

    /// The line a pane in `box` runs: the exec, with `script` first inside.
    package func containerExecLine(_ box: AgentContainerPane, script: String?) -> String {
        AgentContainerSpec.execLine(
            container: box.name, worktree: box.worktree, script: script,
            passing: (BrowserBridge.shared.isServing ? [BrowserBridge.tokenVariable] : []) + Self.portVariables(of: box.worktree),
            endpoint: Self.agentContainerEngine?.endpoint ?? DockerModel.shared.endpoint,
            bridge: BrowserBridge.shared.isServing ? BrowserBridge.shared.port.map { box.network.bridge(port: Int($0)) } : nil)
    }

    /// The port block's variables (`PORT`, the range, the named ones), by
    /// name: the pane's host shell has them (`TaskPortReservations`), and
    /// the exec takes their values from it — the same numbers are published.
    package static func portVariables(of worktree: String) -> [String] {
        guard let block = TaskPortReservations.shared.block(containing: worktree) else { return [] }
        return Array(block.environment.keys).sorted()
    }

    /// The pane's facts from its container's record.
    package static func containerPane(_ record: AgentContainerRecord, agent: Agent?) -> AgentContainerPane {
        AgentContainerPane(
            name: record.name, worktree: record.worktree, image: record.image, agent: agent, identityVolume: record.identityVolume,
            ports: record.ports ?? [], network: record.networkMode, codexVolume: record.codexVolume)
    }

    /// `terminal` is a pane of `box`: its chip, its line, its MCP config
    /// in the container's folder, and the bridge told it is contained.
    package func adoptContainerPane(_ terminal: TerminalView, _ box: AgentContainerPane, line: String) {
        terminal.sandbox = .contained(box)
        terminal.containerCommand = line
        var config: URL?
        if BrowserBridge.shared.isServing, let port = BrowserBridge.shared.port {
            config = AgentContainerPanes.writeConfig(port: port, tag: terminal.processTag, into: AgentContainers.mcpFolder(box.name), network: box.network)
        }
        // The egress's forward follows the bridge's port of this launch.
        Self.installAgentContainerEgressSettings()
        if box.network.isPolicy, let record = AgentContainers.record(for: URL(fileURLWithPath: box.worktree, isDirectory: true)) {
            AgentContainers.refreshEgress(record)
        }
        AgentContainerPanes.shared.register(box, tag: terminal.processTag, config: config)
        Self.installAgentContainerStop()
        // After the pane is in a tab: a turn later.
        DispatchQueue.main.async { [weak self] in self?.startAgentContainerPorts() }
    }

    /// A new pane in `box` running `script` there. `types`: its line is
    /// typed as its shell starts — never in an isolated run, which reaches
    /// no `docker`: the line is only kept (`containerCommand`).
    package func makeContainerPane(_ box: AgentContainerPane, script: String?, types: Bool = true, fontSize: Float? = nil) -> TerminalView {
        let line = containerExecLine(box, script: script)
        let terminal = TerminalView(
            workingDirectory: box.worktree, initialInput: types && !AppEnvironment.isIsolated ? line + "\n" : nil, fontSize: fontSize)
        adoptContainerPane(terminal, box, line: line)
        return terminal
    }

    /// Open in Container: the image there, the worktree's container (the
    /// one recorded if the engine still has it, else made), started, then a
    /// tab whose shell is in it with `agent` started. Throws what stopped
    /// it, nothing half-made left unsaid.
    @discardableResult
    package func openInContainer(
        worktree: URL, task: String? = nil, agent: Agent? = .claude, startAgent: Bool = true, setup: String = "", arguments: String = "",
        mode: String? = nil, network: AgentContainerNetwork? = nil
    ) async throws -> Tab? {
        func stopped(_ reason: String, imageMissing: Bool = false) -> AgentContainerNotOpened {
            AgentContainerNotOpened(worktree: worktree, reason: reason, imageMissing: imageMissing)
        }
        if AgentSandbox.isMacOSProject(worktree) { throw stopped("a container is for Linux projects, and this is a macOS one.") }
        if let agent, !AgentContainerOffer.agents.contains(agent) { throw stopped("\(agent.productName) isn’t in the container’s image yet.") }
        guard let engine = Self.agentContainerEngine else { throw stopped("Docker is off in Settings ▸ Docker, or no engine was found.") }
        let record: AgentContainerRecord
        Self.installAgentContainerEgressSettings()
        do {
            let info = try await engine.info()
            if let refusal = AgentContainers.engineRefusal(info) { throw stopped(refusal) }
            guard AgentContainers.isBuilt(among: try await engine.images()) else {
                throw stopped("the image \(AgentContainers.image) isn’t built on this engine.", imageMissing: true)
            }
            var kept = AgentContainers.record(for: worktree)
            if let old = kept, !(try await AgentContainers.exists(old, on: engine)) {
                AgentContainers.forget(old)
                kept = nil
            }
            if let kept {
                record = kept
            } else {
                let checkout = try await AgentContainers.checkout(of: worktree)
                let branch = task ?? checkout.worktree.split(separator: "/").last.map(String.init) ?? "task"
                let taken = Set(try await engine.containers(all: true).map(\.name)).union(AgentContainerStore().load().map(\.name))
                let name = AgentContainerSpec.containerName(repository: checkout.repository, branch: branch, taken: taken)
                let block = TaskPortReservations.shared.block(containing: checkout.worktree)
                let spec = AgentContainerSpec(
                    name: name, image: AgentContainers.image, checkout: checkout, task: branch, identity: await AgentContainers.identity(of: worktree),
                    mcpFolder: AgentContainers.mcpFolder(name).path, limits: .defaults(engineCPUs: info.NCPU, engineMemory: info.MemTotal),
                    ports: block.map { Array($0.range) } ?? [], network: network ?? Settings.shared.agentContainerNetwork,
                    claudeVolume: AgentContainerSpec.claudeVolumeName(repository: checkout.repository),
                    codexVolume: AgentContainerSpec.codexVolumeName(repository: checkout.repository), owner: AgentContainers.owner)
                record = try await AgentContainers.make(spec, on: engine)
            }
            try await AgentContainers.wake(record, on: engine)
        } catch let problem as AgentContainerNotOpened {
            throw problem
        } catch {
            throw stopped(error.localizedDescription + (error.localizedDescription.hasSuffix(".") ? "" : "."))
        }
        let box = Self.containerPane(record, agent: agent)
        let script = TaskSetup.firstLine(setup: setup, agent: agent.map { containerAgentLine($0, arguments: arguments, mode: mode) })
        let terminal = makeContainerPane(box, script: script, types: startAgent, fontSize: store.selected?.terminal.inheritedSettings().fontSize)
        addTab(terminal, .folder, agent: agent, after: store.selected, in: record.worktree)
        let tab = tab(containing: terminal)
        if let agent, let tab {
            tab.paneResumes[ObjectIdentifier(terminal)] = AgentResume(agent: agent, isolation: .container)
            if startAgent { Start.shared.note(.agentTabStarted) }
        }
        return tab
    }

    /// The worktree row's Open in Container.
    package func openInContainer(_ worktree: Worktree) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                let tab = try await self.openInContainer(worktree: worktree.path, task: worktree.branch)
                if let branch = worktree.branch, tab?.customTitle == nil { tab?.customTitle = branch }
            } catch let problem as AgentContainerNotOpened {
                self.tellAgentContainerNotOpened(problem)
            } catch {
                self.tell("The container wasn’t opened", error.localizedDescription)
            }
        }
    }

    /// Whether a worktree's menu offers Open in Container: Docker on, and
    /// not a macOS project. Whether Docker answers is asked when pressed.
    package func offersContainer(_ worktree: Worktree) -> Bool {
        Settings.shared.dockerEnabled && !AgentSandbox.isMacOSProject(worktree.path)
    }

    // MARK: Splits

    /// A split of a container pane: another shell in the same container.
    package func containerSplit(of source: TerminalView, fontSize: Float?) -> TerminalView? {
        guard case .contained(var box) = source.sandbox else { return nil }
        box.agent = nil
        return makeContainerPane(box, script: nil, fontSize: fontSize)
    }

    // MARK: Restore

    /// What a saved container pane comes back as, before Docker is asked:
    /// in its worktree's recorded container, or — none recorded — said.
    package func containerRestore(_ resume: AgentResume, in path: String?) -> AgentSandbox.Launch {
        guard let path, let record = AgentContainers.record(for: URL(fileURLWithPath: path, isDirectory: true)) else {
            return .containerGone("This pane’s agent ran in a container, and none is recorded for this worktree any more.")
        }
        return .contained(Self.containerPane(record, agent: resume.agent))
    }

    /// A restored container pane attached again: its container looked up
    /// on the engine and started, then the exec typed with the agent's
    /// resume (`claude --continue`). A container that is gone, or a Docker
    /// that doesn't answer, is said on the pane and nothing is started —
    /// never the agent on this Mac instead.
    package func reattachContainerPane(_ pane: TerminalView, beginning: AgentBeginning = .last) {
        guard case .contained(let box) = pane.sandbox else { return }
        let line = containerExecLine(box, script: box.agent.map { containerAgentLine($0, resume: beginning) })
        adoptContainerPane(pane, box, line: line)
        Task { @MainActor [weak self, weak pane] in
            var gone: String?
            if let engine = Self.agentContainerEngine, let record = AgentContainers.record(for: URL(fileURLWithPath: box.worktree, isDirectory: true)) {
                do {
                    if try await AgentContainers.exists(record, on: engine) {
                        Self.installAgentContainerEgressSettings()
                        try await AgentContainers.wake(record, on: engine)
                    } else {
                        gone = "This pane’s agent ran in the container \(box.name), which no longer exists."
                        AgentContainers.forget(record)
                    }
                } catch {
                    gone = "This pane’s agent ran in the container \(box.name), and Docker didn’t answer for it (\(error.localizedDescription))."
                }
            } else {
                gone = "This pane’s agent ran in the container \(box.name), and Docker isn’t answering."
            }
            guard let self, let pane else { return }
            if let gone {
                pane.sandbox = .containerGone(gone)
                pane.containerCommand = nil
                AgentContainerPanes.shared.closed(pane.processTag)
                // The header reads the pane again.
                if let tab = self.tab(containing: pane) { tab.paneResumes[ObjectIdentifier(pane)] = nil }
                return
            }
            if AppEnvironment.isIsolated {
                self.restoredAgentCommands[ObjectIdentifier(pane)] = line + "\n"
                return
            }
            // Its shell is starting behind the pane's saved text.
            try? await Task.sleep(for: .milliseconds(800))
            pane.insertText(line)
            pane.pressReturn()
        }
    }

    // MARK: The egress

    /// What an egress is told comes from here: the allowed hosts from
    /// Settings ▸ Agents, the bridge's port of this launch — read again
    /// each time (`AgentContainerEgressFacts`), and every recorded
    /// egress's config written again when the hosts change. Once.
    package static func installAgentContainerEgressSettings() {
        AgentContainerEgressFacts.shared.update()
        guard AgentContainerEgressFacts.shared.sink == nil else { return }
        AgentContainers.allowedHosts = { AgentContainerEgressFacts.shared.now.hosts }
        AgentContainers.bridgePort = { AgentContainerEgressFacts.shared.now.port }
        AgentContainerEgressFacts.shared.sink = Settings.shared.changes.sink { keys in
            guard keys.contains("agents.containerAllowedHosts") else { return }
            MainActor.assumeIsolated {
                AgentContainerEgressFacts.shared.update()
                for record in AgentContainerStore().load() where record.egress != nil { AgentContainers.refreshEgress(record) }
            }
        }
    }

    // MARK: The end

    /// A container whose last pane closed is stopped (its next exec starts
    /// it): after a moment, and only if no pane came back to it.
    package static func installAgentContainerStop() {
        guard AgentContainerPanes.shared.lastClosed == nil else { return }
        AgentContainerPanes.shared.lastClosed = { box in
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(AppEnvironment.isIsolated ? 0.2 : 2))
                guard AgentContainerPanes.shared.count(in: box.name) == 0, let engine = agentContainerEngine,
                    let record = AgentContainers.record(for: URL(fileURLWithPath: box.worktree, isDirectory: true)), record.name == box.name
                else { return }
                // A suspended tab's, paused: woken first, then stopped.
                if (try? await engine.container(record.id))?.State.Paused == true { try? await engine.perform(.unpause, on: record.id) }
                await AgentContainers.stop(record, on: engine)
            }
        }
    }

    /// The containers of worktrees that are gone, stopped and removed with
    /// their records — after Finish Task's, Archive Task's and Clean Up's
    /// removal. One Docker couldn't be asked about is said by name.
    package func pruneAgentContainers() async {
        guard AgentContainerStore().load().contains(where: { !FileManager.default.fileExists(atPath: $0.worktree) }) else { return }
        let result = await AgentContainers.pruneGone(on: Self.agentContainerEngine)
        if !result.left.isEmpty {
            tell(
                result.left.count == 1 ? "A container wasn’t removed" : "\(result.left.count) containers weren’t removed",
                "The worktree is gone, but Docker didn’t answer for \(result.left.joined(separator: ", ")). Remove \(result.left.count == 1 ? "it" : "them") on Docker’s page when it is running."
            )
        }
    }
}

/// The allowed hosts and the bridge's port, as the egress's config is
/// written with them — kept here, behind a lock, since a config may be
/// written off the main thread.
package final class AgentContainerEgressFacts: @unchecked Sendable {
    package static let shared = AgentContainerEgressFacts()
    private let lock = NSLock()
    private var hosts = AgentContainerEgress.defaultAllowedHosts
    private var port: Int?
    var sink: AnyCancellable?

    package var now: (hosts: [String], port: Int?) { lock.withLock { (hosts, port) } }

    /// Read again from Settings and the bridge.
    @MainActor package func update() {
        let hosts = Settings.shared.agentContainerAllowedHosts
        let port = BrowserBridge.shared.isServing ? BrowserBridge.shared.port.map(Int.init) : nil
        lock.withLock {
            self.hosts = hosts
            self.port = port
        }
    }
}
