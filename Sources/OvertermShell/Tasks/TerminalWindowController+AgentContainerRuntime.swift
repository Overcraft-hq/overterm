import AppKit
import Overterm
import OvertermDocker

/// An agent's container while its tabs are open (docs/architecture.md,
/// Agent containers, "While it runs"): its published ports read from the
/// inside and shown as the pane's pills, its processes in Tab Info by
/// `docker top`, Suspend Tab as `docker pause`, and the launch's sweep of
/// what a crash left.
extension TerminalWindowController {
    // MARK: The launch sweep

    /// At launch, outside an isolated run: the containers whose worktree is
    /// gone and those this app made and never recorded, removed
    /// (`AgentContainers.sweepAtLaunch`) — only where it has ever made one,
    /// and only its own (the owner label). Docker not answering waits for
    /// the next launch.
    package static func sweepAgentContainersAtLaunch() {
        guard Settings.shared.dockerEnabled, FileManager.default.fileExists(atPath: AgentContainers.folder.path) else { return }
        Task { @MainActor in await AgentContainers.sweepAtLaunch(on: agentContainerEngine) }
    }

    // MARK: Ports

    /// How often a container's listeners are read while one of this
    /// window's panes is in it and it publishes ports.
    package static var agentContainerPortsInterval: Duration { AppEnvironment.isIsolated ? .milliseconds(500) : .seconds(5) }

    /// The window's contained panes that publish ports, by container.
    package func publishingContainerPanes() -> [String: AgentContainerPane] {
        var boxes: [String: AgentContainerPane] = [:]
        for tab in store.liveTabs {
            for pane in tab.terminals {
                if case .contained(let box) = pane.sandbox, !box.ports.isEmpty { boxes[box.name] = box }
            }
        }
        return boxes
    }

    /// Reads each publishing container's listeners now and then while one
    /// of this window's panes is in it; ends when none is.
    package func startAgentContainerPorts() {
        guard agentContainerPortsLoop == nil, !publishingContainerPanes().isEmpty else { return }
        agentContainerPortsLoop = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                let boxes = self.publishingContainerPanes()
                if boxes.isEmpty {
                    self.agentContainerPortsLoop = nil
                    self.agentContainerListening = [:]
                    self.applyAgentContainerPorts()
                    return
                }
                // A hidden window's pills aren't looked at.
                if self.window?.occlusionState.contains(.visible) != false || AppEnvironment.isIsolated {
                    await self.readAgentContainerPorts(boxes)
                }
                try? await Task.sleep(for: Self.agentContainerPortsInterval)
            }
        }
    }

    /// One read of each container's `/proc/net/tcp*`: what of its published
    /// ports something listens on, reachable or only on its own loopback.
    package func readAgentContainerPorts(_ boxes: [String: AgentContainerPane]) async {
        guard let engine = Self.agentContainerEngine else { return }
        var read: [String: AgentContainerPortRead] = [:]
        for (name, box) in boxes {
            guard let record = AgentContainerStore().load().first(where: { $0.name == name }),
                let result = try? await engine.exec(record.id, AgentContainerListening.command, limit: 512 << 10, timeout: .seconds(3)),
                result.exitCode == 0
            else { continue }
            let listeners = AgentContainerListening.parse(result.stdout)
            read[name] = AgentContainerPortRead(
                reachable: AgentContainerListening.reachable(listeners, published: box.ports),
                loopbackOnly: AgentContainerListening.loopbackOnly(listeners, published: box.ports))
        }
        if read != agentContainerListening {
            agentContainerListening = read
            applyAgentContainerPorts()
        }
    }

    /// A contained pane's pills: the published ports its container listens
    /// on, reachable at the same number on this Mac.
    package func agentContainerPorts(of pane: TerminalView) -> [ListeningPort] {
        guard case .contained(let box) = pane.sandbox, let read = agentContainerListening[box.name] else { return [] }
        return read.reachable.map { ListeningPort(pid: 0, process: box.name, port: $0, address: "127.0.0.1", container: box.name) }
    }

    /// Into the tabs: each contained pane's pills, and the tab's container
    /// ports (Tab Info, the browser column, the tab list).
    package func applyAgentContainerPorts() {
        for tab in store.tabs where tab.terminals.contains(where: { $0.sandbox.isolation == .container }) {
            mergeAgentContainerPanePorts(tab)
            updateContainerPorts(of: tab)
        }
    }

    /// The light tick's pane ports with the contained panes' added.
    package func mergeAgentContainerPanePorts(_ tab: Tab) {
        var byPane = tab.panePorts
        for pane in tab.terminals where pane.sandbox.isolation == .container {
            let key = ObjectIdentifier(pane)
            let own = (byPane[key] ?? []).filter { $0.container == nil || !AgentContainerPanes.shared.isAgentContainer($0.container ?? "") }
            let ports = own + agentContainerPorts(of: pane)
            byPane[key] = ports.isEmpty ? nil : ports
        }
        if tab.panePorts != byPane { tab.panePorts = byPane }
    }

    /// The tab's agent containers' reachable ports, once each.
    package func agentContainerPorts(of tab: Tab) -> [ListeningPort] {
        var seen = Set<String>()
        return tab.terminals.flatMap { agentContainerPorts(of: $0) }.filter { seen.insert($0.id).inserted }
    }

    // MARK: Tab Info's processes

    /// `docker top` of each container the tab's panes are in: what runs
    /// there, which this Mac's process tree doesn't hold.
    package func agentContainerTops(of tab: Tab) async -> [AgentContainerTop] {
        var boxes: [AgentContainerPane] = []
        for pane in tab.terminals {
            if case .contained(let box) = pane.sandbox, !boxes.contains(where: { $0.name == box.name }) { boxes.append(box) }
        }
        guard !boxes.isEmpty else { return [] }
        guard let engine = Self.agentContainerEngine else {
            return boxes.map { AgentContainerTop(container: $0.name, processes: [], problem: "Docker isn't answering.") }
        }
        var tops: [AgentContainerTop] = []
        for box in boxes {
            guard let record = AgentContainerStore().load().first(where: { $0.name == box.name }) else {
                tops.append(AgentContainerTop(container: box.name, processes: [], problem: "No record of this container."))
                continue
            }
            do {
                let top = try await engine.top(record.id)
                tops.append(AgentContainerTop(container: box.name, titles: top.titles, rows: top.processes))
            } catch {
                tops.append(AgentContainerTop(container: box.name, processes: [], problem: error.localizedDescription))
            }
        }
        return tops
    }

    // MARK: Suspend as pause

    /// Suspend or Resume of `panes`: a container whose every pane is now
    /// suspended is paused (`docker pause` — its processes frozen in the
    /// VM, which SIGSTOP on this Mac's `docker` doesn't reach); one with a
    /// pane back is unpaused.
    package func suspendAgentContainers(of panes: [TerminalView], suspended: Bool) {
        let tags = panes.filter { $0.sandbox.isolation == .container }.map(\.processTag)
        guard !tags.isEmpty else { return }
        let change = AgentContainerPanes.shared.suspension(of: tags, suspended: suspended)
        guard !change.pause.isEmpty || !change.unpause.isEmpty else { return }
        Task { @MainActor in
            guard let engine = Self.agentContainerEngine else { return }
            let records = AgentContainerStore().load()
            for name in change.unpause {
                guard let record = records.first(where: { $0.name == name }) else { continue }
                try? await engine.perform(.unpause, on: record.id)
            }
            for name in change.pause {
                guard let record = records.first(where: { $0.name == name }) else { continue }
                try? await engine.perform(.pause, on: record.id)
            }
        }
    }
}

/// What a container's listeners were at the last read: published ports the
/// Mac reaches, and published ones bound only to the container's loopback.
package struct AgentContainerPortRead: Equatable {
    package var reachable: [Int]
    package var loopbackOnly: [Int]
}
