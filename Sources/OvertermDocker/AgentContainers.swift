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

    /// `created` to the second, as the file keeps it.
    package init(name: String, id: String, worktree: String, repository: String, image: String, task: String, created: Date = Date()) {
        self.name = name
        self.id = id
        self.worktree = worktree
        self.repository = repository
        self.image = image
        self.task = task
        self.created = Date(timeIntervalSince1970: created.timeIntervalSince1970.rounded(.down))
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
        guard let data = try? Data(contentsOf: file) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return (try? decoder.decode([AgentContainerRecord].self, from: data)) ?? []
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
    /// locally, never pushed.
    package static let image = "overterm/agent:1"

    /// The image's build context in the app: its Dockerfile and gitconfig.
    package static var buildContext: URL? { Bundle.main.resourceURL?.appendingPathComponent("agent-container", isDirectory: true) }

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
                try? await engine.stop(agentContainer: record.id)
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
        // Recorded before the create: a container made and not recorded
        // would have the host's git without the options.
        registry.register(spec.checkout.worktree)
        let id: String
        do {
            id = try await engine.create(agentContainer: spec)
        } catch {
            if !store.load().contains(where: { $0.worktree == spec.checkout.worktree }) { registry.unregister(spec.checkout.worktree) }
            throw error
        }
        let record = AgentContainerRecord(
            name: spec.name, id: id, worktree: spec.checkout.worktree, repository: spec.checkout.repository, image: spec.image, task: spec.task)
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
        let left = store.load().filter { $0.name != record.name }
        try store.save(left)
        if !left.contains(where: { $0.worktree == record.worktree }) { registry.unregister(record.worktree) }
    }
}
