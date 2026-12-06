import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermE2E

/// An agent's container as a task (docs/architecture.md, Agent containers,
/// "As a task"): the pane's `docker exec` line as zsh reads it, New Task's
/// offer rules, the pane's MCP config and the tools a containerised agent
/// gets, what a restore reads, the image's build line, and the containers
/// of worktrees that are gone — against the fake engine, never the user's
/// Docker, and never a real `docker`.
final class AgentContainerTaskTests: XCTestCase {
    // MARK: The exec line

    /// The line's words as zsh splits them, `docker` a function that prints
    /// its arguments one a line (never the real one).
    private func words(_ line: String, tag: String = "TAG-1") throws -> [String] {
        let suffix = " && exit"
        XCTAssertTrue(line.hasSuffix(suffix), line)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/zsh")
        process.arguments = ["-f", "-c", "docker() { printf '%s\\n' \"$@\"; }\n" + line.dropLast(suffix.count)]
        process.environment = ["OVERTERM_TAB_ID": tag, "PATH": "/usr/bin:/bin"]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: data, as: UTF8.self).split(separator: "\n", omittingEmptySubsequences: false).map(String.init).dropLast().map { $0 }
    }

    func testTheExecLineIsQuotedForZsh() throws {
        let worktree = "/Users/me/work space/it's/shop"
        let script = "claude --mcp-config \"$OVERTERM_MCP_CONFIG\" --settings '/a b/c.json'"
        let line = AgentContainerSpec.execLine(container: "overterm-shop-feat-x", worktree: worktree, script: script, passing: ["OVERTERM_MCP_TOKEN"])
        let read = try words(line)
        XCTAssertEqual(Array(read.prefix(4)), ["exec", "-it", "-w", worktree], line)
        // The pane's own config by its tag, expanded by this Mac's shell; nothing else is.
        XCTAssertTrue(read.contains("OVERTERM_MCP_CONFIG=/home/agent/.overterm/mcp/TAG-1.json"), "\(read)")
        XCTAssertTrue(read.contains("TERM_PROGRAM=ghostty"))
        // The token by name only: its value is never on the line.
        let at = try XCTUnwrap(read.firstIndex(of: "OVERTERM_MCP_TOKEN"))
        XCTAssertEqual(read[at - 1], "-e")
        XCTAssertFalse(line.contains("OVERTERM_MCP_TOKEN="))
        // The container, then a login bash whose script reaches it whole: the agent, then a shell.
        let name = try XCTUnwrap(read.firstIndex(of: "overterm-shop-feat-x"))
        XCTAssertEqual(Array(read[(name + 1)...]), ["bash", "-lc", script + "; bash -l; true"])
        XCTAssertTrue(line.hasPrefix("docker exec -it "))
    }

    func testAShellOnlyLineAndTheEnginePrefix() throws {
        let endpoint = DockerEndpoint(address: .unix("/tmp/fake.sock"), context: nil, source: "OVERTERM_DOCKER_HOST")
        let line = AgentContainerSpec.execLine(container: "overterm-shop-main", worktree: "/r/shop", endpoint: endpoint)
        XCTAssertTrue(line.hasPrefix("DOCKER_HOST=unix:///tmp/fake.sock docker exec -it -w /r/shop "), line)
        XCTAssertTrue(line.hasSuffix(" overterm-shop-main bash -lc 'bash -l; true' && exit"), line)
        XCTAssertFalse(line.contains("OVERTERM_MCP_TOKEN"), "no bridge, no token passed")
        // A name that isn't a variable's is never passed.
        XCTAssertFalse(AgentContainerSpec.execLine(container: "c1", worktree: "/r", passing: ["A B", "X=1", "1X"]).contains("-e 'A B'"))
        XCTAssertFalse(AgentContainerSpec.execLine(container: "c1", worktree: "/r", passing: ["X=1"]).contains("X=1"))
    }

    // MARK: The image

    func testTheBuildLineAndWhetherTheImageIsThere() {
        let context = URL(fileURLWithPath: "/Applications/Overterm Dev.app/Contents/Resources/agent-container")
        XCTAssertEqual(
            AgentContainers.buildCommand(context: context),
            "docker build -t overterm/agent:3 '/Applications/Overterm Dev.app/Contents/Resources/agent-container'")
        let fake = FakeDockerEngine(socket: "/tmp/ot-unused-\(UUID().uuidString.prefix(6)).sock")
        fake.addImage("debian:trixie-slim", size: 1)
        XCTAssertFalse(AgentContainers.isBuilt(among: fake.allImages))
        fake.addImage(AgentContainers.image, size: 1)
        XCTAssertTrue(AgentContainers.isBuilt(among: fake.allImages))
    }

    func testTheDockerfilePinsItsBaseByDigest() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/agent-container/Dockerfile")
        let text = try String(contentsOf: file, encoding: .utf8)
        let base = try XCTUnwrap(text.split(separator: "\n").first { $0.hasPrefix("ARG BASE=") })
        XCTAssertNotNil(base.range(of: #"^ARG BASE=debian:trixie-slim@sha256:[0-9a-f]{64}$"#, options: .regularExpression), String(base))
    }

    func testDockersAnswerForNewTask() async throws {
        let socket = "/tmp/ot-agent-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let none = await AgentContainers.offer(on: nil)
        XCTAssertEqual(none, .notAnswering)
        if case .refused(let why) = await AgentContainers.offer(on: engine) {
            XCTAssertTrue(why.contains("Docker Desktop"), why)
        } else {
            XCTFail("an engine that isn't Docker Desktop is refused")
        }
        fake.operatingSystem = "Docker Desktop"
        let unbuilt = await AgentContainers.offer(on: engine)
        XCTAssertEqual(unbuilt, .ready(imageBuilt: false))
        fake.addImage(AgentContainers.image, size: 1)
        let built = await AgentContainers.offer(on: engine)
        XCTAssertEqual(built, .ready(imageBuilt: true))
    }

    // MARK: The offer

    func testTheOfferRules() {
        let ready = AgentContainerOffer.Docker.ready(imageBuilt: true)
        XCTAssertEqual(AgentContainerOffer.offer(agent: .claude, macOSProject: false, docker: ready), .offered(imageBuilt: true))
        XCTAssertEqual(
            AgentContainerOffer.offer(agent: .claude, macOSProject: false, docker: .ready(imageBuilt: false)), .offered(imageBuilt: false))
        func why(_ agent: Agent?, mac: Bool = false, _ docker: AgentContainerOffer.Docker? = ready) -> String {
            if case .unavailable(let why) = AgentContainerOffer.offer(agent: agent, macOSProject: mac, docker: docker) { return why }
            return "offered"
        }
        XCTAssertEqual(why(.codex), "offered", "Codex is in the image (stage 4)")
        for agent in Agent.allCases where !AgentContainerOffer.agents.contains(agent) { XCTAssertNotEqual(why(agent), "offered", agent.rawValue) }
        XCTAssertTrue(why(.claude, mac: true).hasPrefix("Linux projects only"), why(.claude, mac: true))
        XCTAssertTrue(why(.claude, mac: true).contains("sandbox"))
        XCTAssertTrue(why(.claude, .notAnswering).contains("isn't answering"))
        XCTAssertTrue(why(.claude, .off).contains("Settings"))
        XCTAssertEqual(why(.claude, .refused("Agent containers need Docker Desktop for now.")), "Agent containers need Docker Desktop for now.")
        XCTAssertNotEqual(why(.claude, nil), "offered", "not before Docker answered")
        XCTAssertNotEqual(why(nil), "offered")

        // Off by default: None is first; the container only where it is offered.
        XCTAssertEqual(AgentContainerOffer.choices(sandbox: true, container: .offered(imageBuilt: true)), [.none, .sandbox, .container])
        XCTAssertEqual(AgentContainerOffer.choices(sandbox: true, container: .unavailable("x")), [.none, .sandbox])
        XCTAssertEqual(AgentContainerOffer.choices(sandbox: false, container: .unavailable("x")), [.none])

        let notes = AgentContainerOffer.notes(imageBuilt: false, image: "overterm/agent:1", hasTask: true, hasPin: true)
        XCTAssertTrue(notes.contains { $0.hasPrefix("Network: open") && $0.contains("host.docker.internal") })
        XCTAssertTrue(notes.contains { $0.contains("isn't built on this engine yet") })
        XCTAssertTrue(notes.contains { $0.contains("Build Image…") && $0.contains("overterm/agent:1") })
        XCTAssertTrue(notes.contains { $0.contains("/login") })
        XCTAssertTrue(notes.contains { $0.contains("isn't sent") })
        XCTAssertFalse(AgentContainerOffer.notes(imageBuilt: true, image: "i", hasTask: false, hasPin: false).contains { $0.contains("Build Image") })
    }

    // MARK: The pane

    func testThePaneSaysWhatItIs() {
        let box = AgentContainerPane(name: "overterm-shop-feat-x", worktree: "/r/shop/.worktrees/feat-x", image: "overterm/agent:1", agent: .claude)
        let said = AgentSandbox.said(.contained(box), agent: .claude)
        XCTAssertEqual(said?.text, "container · network: open, this Mac's local services too")
        let help = said?.help ?? ""
        for word in ["overterm-shop-feat-x", "host.docker.internal", "the browser and the API client only", "Database, Docker, Notes, Kubernetes, Terraform", "/login"] {
            XCTAssertTrue(help.contains(word), word)
        }
        // What a restore reads: a contained pane comes back in its container, a gone one as a plain shell.
        XCTAssertEqual(AgentSandbox.Launch.contained(box).isolation, .container)
        XCTAssertNil(AgentSandbox.Launch.containerGone("gone").isolation)
        let gone = AgentSandbox.said(.containerGone("Its container no longer exists."), agent: .claude)
        XCTAssertEqual(gone?.text, "no container")
        XCTAssertTrue(gone?.help.contains("no agent was started") == true, gone?.help ?? "")
        // The host's sandbox isn't asked by a container's isolation.
        XCTAssertEqual(AgentSandbox.launch(for: .claude, isolation: .container, profile: .init()), .none)
    }

    func testAContainerPaneIsKeptByTheSession() throws {
        let resume = AgentResume(agent: .claude, isolation: .container)
        let data = try JSONEncoder().encode(resume)
        XCTAssertTrue(String(decoding: data, as: UTF8.self).contains("\"container\""))
        XCTAssertEqual(try JSONDecoder().decode(AgentResume.self, from: data), resume)
        // Inside, the folder's last conversation: `--continue`, never a session id read off this Mac's process.
        XCTAssertEqual(resume.command(AgentLaunch.make(.claude, .init(serving: true))), "claude --continue --mcp-config \"$OVERTERM_MCP_CONFIG\"")
    }

    // MARK: MCP

    func testThePanesConfigReachesTheBridgeByDockersNameAndNamesItsToken() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-mcp-\(UUID().uuidString.prefix(8))/c1/mcp")
        addTeardownBlock { try? FileManager.default.removeItem(at: folder.deletingLastPathComponent().deletingLastPathComponent()) }
        let file = try XCTUnwrap(AgentContainerPanes.writeConfig(port: 51234, tag: "TAG-1", into: folder))
        XCTAssertEqual(file.lastPathComponent, "TAG-1.json")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("http://host.docker.internal:51234/mcp/TAG-1"), text)
        XCTAssertTrue(text.contains("Bearer ${OVERTERM_MCP_TOKEN}"), text)
        XCTAssertFalse(text.contains("127.0.0.1"))
        XCTAssertEqual(try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int, 0o600)
        XCTAssertEqual(AgentContainerSpec.bridgeURL(port: 51234, paneTag: "TAG-1"), "http://host.docker.internal:51234/mcp/TAG-1")
        // Where the exec's environment says it is, inside.
        XCTAssertTrue(AgentContainerSpec.execEnvironment(paneTag: "TAG-1").contains("OVERTERM_MCP_CONFIG=/home/agent/.overterm/mcp/TAG-1.json"))
    }

    func testAContainerisedAgentGetsTheBrowserAndTheAPIClientOnly() {
        for name in ["browser_navigate", "browser_snapshot", "api_request"] { XCTAssertTrue(AgentContainerTools.allows(name), name) }
        for name in ["db_query", "storage_list", "docker_ps", "notes_search", "k8s_get", "tf_plan", "proc_list", "port_holder", "git_status", ""] {
            XCTAssertFalse(AgentContainerTools.allows(name), name)
        }
        let kept = AgentContainerTools.filtered([["name": "browser_navigate"], ["name": "docker_ps"], ["name": "api_request"], ["title": "nameless"]])
        XCTAssertEqual(kept.compactMap { $0["name"] as? String }, ["browser_navigate", "api_request"])
    }

    @MainActor
    func testTheBridgeListsAndRefusesByThePane() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-settings-\(UUID().uuidString.prefix(8))")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        for key in ["browser.agentControl", "docker.agentAccess", "activity.agentAccess", "notes.agentAccess"] { settings.set(key, .bool(true)) }
        func names(pane: String) async -> [String] {
            let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil }, pane: pane, settings: settings)
            let tools = (answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]] ?? []
            return tools.compactMap { $0["name"] as? String }
        }
        let tag = "ot-test-\(UUID().uuidString)"
        let box = AgentContainerPane(name: "overterm-shop-feat-x", worktree: "/r", image: "overterm/agent:1", agent: .claude)
        var stopped: [String] = []
        let before = AgentContainerPanes.shared.lastClosed
        AgentContainerPanes.shared.lastClosed = { stopped.append($0.name) }
        defer { AgentContainerPanes.shared.lastClosed = before }
        AgentContainerPanes.shared.register(box, tag: tag)
        AgentContainerPanes.shared.register(box, tag: tag + "-split")
        let inside = await names(pane: tag)
        XCTAssertFalse(inside.isEmpty)
        XCTAssertTrue(inside.allSatisfy(AgentContainerTools.allows), "\(inside)")
        let outside = await names(pane: "ot-test-host-pane")
        XCTAssertTrue(outside.contains { $0.hasPrefix("docker_") } && outside.count > inside.count, "\(outside.count)")
        // Called anyway: refused in words, not run.
        let called = await BrowserMCP.handle(
            ["jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": ["name": "docker_ps", "arguments": [String: Any]()]], browser: { nil }, pane: tag,
            settings: settings)
        let result = called?["result"] as? [String: Any]
        XCTAssertEqual(result?["isError"] as? Bool, true)
        XCTAssertTrue("\(result?["content"] ?? "")".contains("container"), "\(String(describing: result))")

        // Its last pane closing is what stops it — not the first.
        AgentContainerPanes.shared.closed(tag)
        XCTAssertTrue(stopped.isEmpty)
        XCTAssertEqual(AgentContainerPanes.shared.count(in: box.name), 1)
        AgentContainerPanes.shared.closed(tag + "-split")
        XCTAssertEqual(stopped, [box.name])
        let after = await names(pane: tag)
        XCTAssertEqual(after.count, outside.count, "a closed pane's tag is no longer contained")
    }

    // MARK: The worktree's end

    private func git(_ arguments: [String], in directory: URL) async throws { _ = try await Git.run(arguments, in: directory) }

    private func scratchWorktree() async throws -> URL {
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-task-\(UUID().uuidString.prefix(8))/shop")
        addTeardownBlock { try? FileManager.default.removeItem(at: repo.deletingLastPathComponent()) }
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git(["init", "-q", "-b", "main"], in: repo)
        try "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try await git(["add", "."], in: repo)
        try await git(["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"], in: repo)
        let worktree = repo.appendingPathComponent(".worktrees/feat-x")
        try await git(["worktree", "add", "-q", "-b", "feat/x", worktree.path], in: repo)
        return worktree
    }

    func testAGoneWorktreesContainerIsStoppedAndRemoved() async throws {
        let socket = "/tmp/ot-agent-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        fake.operatingSystem = "Docker Desktop"
        try fake.start()
        defer { fake.stop() }
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-store-\(UUID().uuidString.prefix(8))")
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        let store = AgentContainerStore(folder: folder)
        let registry = ContainerWorktrees()
        func make(_ worktree: URL) async throws -> AgentContainerRecord {
            let checkout = try await AgentContainers.checkout(of: worktree)
            let name = AgentContainerSpec.containerName(repository: checkout.repository, branch: "feat/x", taken: Set(store.load().map(\.name)))
            let spec = AgentContainerSpec(
                name: name, image: AgentContainers.image, checkout: checkout, task: "feat/x", mcpFolder: AgentContainers.mcpFolder(name, in: folder).path,
                home: "/nonexistent-home")
            let record = try await AgentContainers.make(spec, on: engine, store: store, registry: registry)
            try await engine.start(agentContainer: record.id)
            return record
        }
        let kept = try await make(try await scratchWorktree())
        let goneWorktree = try await scratchWorktree()
        let gone = try await make(goneWorktree)
        XCTAssertNotEqual(kept.name, gone.name)
        XCTAssertEqual(AgentContainers.record(for: goneWorktree, store: store), gone)
        let found = try await AgentContainers.exists(gone, on: engine)
        XCTAssertTrue(found)

        // Nothing gone: nothing touched.
        let nothing = await AgentContainers.pruneGone(on: engine, store: store, registry: registry)
        XCTAssertTrue(nothing.removed.isEmpty && nothing.left.isEmpty)

        try FileManager.default.removeItem(at: goneWorktree)
        let pruned = await AgentContainers.pruneGone(on: engine, store: store, registry: registry)
        XCTAssertEqual(pruned.removed, [gone.name])
        XCTAssertTrue(pruned.left.isEmpty)
        XCTAssertNil(fake.summary(gone.id), "removed from the engine")
        XCTAssertTrue(fake.requests.contains { $0.hasPrefix("POST") && $0.contains("/containers/\(gone.id)/stop") }, "stopped first")
        XCTAssertEqual(store.load(), [kept])
        XCTAssertFalse(registry.all.contains(gone.worktree))
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.appendingPathComponent(gone.name).path), "its MCP folder with it")
        XCTAssertEqual(fake.summary(kept.id)?.state, .running, "another worktree's is left alone")
        let stillThere = try await AgentContainers.exists(gone, on: engine)
        XCTAssertFalse(stillThere)

        // Docker away: the record goes with the worktree, the container named to be said.
        try FileManager.default.removeItem(atPath: kept.worktree)
        let away = await AgentContainers.pruneGone(on: nil, store: store, registry: registry)
        XCTAssertEqual(away.left, [kept.name])
        XCTAssertTrue(store.load().isEmpty)
        XCTAssertTrue(registry.all.isEmpty)
        XCTAssertNotNil(fake.summary(kept.id), "nothing was asked of an engine that wasn't there")
    }
}
