import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermE2E

/// An agent's container (`AgentContainerSpec`, `AgentContainers`): the
/// mounts against container-spikes.md's Spike 2, what is never mounted or
/// set, the request and the `docker run` line, the records and the git
/// options, and the Engine API's create/start/stop/remove against the fake
/// engine — never the user's Docker.
final class AgentContainerTests: XCTestCase {
    private let home = "/Users/me"
    private let repo = "/Users/me/workspace/shop"

    private func linked(_ name: String = "feat-x") -> AgentContainerSpec.Checkout {
        .init(
            worktree: repo + "/.worktrees/\(name)", gitDir: repo + "/.git/worktrees/\(name)", commonDir: repo + "/.git", hasWorktreesFolder: true)
    }

    private func spec(_ checkout: AgentContainerSpec.Checkout? = nil, mcp: String? = nil) -> AgentContainerSpec {
        AgentContainerSpec(
            name: "overterm-shop-feat-x", image: "overterm/agent:1", checkout: checkout ?? linked(), task: "feat/x",
            identity: .init(name: "Ali Ünsal", email: "ali@example.com"), mcpFolder: mcp,
            limits: .init(memory: 4 << 30, cpus: 4, pids: 2048), ports: [3000], home: home)
    }

    // MARK: Mounts

    func testMountsAreAtHostPathsWithGitsDoorsReadOnly() {
        let mounts = spec().mounts
        let common = repo + "/.git"
        let worktree = repo + "/.worktrees/feat-x"
        let gitDir = common + "/worktrees/feat-x"
        XCTAssertTrue(mounts.allSatisfy { $0.source == $0.target }, "same path on both sides")
        func mode(_ path: String) -> Bool? { mounts.first { $0.source == path }?.readOnly }
        XCTAssertEqual(mode(worktree), false)
        XCTAssertEqual(mode(common), false)
        for path in [common + "/config", common + "/hooks", common + "/info"] { XCTAssertEqual(mode(path), true, path) }
        // What says where git finds a config, read-only too.
        XCTAssertEqual(mode(common + "/worktrees"), true)
        XCTAssertEqual(mode(gitDir), false, "its own index, HEAD and logs")
        for path in [gitDir + "/commondir", gitDir + "/gitdir", gitDir + "/config.worktree", worktree + "/.git"] {
            XCTAssertEqual(mode(path), true, path)
        }
        // A folder before what goes over it.
        let order = mounts.map(\.source)
        XCTAssertLessThan(order.firstIndex(of: common)!, order.firstIndex(of: common + "/config")!)
        XCTAssertLessThan(order.firstIndex(of: common + "/worktrees")!, order.firstIndex(of: gitDir)!)
        XCTAssertLessThan(order.firstIndex(of: gitDir)!, order.firstIndex(of: gitDir + "/commondir")!)
        // Nothing of ~ but the worktree and the repository.
        XCTAssertTrue(mounts.allSatisfy { AgentContainerSpec.inside($0.source, repo) }, "\(order)")
        XCTAssertNil(spec().refusal)
    }

    func testTheMainCheckoutHasNoSecondGitMount() {
        let main = AgentContainerSpec.Checkout(worktree: repo, gitDir: repo + "/.git", commonDir: repo + "/.git")
        let mounts = spec(main).mounts
        XCTAssertEqual(mounts.filter { $0.source == repo + "/.git" }.count, 0, "inside the worktree's own mount")
        XCTAssertEqual(mounts.first { $0.source == repo + "/.git/config" }?.readOnly, true)
        XCTAssertFalse(mounts.contains { $0.source == repo + "/.git/worktrees" })
        XCTAssertFalse(mounts.contains { $0.source.hasSuffix("/commondir") })
        XCTAssertNil(spec(main).refusal)
    }

    func testSubmodulesAndTheMCPFolderAreReadOnly() {
        var checkout = linked()
        checkout.hasModulesFolder = true
        let mcp = home + "/Library/Application Support/Overterm/agent-containers/overterm-shop-feat-x/mcp"
        let mounts = spec(checkout, mcp: mcp).mounts
        XCTAssertEqual(mounts.first { $0.source == repo + "/.git/modules" }?.readOnly, true)
        let folder = mounts.first { $0.source == mcp }
        XCTAssertEqual(folder?.target, AgentContainerSpec.mcpMount)
        XCTAssertEqual(folder?.readOnly, true)
        XCTAssertNil(spec(checkout, mcp: mcp).refusal)
    }

    func testItRefusesHomeCredentialsAndTheSocket() {
        func refusal(worktree: String, mcp: String? = nil) -> String? {
            spec(.init(worktree: worktree, gitDir: worktree + "/.git", commonDir: worktree + "/.git"), mcp: mcp).refusal
        }
        XCTAssertNotNil(refusal(worktree: home), "the home folder")
        XCTAssertNotNil(refusal(worktree: "/Users"), "above it")
        XCTAssertNotNil(refusal(worktree: "/"))
        XCTAssertNotNil(refusal(worktree: home + "/.ssh/keys"))
        XCTAssertNotNil(refusal(worktree: home + "/.aws"))
        XCTAssertNotNil(refusal(worktree: home + "/.kube/x"))
        XCTAssertNotNil(refusal(worktree: home + "/.config/gh"))
        XCTAssertNotNil(refusal(worktree: repo, mcp: "/var/run/docker.sock"))
        XCTAssertNotNil(refusal(worktree: repo, mcp: home + "/.docker/run"))
        XCTAssertNotNil(refusal(worktree: repo + "/../other"), "no ..")
        XCTAssertNotNil(refusal(worktree: "relative/path"))
        XCTAssertNil(refusal(worktree: repo))
        var bad = spec()
        bad.name = "-rm"
        XCTAssertNotNil(bad.refusal)
        bad = spec()
        bad.image = ""
        XCTAssertNotNil(bad.refusal)
        bad = spec()
        bad.checkout.gitDir = "/elsewhere/.git/worktrees/x"
        XCTAssertNotNil(bad.refusal, "its git folder outside the repository's")
        XCTAssertThrowsError(try bad.createBody())
    }

    // MARK: Environment, labels, the request

    func testTheEnvironmentIsAClosedSetWithNoCredential() {
        let env = spec().environment
        let names = env.map { String($0.prefix { $0 != "=" }) }
        XCTAssertTrue(Set(names).isSubset(of: AgentContainerSpec.environmentNames), "\(names)")
        for name in ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN", "GH_TOKEN", "SSH_AUTH_SOCK", "DOCKER_HOST", "OVERTERM_MCP_TOKEN", "AWS_PROFILE"] {
            XCTAssertFalse(AgentContainerSpec.environmentNames.contains(name), name)
        }
        XCTAssertTrue(env.contains("TERM_PROGRAM=ghostty"))
        XCTAssertTrue(env.contains("COLORTERM=truecolor"))
        XCTAssertTrue(env.contains("GIT_AUTHOR_NAME=Ali Ünsal"))
        XCTAssertTrue(env.contains("GIT_COMMITTER_EMAIL=ali@example.com"))
        var anonymous = spec()
        anonymous.identity = nil
        XCTAssertFalse(anonymous.environment.contains { $0.hasPrefix("GIT_") })
        // A pane's exec: its own config file, the token never.
        let exec = AgentContainerSpec.execEnvironment(paneTag: "p1")
        XCTAssertTrue(exec.contains("OVERTERM_MCP_CONFIG=/home/agent/.overterm/mcp/p1.json"))
        XCTAssertFalse(exec.contains { $0.contains("TOKEN") })
        XCTAssertEqual(AgentContainerSpec.bridgeURL(port: 47812, paneTag: "p1"), "http://host.docker.internal:47812/mcp/p1")
    }

    func testTheCreateRequest() throws {
        let body = try JSONSerialization.jsonObject(with: spec().createBody()) as? [String: Any]
        XCTAssertEqual(body?["User"] as? String, "1000:1000")
        XCTAssertEqual(body?["Image"] as? String, "overterm/agent:1")
        XCTAssertEqual(body?["Cmd"] as? [String], ["sleep", "infinity"])
        XCTAssertEqual(body?["WorkingDir"] as? String, repo + "/.worktrees/feat-x")
        let labels = body?["Labels"] as? [String: String]
        XCTAssertEqual(labels?["overterm.agent-container"], "1")
        XCTAssertEqual(labels?["overterm.worktree"], repo + "/.worktrees/feat-x")
        XCTAssertEqual(labels?["overterm.repository"], repo)
        XCTAssertEqual(labels?["overterm.task"], "feat/x")
        let host = body?["HostConfig"] as? [String: Any]
        XCTAssertEqual(host?["Init"] as? Bool, true)
        XCTAssertEqual(host?["CapDrop"] as? [String], ["ALL"])
        XCTAssertEqual(host?["SecurityOpt"] as? [String], ["no-new-privileges"])
        XCTAssertEqual(host?["Memory"] as? Int, 4 << 30)
        XCTAssertEqual(host?["NanoCpus"] as? Int, 4_000_000_000)
        XCTAssertEqual(host?["PidsLimit"] as? Int, 2048)
        XCTAssertEqual(host?["NetworkMode"] as? String, "bridge")
        XCTAssertNil(host?["Binds"], "Mounts only: a missing source fails instead of being made")
        XCTAssertNil(host?["Privileged"])
        let ports = host?["PortBindings"] as? [String: [[String: String]]]
        XCTAssertEqual(ports?["3000/tcp"]?.first?["HostIp"], "127.0.0.1")
        let mounts = host?["Mounts"] as? [[String: Any]]
        XCTAssertEqual(mounts?.count, spec().mounts.count)
        XCTAssertTrue(mounts?.allSatisfy { $0["Type"] as? String == "bind" } == true)
        let text = String(decoding: try spec().createBody(), as: UTF8.self)
        XCTAssertFalse(text.contains("docker.sock"))
        XCTAssertFalse(text.contains("/.ssh"))
    }

    func testCopyAsDockerRun() {
        var odd = spec()
        odd.checkout = .init(
            worktree: home + "/my work/shop,1", gitDir: home + "/my work/shop,1/.git", commonDir: home + "/my work/shop,1/.git")
        let line = odd.line()
        XCTAssertTrue(line.hasPrefix("docker run -d --name overterm-shop-feat-x --init --user 1000:1000 "), line)
        XCTAssertTrue(line.contains("--cap-drop ALL --security-opt no-new-privileges --memory 4g --memory-swap 4g --cpus 4 --pids-limit 2048"), line)
        // A comma in a path: a CSV field in quotes, then the whole word quoted for the shell.
        XCTAssertTrue(line.contains(#"--mount 'type=bind,"source=/Users/me/my work/shop,1","target=/Users/me/my work/shop,1"'"#), line)
        XCTAssertTrue(line.contains(#"--mount 'type=bind,"source=/Users/me/my work/shop,1/.git/config","#), line)
        XCTAssertTrue(line.contains("'GIT_AUTHOR_NAME=Ali Ünsal'"), line)
        XCTAssertTrue(line.contains("-p 127.0.0.1:3000:3000"), line)
        XCTAssertTrue(line.hasSuffix("overterm/agent:1 sleep infinity"), line)
        XCTAssertEqual(AgentContainerSpec.quote("=ls"), "'=ls'", "zsh expands a leading =")
    }

    func testNamesAndLimits() {
        XCTAssertEqual(AgentContainerSpec.containerName(repository: repo, branch: "feat/Cosign signing"), "overterm-shop-feat-cosign-signing")
        XCTAssertEqual(
            AgentContainerSpec.containerName(repository: repo, branch: "feat/x", taken: ["overterm-shop-feat-x", "overterm-shop-feat-x-2"]),
            "overterm-shop-feat-x-3")
        XCTAssertEqual(AgentContainerSpec.containerName(repository: "/r/日本", branch: "😀nal"), "overterm-x-nal")
        XCTAssertTrue(AgentContainerSpec.isName(AgentContainerSpec.containerName(repository: repo, branch: String(repeating: "a/", count: 80))))
        XCTAssertLessThanOrEqual(AgentContainerSpec.containerName(repository: repo, branch: String(repeating: "abc", count: 40)).count, 60)
        XCTAssertFalse(AgentContainerSpec.isName("-x"))
        XCTAssertFalse(AgentContainerSpec.isName("a b"))
        let big = AgentContainerSpec.Limits.defaults(engineCPUs: 10, engineMemory: 16 << 30)
        XCTAssertEqual(big, .init(memory: 4 << 30, cpus: 4, pids: 2048))
        let small = AgentContainerSpec.Limits.defaults(engineCPUs: 2, engineMemory: 4 << 30)
        XCTAssertEqual(small, .init(memory: 2 << 30, cpus: 1, pids: 2048))
        XCTAssertEqual(AgentContainerSpec.Limits.defaults(engineCPUs: nil, engineMemory: nil).memory, 2 << 30)
    }

    func testOnlyDockerDesktopForNow() {
        XCTAssertNil(AgentContainers.engineRefusal(EngineInfo(OperatingSystem: "Docker Desktop", OSType: "linux")))
        XCTAssertNotNil(AgentContainers.engineRefusal(EngineInfo(OperatingSystem: "Ubuntu 24.04", OSType: "linux")))
        XCTAssertNotNil(AgentContainers.engineRefusal(EngineInfo(OperatingSystem: "Docker Desktop", OSType: "windows")))
    }

    // MARK: The image's files

    private var resources: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/agent-container")
    }

    func testTheImagesGitconfigHasWhatTheSpikesFound() throws {
        let text = try String(contentsOf: resources.appendingPathComponent("gitconfig"), encoding: .utf8)
        let lines = text.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
        for setting in ["checkStat = minimal", "trustctime = false", "updateServerInfo = false", "autoSetupMerge = false", "directory = *"] {
            XCTAssertTrue(lines.contains(setting), setting)
        }
        let dockerfile = try String(contentsOf: resources.appendingPathComponent("Dockerfile"), encoding: .utf8)
        XCTAssertTrue(dockerfile.contains("--uid 1000"))
        XCTAssertTrue(dockerfile.contains("\nUSER agent\n"))
        XCTAssertTrue(dockerfile.contains("COPY --chown=1000:1000 --chmod=0644 gitconfig /home/agent/.gitconfig"))
        // No sudo: never installed, and purged should a base bring it.
        let install = dockerfile.components(separatedBy: "apt-get install").dropFirst().first?.components(separatedBy: "&&").first ?? ""
        XCTAssertFalse(install.contains("sudo"), install)
        XCTAssertFalse(dockerfile.contains("NOPASSWD"))
        XCTAssertFalse(dockerfile.contains("docker.sock"))
    }

    // MARK: Overterm's own git in such a worktree

    func testCoversByWholeComponents() {
        let worktrees: Set = ["/r/wt-a"]
        XCTAssertTrue(ContainerWorktrees.covers("/r/wt-a", worktrees))
        XCTAssertTrue(ContainerWorktrees.covers("/r/wt-a/", worktrees))
        XCTAssertTrue(ContainerWorktrees.covers("/r/wt-a/src/x", worktrees))
        XCTAssertFalse(ContainerWorktrees.covers("/r/wt-ab", worktrees))
        XCTAssertFalse(ContainerWorktrees.covers("/r", worktrees))
        XCTAssertFalse(ContainerWorktrees.covers("/r/wt-a", []))
        XCTAssertEqual(ContainerWorktrees.options(for: "/r/wt-a/x", among: worktrees), ContainerWorktrees.options)
        XCTAssertEqual(ContainerWorktrees.options(for: "/r/other", among: worktrees), [])
        for option in ["core.checkStat=minimal", "core.trustctime=false", "core.fsmonitor=false", "core.hooksPath=/dev/null"] {
            XCTAssertTrue(ContainerWorktrees.options.contains(option), option)
        }
    }

    private func scratchRepo() async throws -> (repo: URL, worktree: URL) {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-\(UUID().uuidString.prefix(8))", isDirectory: true)
        let repo = root.appendingPathComponent("shop", isDirectory: true)
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: root) }
        func git(_ arguments: [String], in folder: URL) async throws {
            _ = try await Git.run(["-c", "user.email=t@overterm", "-c", "user.name=t"] + arguments, in: folder)
        }
        try await git(["init", "-q", "-b", "main"], in: repo)
        try "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try await git(["add", "."], in: repo)
        try await git(["commit", "-q", "-m", "init"], in: repo)
        let worktree = repo.appendingPathComponent(".worktrees/feat-x", isDirectory: true)
        try await git(["worktree", "add", "-q", "-b", "feat/x", worktree.path], in: repo)
        return (repo, worktree)
    }

    func testGitTakesTheOptionsOnlyInARegisteredWorktree() async throws {
        let (repo, worktree) = try await scratchRepo()
        let registry = ContainerWorktrees.shared
        let real = FileTreeModel.realPath(worktree)
        registry.register(worktree.path)
        defer { registry.unregister(real) }
        // `/var/…` as given, `/private/var/…` as registered: the same folder.
        XCTAssertTrue(registry.all.contains(real))
        let inside = try await Git.run(["config", "--get", "core.checkStat"], in: worktree)
        XCTAssertEqual(inside.trimmingCharacters(in: .whitespacesAndNewlines), "minimal")
        let hooks = try await Git.run(["config", "--get", "core.hooksPath"], in: worktree)
        XCTAssertEqual(hooks.trimmingCharacters(in: .whitespacesAndNewlines), "/dev/null")
        let outside = try await Git.run(["config", "--get", "core.checkStat"], in: repo, success: [0, 1])
        XCTAssertEqual(outside, "", "the main checkout has no container")
        registry.unregister(real)
        let after = try await Git.run(["config", "--get", "core.checkStat"], in: worktree, success: [0, 1])
        XCTAssertEqual(after, "")
    }

    // MARK: Against the fake engine

    func testMadeStartedStoppedAndRemovedOnTheFakeEngine() async throws {
        let socket = "/tmp/ot-agent-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let (_, worktree) = try await scratchRepo()
        let checkout = try await AgentContainers.checkout(of: worktree)
        XCTAssertTrue(checkout.isLinked)
        XCTAssertTrue(checkout.hasWorktreesFolder)
        XCTAssertEqual(checkout.worktree, FileTreeModel.realPath(worktree))
        XCTAssertTrue(checkout.gitDir.hasSuffix("/.git/worktrees/feat-x"), checkout.gitDir)
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-store-\(UUID().uuidString.prefix(8))")
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        let store = AgentContainerStore(folder: folder)
        let registry = ContainerWorktrees()
        let name = AgentContainerSpec.containerName(repository: checkout.repository, branch: "feat/x")
        let spec = AgentContainerSpec(
            name: name, image: AgentContainers.image, checkout: checkout, task: "feat/x",
            mcpFolder: AgentContainers.mcpFolder(name, in: folder).path, home: "/nonexistent-home")

        // Not Docker Desktop: said, and nothing made.
        do {
            try await AgentContainers.make(spec, on: engine, store: store, registry: registry)
            XCTFail("made on an engine that isn't Docker Desktop")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("Docker Desktop"), error.localizedDescription)
        }
        XCTAssertTrue(store.load().isEmpty)
        XCTAssertTrue(registry.all.isEmpty)

        fake.operatingSystem = "Docker Desktop"
        try? FileManager.default.removeItem(atPath: checkout.commonDir + "/info")
        let record = try await AgentContainers.make(spec, on: engine, store: store, registry: registry)
        XCTAssertEqual(record.name, "overterm-shop-feat-x")
        XCTAssertEqual(store.load(), [record])
        XCTAssertTrue(registry.all.contains(checkout.worktree))
        // What it made there first: the read-only mounts' sources.
        var isFolder: ObjCBool = false
        XCTAssertTrue(FileManager.default.fileExists(atPath: checkout.commonDir + "/info", isDirectory: &isFolder) && isFolder.boolValue)
        XCTAssertTrue(FileManager.default.fileExists(atPath: checkout.gitDir + "/config.worktree"))
        let permissions = try FileManager.default.attributesOfItem(atPath: store.file.path)[.posixPermissions] as? Int
        XCTAssertEqual(permissions, 0o600)

        // What the engine was asked.
        let asked = try XCTUnwrap(fake.created(record.id))
        XCTAssertEqual(asked.Image, "overterm/agent:3")
        XCTAssertEqual(asked.User, "1000:1000")
        XCTAssertEqual(asked.Cmd, ["sleep", "infinity"])
        XCTAssertEqual(asked.Labels?["overterm.agent-container"], "1")
        XCTAssertEqual(asked.Labels?["overterm.worktree"], checkout.worktree)
        XCTAssertEqual(asked.HostConfig?.Init, true)
        XCTAssertEqual(asked.HostConfig?.CapDrop, ["ALL"])
        let mounts = asked.HostConfig?.Mounts ?? []
        XCTAssertEqual(mounts.first { $0.Source == checkout.commonDir + "/config" }?.ReadOnly, true)
        XCTAssertEqual(mounts.first { $0.Source == checkout.commonDir + "/hooks" }?.ReadOnly, true)
        XCTAssertEqual(mounts.first { $0.Source == checkout.commonDir + "/info" }?.ReadOnly, true)
        XCTAssertEqual(mounts.first { $0.Source == checkout.worktree }?.ReadOnly, false)
        XCTAssertFalse(asked.Env?.contains { $0.contains("TOKEN") || $0.hasPrefix("SSH_AUTH_SOCK") } ?? true)
        XCTAssertTrue(fake.requests.contains { $0.hasPrefix("POST") && $0.contains("/containers/create?name=overterm-shop-feat-x") }, "\(fake.requests)")
        XCTAssertEqual(fake.summary(record.id)?.state, .created)

        try await engine.start(agentContainer: record.id)
        XCTAssertEqual(fake.summary(record.id)?.state, .running)
        try await engine.stop(agentContainer: record.id)
        XCTAssertEqual(fake.summary(record.id)?.state, .exited)

        // A second of the same name: the engine's 409, and the first kept.
        do {
            try await AgentContainers.make(spec, on: engine, store: store, registry: registry)
            XCTFail("made twice")
        } catch {}
        XCTAssertEqual(store.load(), [record])
        XCTAssertTrue(registry.all.contains(checkout.worktree))

        try await AgentContainers.remove(record, on: engine, store: store, registry: registry)
        XCTAssertNil(fake.summary(record.id))
        XCTAssertTrue(store.load().isEmpty)
        XCTAssertFalse(registry.all.contains(checkout.worktree))
        // Gone already is no failure.
        try await engine.remove(agentContainer: record.id)
    }
}
