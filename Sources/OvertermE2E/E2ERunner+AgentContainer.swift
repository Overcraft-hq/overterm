#if E2E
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
}
#endif
