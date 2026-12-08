import Foundation

/// FLOW-G8: what removing a worktree would leave behind besides its
/// processes — its compose stack, the ports of its own Overterm keeps for
/// it (`Compose/Ports` in the support folder), its Kubernetes binding. The
/// removal's question lists them and offers each as a checkbox; the stack
/// is taken down before the files go, the records forgotten after.
/// Clean Up Merged never removes a worktree whose stack has containers: it
/// keeps it and says why, as it does for processes. Pure: the window reads
/// the facts and runs the steps (`WorktreeRemoval`).
package struct WorktreeLeftovers: Equatable, Sendable {
    /// A compose project whose folder is in the worktree.
    package struct Stack: Equatable, Sendable {
        package var name: String
        package var containers: Int
        package var running: Int

        package init(name: String, containers: Int, running: Int) {
            self.name = name
            self.containers = containers
            self.running = running
        }
    }

    /// A container of no stack here that mounts a folder in the worktree
    /// (`docker run -v "$PWD":/app`): the folder goes, it stays (DOCK-N9).
    package struct Loose: Equatable, Sendable {
        package var id: String
        package var name: String
        package var running: Bool

        package init(id: String, name: String, running: Bool) {
            self.id = id
            self.name = name
            self.running = running
        }
    }

    /// Projects with containers, running or not.
    package var stacks: [Stack]
    /// Other containers mounting its folders.
    package var containers: [Loose]
    /// The Compose project folders in it that run on ports of their own.
    package var portFolders: [String]
    /// Its Kubernetes binding, as said ("kind-dev · shop"); nil without one.
    package var binding: String?
    /// The engine `containers` were listed on (`DockerEndpoint.identity`):
    /// they are removed only on that one.
    package var engine: String?

    package init(stacks: [Stack] = [], portFolders: [String] = [], binding: String? = nil, containers: [Loose] = [], engine: String? = nil) {
        self.stacks = stacks.filter { $0.containers > 0 }
        self.containers = containers
        self.engine = engine
        self.portFolders = portFolders
        self.binding = binding
    }

    package var isEmpty: Bool { stacks.isEmpty && portFolders.isEmpty && binding == nil && containers.isEmpty }
    package var stackUp: Bool { stacks.contains { $0.running > 0 } }
    /// Overterm's own records for it, nothing of Docker's.
    package var hasRecords: Bool { !portFolders.isEmpty || binding != nil }

    /// "“shop” — 2 of 3 containers running", for a stack.
    package static func said(_ stack: Stack) -> String {
        let count = stack.containers == 1 ? "1 container" : "\(stack.containers) containers"
        let state =
            stack.running == 0
            ? "\(count), stopped" : stack.running == stack.containers ? "\(count), running" : "\(stack.running) of \(count) running"
        return "Compose project “\(stack.name)” — \(state)"
    }

    /// What the removal's question says, a line each.
    package var lines: [String] {
        stacks.map { "• " + Self.said($0) }
            + containers.map { "• Container “\($0.name)” — \($0.running ? "running" : "stopped"), mounting a folder in it" }
            + (portFolders.isEmpty ? [] : ["• Ports of its own (Up on Free Ports), kept in Overterm’s folder"])
            + (binding.map { ["• Kubernetes binding — \($0)"] } ?? [])
    }

    /// The paragraph under the question; empty when there is nothing.
    package var paragraph: String {
        isEmpty ? "" : "It also has:\n" + lines.joined(separator: "\n")
    }

    /// Why Clean Up Merged keeps it, or nil: never removed under a stack —
    /// Remove Worktree… offers to take it down.
    package var keptReason: String? {
        guard let first = stacks.first else {
            guard let container = containers.first else { return nil }
            return containers.count == 1
                ? "its container “\(container.name)” mounts a folder in it" : "\(containers.count) containers mount folders in it"
        }
        let name = stacks.count == 1 ? "its stack “\(first.name)”" : "its \(stacks.count) compose projects"
        return stackUp ? "\(name) \(stacks.count == 1 ? "is" : "are") up" : "\(name) \(stacks.count == 1 ? "has" : "have") stopped containers"
    }

    // MARK: The checkboxes

    package enum Box: String, CaseIterable, Sendable {
        case stack, volumes, containers, ports, binding
    }

    /// The boxes the question shows, each with its title and whether it
    /// starts ticked: the stack's down and the records' forgetting are what
    /// the removal is for; the volumes only when asked.
    package var boxes: [(box: Box, title: String, ticked: Bool)] {
        var boxes: [(Box, String, Bool)] = []
        if !stacks.isEmpty {
            boxes.append((.stack, stacks.count == 1 ? "Also bring its stack down (docker compose down)" : "Also bring its \(stacks.count) stacks down (docker compose down)", true))
            boxes.append((.volumes, "…and remove its volumes too", false))
        }
        if !containers.isEmpty {
            let title =
                containers.count == 1
                ? "Also remove the container “\(containers[0].name)” mounting it (docker rm -f)"
                : "Also remove the \(containers.count) containers mounting it (docker rm -f)"
            boxes.append((.containers, title, true))
        }
        if !portFolders.isEmpty { boxes.append((.ports, "Forget its ports of its own", true)) }
        if let binding { boxes.append((.binding, "Remove its Kubernetes binding (\(binding))", true)) }
        return boxes
    }

    /// What the ticked boxes ask for.
    package func choice(ticked: Set<Box>) -> Choice {
        let down = ticked.contains(.stack) ? stacks.map(\.name) : []
        return Choice(
            takeDown: down, volumes: !down.isEmpty && ticked.contains(.volumes), forgetPorts: ticked.contains(.ports) ? portFolders : [],
            unbind: binding != nil && ticked.contains(.binding), removeContainers: ticked.contains(.containers) ? containers : [],
            engine: engine)
    }

    /// What a removal does besides `git worktree remove`.
    package struct Choice: Equatable, Sendable {
        /// Compose projects taken down first, by name.
        package var takeDown: [String] = []
        /// `down --volumes`.
        package var volumes = false
        /// Port overrides forgotten after, by folder.
        package var forgetPorts: [String] = []
        package var unbind = false
        /// Containers mounting its folders, removed first, by their Id.
        package var removeContainers: [Loose] = []
        /// The engine they were listed on.
        package var engine: String?

        package init(
            takeDown: [String] = [], volumes: Bool = false, forgetPorts: [String] = [], unbind: Bool = false, removeContainers: [Loose] = [],
            engine: String? = nil
        ) {
            self.takeDown = takeDown
            self.volumes = volumes
            self.forgetPorts = forgetPorts
            self.unbind = unbind
            self.removeContainers = removeContainers
            self.engine = engine
        }

        /// Why its containers can't be removed now, nil when they can: the
        /// engine connected at the button isn't the one they were listed
        /// on, or it now asks more than the question did (production,
        /// read-only). Nothing is removed then.
        package func containerRefusal(engineNow: String?, asksNothing: Bool) -> String? {
            guard !removeContainers.isEmpty else { return nil }
            guard let engine, engine == engineNow else {
                return "Docker is connected to another engine than the one its containers were listed on. Nothing was removed."
            }
            guard asksNothing else {
                return "Its engine now asks before removing containers (production or read-only). Nothing was removed; remove them on Docker’s page."
            }
            return nil
        }

        package static let none = Choice()
        package var isEmpty: Bool { takeDown.isEmpty && forgetPorts.isEmpty && !unbind && removeContainers.isEmpty }
        /// The down's words after `compose -p <name>`.
        package var downVerb: [String] { volumes ? ["down", "--volumes"] : ["down"] }
    }

    /// The folders among `folders` that are `checkout` or inside it, both
    /// as real paths.
    package static func within(_ checkout: String, _ folders: some Sequence<String>) -> [String] {
        let root = checkout.hasSuffix("/") ? String(checkout.dropLast()) : checkout
        return folders.filter { $0 == root || $0.hasPrefix(root + "/") }.sorted()
    }

    /// Whether a bind mount's source is in the checkout: Docker Desktop
    /// says a Mac folder as it is, or under `/host_mnt`; `paths` are the
    /// checkout as given and as its real path.
    package static func mounts(_ source: String, in paths: [String]) -> Bool {
        var source = source
        if source.hasPrefix("/host_mnt/") { source = String(source.dropFirst("/host_mnt".count)) }
        return paths.contains { !within($0, [source]).isEmpty }
    }
}

/// The removal's order: each stack down first — while its files are still
/// there, and a failure stops everything, nothing removed —, then the
/// worktree, then Overterm's records for it, only once the folder is gone.
package enum WorktreeRemoval {
    package enum Failure: Error, Equatable {
        /// A stack's down failed: the worktree is still there.
        case stack(String, String)
        /// A container's removal failed: the worktree is still there.
        case container(String, String)
        /// `git worktree remove` failed; the stacks named were taken down.
        case worktree(Error)

        package static func == (a: Failure, b: Failure) -> Bool {
            switch (a, b) {
            case (.stack(let x, let y), .stack(let z, let w)): x == z && y == w
            case (.container(let x, let y), .container(let z, let w)): x == z && y == w
            case (.worktree(let x), .worktree(let y)): x.localizedDescription == y.localizedDescription
            default: false
            }
        }
    }

    @MainActor
    package static func run(
        _ choice: WorktreeLeftovers.Choice, down: (String, [String]) async throws -> Void, remove: () async throws -> Void,
        forget: (String) -> Void, unbind: () -> Void, removeContainer: (WorktreeLeftovers.Loose) async throws -> Void = { _ in }
    ) async throws(Failure) {
        for name in choice.takeDown {
            do { try await down(name, choice.downVerb) } catch { throw .stack(name, error.localizedDescription) }
        }
        for container in choice.removeContainers {
            do { try await removeContainer(container) } catch { throw .container(container.name, error.localizedDescription) }
        }
        do { try await remove() } catch { throw .worktree(error) }
        for folder in choice.forgetPorts { forget(folder) }
        if choice.unbind { unbind() }
    }
}
