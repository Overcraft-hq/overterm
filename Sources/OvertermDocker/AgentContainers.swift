import CryptoKit
import Foundation

/// The Engine API's calls for an agent's container (`AgentContainerSpec`).
extension DockerEngine {
    /// Made, never started; returns its id. The spec's refusal throws
    /// before anything is asked.
    package func create(agentContainer spec: AgentContainerSpec) async throws -> String {
        struct Created: Decodable { var Id: String }
        let body = try spec.createBody()
        let response = try await send(.POST, "/containers/create", ["name": spec.name], body: body, headers: [("Content-Type", "application/json")])
        return try JSONDecoder().decode(Created.self, from: response.body).Id
    }

    package func start(agentContainer id: String) async throws { try await perform(.start, on: id) }

    package func stop(agentContainer id: String) async throws { try await perform(.stop, on: id) }

    /// With its anonymous volumes; gone already is no failure.
    package func remove(agentContainer id: String) async throws {
        do {
            try await remove(container: id, force: true, volumes: true)
        } catch let error as DockerError where error.status == 404 {}
    }
}

/// One agent container Overterm made, as its record keeps it: what Git and
/// the page need without asking the engine.
package struct AgentContainerRecord: Codable, Equatable, Sendable {
    package var name: String
    package var id: String
    package var worktree: String
    package var repository: String
    package var image: String
    package var task: String
    package var created: Date
    /// Claude Code's identity volume, when it was made with one; nil for a
    /// container made before (its sign-in goes with it).
    package var identityVolume: String?
    /// The ports published at the same number on the Mac (its port block).
    package var ports: [Int]?
    /// Its network; nil for open (a container made before the choice).
    package var network: AgentContainerNetwork?
    /// Its egress container's id, behind a policy network.
    package var egress: String?
    /// Codex's identity volume, when it was made with one.
    package var codexVolume: String?

    /// `created` to the second, as the file keeps it.
    package init(
        name: String, id: String, worktree: String, repository: String, image: String, task: String, created: Date = Date(),
        identityVolume: String? = nil, ports: [Int]? = nil, network: AgentContainerNetwork? = nil, egress: String? = nil, codexVolume: String? = nil
    ) {
        self.name = name
        self.id = id
        self.worktree = worktree
        self.repository = repository
        self.image = image
        self.task = task
        self.created = Date(timeIntervalSince1970: created.timeIntervalSince1970.rounded(.down))
        self.identityVolume = identityVolume
        self.ports = ports
        self.network = network == .open ? nil : network
        self.egress = egress
        self.codexVolume = codexVolume
    }

    /// Its network as the chip says it.
    package var networkMode: AgentContainerNetwork { network ?? .open }

    /// Its egress as it was made (the config folder by its name), behind a
    /// policy network; nil when open.
    package func egressSpec(in folder: URL = AgentContainers.folder) -> AgentEgressSpec? {
        guard networkMode.isPolicy else { return nil }
        return AgentEgressSpec(
            agent: name, image: image, mode: networkMode, ports: ports ?? [], configFolder: AgentContainers.egressFolder(name, in: folder).path)
    }
}

/// The records, `agent-containers/containers.json` in the support folder
/// (an isolated run's own), 0600. The truth for `ContainerWorktrees`: which
/// worktrees have a container is decided here, never by asking Docker on
/// each git call.
package struct AgentContainerStore: Sendable {
    package let file: URL

    package init(folder: URL = AgentContainers.folder) {
        file = folder.appendingPathComponent("containers.json")
    }

    package func load() -> [AgentContainerRecord] {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return UnreadableFile.read([AgentContainerRecord].self, from: file, decoder: decoder) ?? []
    }

    package func save(_ records: [AgentContainerRecord]) throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(records.sorted { $0.name < $1.name }).write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}

/// Making, starting, stopping and removing an agent's container, and
/// keeping its record and `ContainerWorktrees` in step. Not offered in New
/// Task yet (the Isolation choice): this is what it will call.
package enum AgentContainers {
    /// `agent-containers` in the support folder: the records, and each
    /// container's own folder (`<name>/mcp`).
    package static var folder: URL { AppEnvironment.supportDirectory.appendingPathComponent("agent-containers", isDirectory: true) }

    /// The image Overterm's Dockerfile builds (`Resources/agent-container`),
    /// locally, never pushed. `:2` made `~/.claude` the agent's, for the
    /// identity volume to take its owner from; `:3` added Codex (and its
    /// `~/.codex`) and the egress's script.
    package static let image = "overterm/agent:3"

    /// This app's mark on what it makes (`AgentContainerSpec.ownerLabel`):
    /// its support folder, hashed — Overterm and Overterm Dev, or an
    /// isolated run, never sweep each other's containers.
    package static var owner: String { owner(of: AppEnvironment.supportDirectory.path) }

    package static func owner(of folder: String) -> String {
        SHA256.hash(data: Data(folder.utf8)).prefix(6).map { String(format: "%02x", $0) }.joined()
    }

    /// The image's build context in the app: its Dockerfile and gitconfig.
    package static var buildContext: URL? { Bundle.main.resourceURL?.appendingPathComponent("agent-container", isDirectory: true) }

    /// The egress's config folder on the host (`<name>/egress`).
    package static func egressFolder(_ name: String, in folder: URL = folder) -> URL {
        folder.appendingPathComponent(name, isDirectory: true).appendingPathComponent("egress", isDirectory: true)
    }

    /// Build Image…: `docker build` of the bundled context, typed into a
    /// tab where the person sees it work (it downloads Debian, mise and
    /// Claude Code) — never run by Overterm itself. Pure.
    package static func buildCommand(context: URL, endpoint: DockerEndpoint? = nil) -> String {
        DockerCommands.prefix(for: endpoint) + "docker build -t \(DockerCommands.quote(image)) \(AgentContainerSpec.quote(context.path))"
    }

    /// Whether `image` is among the engine's images, by its tag. Pure.
    package static func isBuilt(_ image: String = image, among images: [ImageSummary]) -> Bool {
        images.contains { $0.tags.contains(image) }
    }

    /// What New Task is told of Docker (`AgentContainerOffer.Docker`):
    /// asked of `engine` now.
    package static func offer(on engine: DockerEngine?) async -> AgentContainerOffer.Docker {
        guard let engine, let info = try? await engine.info() else { return .notAnswering }
        if let refusal = engineRefusal(info) { return .refused(refusal) }
        guard let images = try? await engine.images() else { return .notAnswering }
        return .ready(imageBuilt: isBuilt(among: images))
    }

    /// The record of `worktree`'s container, if one is kept.
    package static func record(for worktree: URL, store: AgentContainerStore = AgentContainerStore()) -> AgentContainerRecord? {
        let path = FileTreeModel.realPath(worktree)
        return store.load().first { $0.worktree == path || $0.worktree == worktree.standardizedFileURL.path }
    }

    /// Whether the engine still has `record`'s container.
    package static func exists(_ record: AgentContainerRecord, on engine: DockerEngine) async throws -> Bool {
        try await engine.containers(all: true).contains { $0.id == record.id || $0.name == record.name }
    }

    /// The record dropped without the engine (its container is gone, or
    /// its worktree is and Docker isn't answering): the file, the
    /// worktree's git options, the container's own folder.
    package static func forget(_ record: AgentContainerRecord, store: AgentContainerStore = AgentContainerStore(), registry: ContainerWorktrees = .shared) {
        let left = store.load().filter { $0.name != record.name }
        try? store.save(left)
        if !left.contains(where: { $0.worktree == record.worktree }) { registry.unregister(record.worktree) }
        removeFolder(of: record.name, in: store.file.deletingLastPathComponent())
    }

    /// `<agent-containers>/<name>`, only ever a folder of that name there.
    private static func removeFolder(of name: String, in folder: URL) {
        guard AgentContainerSpec.isName(name) else { return }
        try? FileManager.default.removeItem(at: folder.appendingPathComponent(name, isDirectory: true))
    }

    /// The containers whose worktree is gone (Finish Task, Archive Task,
    /// Clean Up, a removal): each stopped and removed, its record and
    /// folder with it. With no engine, or one that refuses, the record
    /// still goes — the worktree is gone — and the container's name is
    /// returned to be said. Returns (removed, left on the engine).
    @discardableResult
    package static func pruneGone(
        on engine: DockerEngine?, store: AgentContainerStore = AgentContainerStore(), registry: ContainerWorktrees = .shared
    ) async -> (removed: [String], left: [String]) {
        var removed: [String] = []
        var left: [String] = []
        for record in store.load() where !FileManager.default.fileExists(atPath: record.worktree) {
            do {
                guard let engine else { throw AgentContainerError("Docker isn't answering.") }
                await stop(record, on: engine)
                try await remove(record, on: engine, store: store, registry: registry)
                removeFolder(of: record.name, in: store.file.deletingLastPathComponent())
                removed.append(record.name)
            } catch {
                forget(record, store: store, registry: registry)
                left.append(record.name)
            }
        }
        return (removed, left)
    }

    /// The container's MCP folder on the host.
    package static func mcpFolder(_ name: String, in folder: URL = folder) -> URL {
        folder.appendingPathComponent(name, isDirectory: true).appendingPathComponent("mcp", isDirectory: true)
    }

    /// Stage 1 is Docker Desktop's: its VirtioFS, `host.docker.internal`
    /// and the ownership the spikes saw. Another engine is said, not tried.
    /// Pure.
    package static func engineRefusal(_ info: EngineInfo) -> String? {
        if info.OSType.map({ $0 != "linux" }) == true { return "Agent containers are Linux containers; this engine runs \(info.OSType ?? "")." }
        guard info.OperatingSystem?.contains("Docker Desktop") == true else {
            return "Agent containers need Docker Desktop for now (this engine is \(info.OperatingSystem ?? "unknown"))."
        }
        return nil
    }

    /// What the records say now, into `ContainerWorktrees` (at launch).
    package static func loadRecords(_ store: AgentContainerStore = AgentContainerStore()) {
        ContainerWorktrees.shared.replace(with: store.load().map(\.worktree))
    }

    /// What git says of `worktree`, and what is there.
    package static func checkout(of worktree: URL) async throws -> AgentContainerSpec.Checkout {
        let out = try await Git.run(["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir"], in: worktree)
        let lines = out.split(separator: "\n").map(String.init)
        guard lines.count == 3 else { throw AgentContainerError("git didn't say where \(worktree.path)'s repository is.") }
        let real = lines.map { FileTreeModel.realPath(URL(fileURLWithPath: $0)) }
        let fm = FileManager.default
        var isFolder: ObjCBool = false
        func folder(_ path: String) -> Bool { fm.fileExists(atPath: path, isDirectory: &isFolder) && isFolder.boolValue }
        return AgentContainerSpec.Checkout(
            worktree: real[0], gitDir: real[1], commonDir: real[2], hasWorktreesFolder: folder(real[2] + "/worktrees"),
            hasModulesFolder: folder(real[2] + "/modules"))
    }

    /// The host's git identity for `worktree`, if it has one.
    package static func identity(of worktree: URL) async -> AgentContainerSpec.Identity? {
        let name = try? await Git.run(["config", "user.name"], in: worktree, success: [0, 1])
        let email = try? await Git.run(["config", "user.email"], in: worktree, success: [0, 1])
        let trimmedName = name?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let trimmedEmail = email?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return trimmedName.isEmpty || trimmedEmail.isEmpty ? nil : .init(name: trimmedName, email: trimmedEmail)
    }

    /// What every read-only file mount needs there before the create: an
    /// empty `hooks/` or `info/` would otherwise be the agent's to make (a
    /// hook the host runs), and a missing `config.worktree` too (read once
    /// `extensions.worktreeConfig` is on). Empty ones change nothing for
    /// git. `config`, `commondir`, `gitdir` and the worktree's `.git` must
    /// be plain files already: a link is refused.
    package static func prepare(_ checkout: AgentContainerSpec.Checkout) throws {
        let fm = FileManager.default
        for name in ["hooks", "info"] {
            let path = checkout.commonDir + "/" + name
            if !fm.fileExists(atPath: path) { try fm.createDirectory(atPath: path, withIntermediateDirectories: false) }
        }
        let worktreeConfig = checkout.gitDir + "/config.worktree"
        if !fm.fileExists(atPath: worktreeConfig) { fm.createFile(atPath: worktreeConfig, contents: Data()) }
        var files = [checkout.commonDir + "/config", worktreeConfig]
        if checkout.isLinked { files += [checkout.gitDir + "/commondir", checkout.gitDir + "/gitdir", checkout.worktree + "/.git"] }
        for file in files {
            let type = (try? fm.attributesOfItem(atPath: file))?[.type] as? FileAttributeType
            guard type == .typeRegular else { throw AgentContainerError("\(file) isn't a plain file; the container isn't made.") }
        }
    }

    /// Made on `engine` — checked, its folders prepared, recorded, and its
    /// worktree's git given the options — never started. Returns the record.
    @discardableResult
    package static func make(
        _ spec: AgentContainerSpec, on engine: DockerEngine, store: AgentContainerStore = AgentContainerStore(),
        registry: ContainerWorktrees = .shared
    ) async throws -> AgentContainerRecord {
        if let refusal = spec.refusal { throw AgentContainerError(refusal) }
        if let refusal = engineRefusal(try await engine.info()) { throw AgentContainerError(refusal) }
        try prepare(spec.checkout)
        if let mcp = spec.mcpFolder {
            try FileManager.default.createDirectory(atPath: mcp, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        }
        // Behind a policy: its egress's config, network and container first —
        // the agent's container is made on that network.
        let egress = spec.network.isPolicy ? AgentEgressSpec(for: spec, configFolder: egressFolder(spec.name, in: store.file.deletingLastPathComponent()).path) : nil
        if let refusal = egress?.refusal { throw AgentContainerError(refusal) }
        // Recorded before the create: a container made and not recorded
        // would have the host's git without the options.
        registry.register(spec.checkout.worktree)
        let id: String
        var egressID: String?
        do {
            if let egress {
                try egress.writeConfig(allow: allowedHosts(), bridgePort: bridgePort())
                _ = try await engine.create(egressNetwork: egress)
                egressID = try await engine.create(egress: egress)
            }
            id = try await engine.create(agentContainer: spec)
        } catch {
            if let egress { await removeEgress(egress, id: egressID, on: engine) }
            if !store.load().contains(where: { $0.worktree == spec.checkout.worktree }) { registry.unregister(spec.checkout.worktree) }
            throw error
        }
        let record = AgentContainerRecord(
            name: spec.name, id: id, worktree: spec.checkout.worktree, repository: spec.checkout.repository, image: spec.image, task: spec.task,
            identityVolume: spec.claudeVolume, ports: spec.ports.isEmpty ? nil : spec.ports, network: spec.network, egress: egressID,
            codexVolume: spec.codexVolume)
        var records = store.load().filter { $0.name != spec.name }
        records.append(record)
        try store.save(records)
        return record
    }

    /// Removed from the engine, then its record and its worktree's options
    /// (the worktree's removal, Clean Up).
    package static func remove(
        _ record: AgentContainerRecord, on engine: DockerEngine, store: AgentContainerStore = AgentContainerStore(),
        registry: ContainerWorktrees = .shared
    ) async throws {
        try await engine.remove(agentContainer: record.id)
        if let egress = record.egressSpec(in: store.file.deletingLastPathComponent()) { await removeEgress(egress, id: record.egress, on: engine) }
        let left = store.load().filter { $0.name != record.name }
        try store.save(left)
        if !left.contains(where: { $0.worktree == record.worktree }) { registry.unregister(record.worktree) }
    }
}

// MARK: The egress

extension AgentContainers {
    /// What the egress is told of the world, read where it is written:
    /// `agents.containerAllowedHosts` and the bridge's port now. The app
    /// sets them (`AgentContainers.allowedHosts = …`); a test passes its own.
    nonisolated(unsafe) package static var allowedHosts: @Sendable () -> [String] = { AgentContainerEgress.defaultAllowedHosts }
    nonisolated(unsafe) package static var bridgePort: @Sendable () -> Int? = { nil }

    /// The egress's container and network gone; gone already is no failure.
    package static func removeEgress(_ egress: AgentEgressSpec, id: String?, on engine: DockerEngine) async {
        try? await engine.remove(agentContainer: id ?? egress.name)
        if id != nil { try? await engine.remove(agentContainer: egress.name) }
        try? await engine.remove(network: egress.network)
    }

    /// Its config written again (the allow list or the bridge's port moved);
    /// the egress reads it at its next connection.
    package static func refreshEgress(_ record: AgentContainerRecord, in folder: URL = folder) {
        guard let egress = record.egressSpec(in: folder) else { return }
        try? egress.writeConfig(allow: allowedHosts(), bridgePort: bridgePort())
    }
}

// MARK: Waking, the launch sweep

extension AgentContainers {
    /// A record's containers running again: its egress first (a policy
    /// container's only way out and in), its config brought up to date,
    /// then the agent's.
    package static func wake(_ record: AgentContainerRecord, on engine: DockerEngine, in folder: URL = folder) async throws {
        if let egress = record.egress {
            refreshEgress(record, in: folder)
            try await wake(egress, on: engine)
        }
        try await wake(record.id, on: engine)
    }

    /// Both stopped: the agent's, then its egress.
    package static func stop(_ record: AgentContainerRecord, on engine: DockerEngine) async {
        try? await engine.stop(agentContainer: record.id)
        if let egress = record.egress { try? await engine.stop(agentContainer: egress) }
    }

    /// Running again: a paused one (a suspended tab's, left so at a quit)
    /// unpaused, else started — `start` refuses a paused container.
    package static func wake(_ id: String, on engine: DockerEngine) async throws {
        if (try? await engine.container(id))?.State.Paused == true {
            try await engine.perform(.unpause, on: id)
        } else {
            try await engine.start(agentContainer: id)
        }
    }

    /// What the launch sweep does with the engine's list: the containers
    /// this app made (its `owner` label) that no record wants — none
    /// names them, or the one that does has lost its worktree — removed.
    /// Another app's, an unlabelled one, a record whose container is gone:
    /// left. Pure.
    package static func leftovers(
        _ listed: [ContainerSummary], records: [AgentContainerRecord], owner: String, worktreeExists: (String) -> Bool
    ) -> [ContainerSummary] {
        listed.filter { container in
            let labels = container.labels
            guard labels[AgentContainerSpec.ownerLabel] == owner else { return false }
            // An egress: the agent's container it serves, by its record.
            if let agent = labels[AgentEgressSpec.label] {
                guard let record = records.first(where: { $0.name == agent }) else { return true }
                return !worktreeExists(record.worktree)
            }
            guard labels[AgentContainerSpec.label] == "1" else { return false }
            guard let record = records.first(where: { $0.id == container.Id || $0.name == container.name }) else { return true }
            return !worktreeExists(record.worktree)
        }
    }

    /// At launch, where this app has ever made one (`folder` is there):
    /// the containers whose worktree is gone, then the leftovers of a crash
    /// between a create and its record, removed. Docker not answering is
    /// no failure: the next launch sweeps — nor while records that couldn't
    /// be read lie set aside: a container they name isn't a leftover. The identity volumes stay — they
    /// are the point. Returns the names removed.
    @discardableResult
    package static func sweepAtLaunch(
        on engine: DockerEngine?, store: AgentContainerStore = AgentContainerStore(), registry: ContainerWorktrees = .shared,
        owner: String = owner
    ) async -> [String] {
        guard let engine, FileManager.default.fileExists(atPath: store.file.deletingLastPathComponent().path) else { return [] }
        guard (try? await engine.info()) != nil else { return [] }
        var removed = await pruneGone(on: engine, store: store, registry: registry).removed
        // Records that couldn't be read lie beside the file: which containers
        // they name isn't known, so none is taken for a leftover.
        guard !UnreadableFile.isAnyAside(of: store.file) else { return removed }
        guard let listed = try? await engine.containers(all: true) else { return removed }
        for container in leftovers(listed, records: store.load(), owner: owner, worktreeExists: { FileManager.default.fileExists(atPath: $0) }) {
            do {
                try await engine.remove(agentContainer: container.Id)
                if let agent = container.labels[AgentEgressSpec.label] {
                    try? await engine.remove(network: AgentContainerSpec.internalNetwork(of: agent))
                    removed.append(container.name)
                    continue
                }
                if let record = store.load().first(where: { $0.id == container.Id || $0.name == container.name }) {
                    forget(record, store: store, registry: registry)
                }
                removed.append(container.name)
            } catch {}
        }
        // An egress's network whose agent no record wants: its containers
        // are gone by now, so the engine lets it go.
        let names = Set(store.load().map(\.name))
        for network in (try? await engine.networks()) ?? [] {
            guard let agent = network.Labels?[AgentEgressSpec.label], network.Labels?[AgentContainerSpec.ownerLabel] == owner, !names.contains(agent)
            else { continue }
            try? await engine.remove(network: network.Name)
        }
        return removed
    }
}

// MARK: What runs and listens inside

/// What a container's `/proc/net/tcp` and `tcp6` say listens there (spike
/// 6 read them so): a published port is reachable from the Mac only where
/// it is bound to every address — one bound to the container's own
/// loopback isn't, and Docker's DNS at 127.0.0.11 is no one's. Pure.
package enum AgentContainerListening {
    package struct Listener: Equatable, Sendable {
        package var port: Int
        /// Bound to 127.0.0.1 or ::1 alone: unreachable through publishing.
        package var loopbackOnly: Bool

        package init(port: Int, loopbackOnly: Bool) {
            self.port = port
            self.loopbackOnly = loopbackOnly
        }
    }

    /// What reads them: one exec, no shell.
    package static let command = ["cat", "/proc/net/tcp", "/proc/net/tcp6"]

    /// Each listening port once, sorted; reachable wins over loopback-only
    /// when both are bound.
    package static func parse(_ text: String) -> [Listener] {
        var found: [Int: Bool] = [:]
        for line in text.split(separator: "\n") {
            let fields = line.split(separator: " ", omittingEmptySubsequences: true)
            // sl local_address rem_address st …
            guard fields.count > 3, fields[3] == "0A" else { continue }
            let local = fields[1].split(separator: ":")
            guard local.count == 2, let port = Int(local[1], radix: 16), port > 0 else { continue }
            let address = String(local[0])
            if address == "0B00007F" { continue }
            let loopback = address == "0100007F" || address == "00000000000000000000000001000000"
            found[port] = (found[port] ?? true) && loopback
        }
        return found.keys.sorted().map { Listener(port: $0, loopbackOnly: found[$0] ?? false) }
    }

    /// Of `listeners`, the published ones the Mac reaches. Pure.
    package static func reachable(_ listeners: [Listener], published: [Int]) -> [Int] {
        let published = Set(published)
        return listeners.filter { !$0.loopbackOnly && published.contains($0.port) }.map(\.port)
    }

    /// Published, listened on, but only on the container's own loopback:
    /// the Mac can't reach it — said, so a dev server's `localhost` default
    /// isn't a mystery. Pure.
    package static func loopbackOnly(_ listeners: [Listener], published: [Int]) -> [Int] {
        let published = Set(published)
        return listeners.filter { $0.loopbackOnly && published.contains($0.port) }.map(\.port)
    }
}

/// `docker top`'s answer as Tab Info's rows: the process id, its user and
/// its command, by the titles the engine sent (ps's columns differ by
/// options). Pure.
package struct AgentContainerTop: Equatable, Sendable, Identifiable {
    package struct Process: Equatable, Sendable, Identifiable {
        package var pid: String
        package var user: String
        package var command: String
        package var id: String { pid }
    }

    package var container: String
    package var processes: [Process]
    /// Why it couldn't be read, or nil.
    package var problem: String?
    package var id: String { container }

    package init(container: String, processes: [Process], problem: String? = nil) {
        self.container = container
        self.processes = processes
        self.problem = problem
    }

    package init(container: String, titles: [String], rows: [[String]]) {
        func column(_ names: [String]) -> Int? { titles.firstIndex { names.contains($0.uppercased()) } }
        let pid = column(["PID"])
        let user = column(["USER", "UID"])
        let command = column(["CMD", "COMMAND", "ARGS"])
        self.container = container
        processes = rows.compactMap { row in
            guard let pid, row.indices.contains(pid) else { return nil }
            return Process(
                pid: row[pid], user: user.flatMap { row.indices.contains($0) ? row[$0] : nil } ?? "",
                command: command.flatMap { row.indices.contains($0) ? row[$0] : nil } ?? row.last ?? "")
        }
        problem = nil
    }
}
