import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermE2E

/// The agent container's stage after the task: Claude Code's identity on a
/// volume of the repository's, the pane's foreground agent for the screen
/// check, the port block published at the same numbers and read from the
/// inside, the launch sweep of this app's leftovers, `docker top` as Tab
/// Info's rows, and Suspend as pause — against the fake engine, never the
/// user's Docker.
final class AgentContainerRuntimeTests: XCTestCase {
    private let repo = "/Users/me/workspace/shop"

    private func spec(ports: [Int] = [], volume: String? = nil, owner: String? = nil) -> AgentContainerSpec {
        AgentContainerSpec(
            name: "overterm-shop-feat-x", image: AgentContainers.image,
            checkout: .init(worktree: repo + "/.worktrees/feat-x", gitDir: repo + "/.git/worktrees/feat-x", commonDir: repo + "/.git"),
            task: "feat/x", limits: .init(memory: 2 << 30, cpus: 2, pids: 2048), ports: ports, claudeVolume: volume, owner: owner, home: "/Users/me")
    }

    // MARK: Identity

    func testTheIdentityVolumeIsTheRepositorysAndNamesClaudesFolder() throws {
        let name = AgentContainerSpec.claudeVolumeName(repository: repo)
        XCTAssertTrue(name.hasPrefix("overterm-claude-shop-"), name)
        XCTAssertTrue(AgentContainerSpec.isName(name))
        XCTAssertEqual(name, AgentContainerSpec.claudeVolumeName(repository: repo), "the same each time")
        XCTAssertNotEqual(name, AgentContainerSpec.claudeVolumeName(repository: "/Users/me/other/shop"), "two repositories of one name: two volumes")

        let made = spec(volume: name)
        XCTAssertNil(made.refusal)
        XCTAssertTrue(made.environment.contains("CLAUDE_CONFIG_DIR=/home/agent/.claude"))
        XCTAssertFalse(spec().environment.contains { $0.hasPrefix("CLAUDE_CONFIG_DIR") }, "no volume, no variable")
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: try made.createBody()) as? [String: Any])
        let mounts = try XCTUnwrap((body["HostConfig"] as? [String: Any])?["Mounts"] as? [[String: Any]])
        let volume = try XCTUnwrap(mounts.first { $0["Type"] as? String == "volume" })
        XCTAssertEqual(volume["Source"] as? String, name)
        XCTAssertEqual(volume["Target"] as? String, "/home/agent/.claude")
        XCTAssertEqual(((volume["VolumeOptions"] as? [String: Any])?["Labels"] as? [String: String])?["overterm.agent-identity"], "1")
        // Never this Mac's ~/.claude, nor any bind of the home's.
        XCTAssertFalse(mounts.contains { ($0["Source"] as? String)?.contains("/.claude") == true && $0["Type"] as? String == "bind" })
        XCTAssertTrue(made.line().contains("type=volume,source=\(name),target=/home/agent/.claude"), made.line())

        var bad = spec(volume: "-x")
        XCTAssertNotNil(bad.refusal)
        bad.claudeVolume = nil
        XCTAssertNil(bad.refusal)
    }

    func testTheImageKeepsClaudesFolderForTheVolume() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/agent-container/Dockerfile")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("mkdir -p /home/agent/.claude"))
        XCTAssertEqual(AgentContainers.image, "overterm/agent:3")
    }

    func testTheOwnerLabelIsThisAppsFolder() {
        XCTAssertEqual(AgentContainers.owner(of: "/a").count, 12)
        XCTAssertNotEqual(AgentContainers.owner(of: "/a"), AgentContainers.owner(of: "/b"))
        XCTAssertEqual(spec(owner: "abc").labels["overterm.owner"], "abc")
        XCTAssertNil(spec().labels["overterm.owner"])
    }

    // MARK: Attention

    func testAContainedPanesAgentIsTheDockerExecInItsForeground() {
        let box = AgentContainerPane(name: "c", worktree: "/w", image: "i", agent: .claude)
        XCTAssertEqual(box.foregroundAgent(names: ["docker"]), .claude)
        XCTAssertNil(box.foregroundAgent(names: ["zsh"]), "the exec ended: the host shell's")
        XCTAssertNil(AgentContainerPane(name: "c", worktree: "/w", image: "i").foregroundAgent(names: ["docker"]), "a split's shell: no agent")
        let help = AgentSandbox.said(.contained(box), agent: .claude)?.help ?? ""
        XCTAssertTrue(help.contains("isn't kept for this container"), "a container made before the volume says so")
        let kept = AgentContainerPane(name: "c", worktree: "/w", image: "i", agent: .claude, identityVolume: "overterm-claude-shop-1", ports: [42000, 42001])
        let keptHelp = AgentSandbox.said(.contained(kept), agent: .claude)?.help ?? ""
        XCTAssertTrue(keptHelp.contains("overterm-claude-shop-1") && keptHelp.contains("42000–42001") && keptHelp.contains("0.0.0.0"), keptHelp)
    }

    // MARK: Ports

    func testThePortBlockIsPublishedAtTheSameNumbers() throws {
        let made = spec(ports: [42000, 42001])
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: try made.createBody()) as? [String: Any])
        let bindings = (body["HostConfig"] as? [String: Any])?["PortBindings"] as? [String: [[String: String]]]
        XCTAssertEqual(bindings?["42000/tcp"]?.first, ["HostIp": "127.0.0.1", "HostPort": "42000"])
        XCTAssertTrue(made.line().contains("-p 127.0.0.1:42001:42001"))
        XCTAssertNotNil(spec(ports: [70000]).refusal)
        XCTAssertEqual(AgentContainerPane.span([42002, 42000, 42001]), "42000–42002")
        XCTAssertEqual(AgentContainerPane.span([3000, 5173]), "3000, 5173")
        // Its exec passes the block's variables by name only.
        let line = AgentContainerSpec.execLine(container: "c1", worktree: "/r", passing: ["PORT", "OVERTERM_PORT_RANGE"])
        XCTAssertTrue(line.contains(" -e PORT -e OVERTERM_PORT_RANGE "), line)
    }

    func testListenersAreReadFromProcNetAsSpikeSixSawThem() {
        let text = """
              sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
               0: 0100007F:2382 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1
               1: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 2 1
               2: 0B00007F:A1B2 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 3 1
               3: 0200A8C0:1F91 0100A8C0:C350 01 00000000:00000000 00:00000000 00000000  1000        0 4 1
              sl  local_address                         remote_address                        st
               0: 00000000000000000000000000000000:A410 00000000000000000000000000000000:0000 0A 0 0 0
               1: 00000000000000000000000001000000:A411 00000000000000000000000000000000:0000 0A 0 0 0
            """
        let listeners = AgentContainerListening.parse(text)
        XCTAssertEqual(
            listeners,
            [
                .init(port: 8080, loopbackOnly: false), .init(port: 9090, loopbackOnly: true), .init(port: 42000, loopbackOnly: false),
                .init(port: 42001, loopbackOnly: true),
            ])
        XCTAssertEqual(AgentContainerListening.reachable(listeners, published: [42000, 42001, 42002]), [42000])
        XCTAssertEqual(AgentContainerListening.loopbackOnly(listeners, published: [42000, 42001]), [42001])
        XCTAssertEqual(AgentContainerListening.reachable(listeners, published: []), [], "nothing published, nothing reached")
    }

    // MARK: The sweep

    func testTheSweepRemovesOnlyThisAppsUnwantedContainers() {
        let fake = FakeDockerEngine(socket: "/tmp/ot-unused-\(UUID().uuidString.prefix(6)).sock")
        func container(_ name: String, owner: String?, agent: Bool = true) -> ContainerSummary {
            var labels: [String: String] = agent ? ["overterm.agent-container": "1"] : [:]
            if let owner { labels["overterm.owner"] = owner }
            return fake.summary(fake.add(name: name, labels: labels))!
        }
        let listed = [
            container("kept", owner: "me"), container("orphaned", owner: "me"), container("crashed", owner: "me"),
            container("devs", owner: "dev"), container("unlabelled", owner: nil), container("users", owner: "me", agent: false),
        ]
        let records = [
            AgentContainerRecord(name: "kept", id: "x1", worktree: "/there", repository: "/r", image: "i", task: "t"),
            AgentContainerRecord(name: "orphaned", id: "x2", worktree: "/gone", repository: "/r", image: "i", task: "t"),
        ]
        let swept = AgentContainers.leftovers(listed, records: records, owner: "me", worktreeExists: { $0 == "/there" })
        XCTAssertEqual(swept.map(\.name), ["orphaned", "crashed"])
    }

    func testTheLaunchSweepOnTheFakeEngine() async throws {
        let socket = "/tmp/ot-sweep-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        fake.operatingSystem = "Docker Desktop"
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-sweep-\(UUID().uuidString.prefix(8))")
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        let store = AgentContainerStore(folder: folder)
        // No folder: never made one here, the engine isn't asked.
        let before = fake.requests.count
        let none = await AgentContainers.sweepAtLaunch(on: engine, store: store, registry: ContainerWorktrees(), owner: "me")
        XCTAssertEqual(none, [])
        XCTAssertEqual(fake.requests.count, before)

        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let live = FileManager.default.temporaryDirectory.path
        let crashed = fake.add(name: "crashed", image: "i", state: .running, labels: ["overterm.agent-container": "1", "overterm.owner": "me"])
        let other = fake.add(name: "devs", image: "i", state: .running, labels: ["overterm.agent-container": "1", "overterm.owner": "dev"])
        let kept = fake.add(name: "kept", image: "i", state: .exited, labels: ["overterm.agent-container": "1", "overterm.owner": "me"])
        fake.addVolume("overterm-claude-shop-1", size: 0, refCount: 0, labels: ["overterm.agent-identity": "1"])
        try store.save([AgentContainerRecord(name: "kept", id: kept, worktree: live, repository: "/r", image: "i", task: "t")])
        let removed = await AgentContainers.sweepAtLaunch(on: engine, store: store, registry: ContainerWorktrees(), owner: "me")
        XCTAssertEqual(removed, ["crashed"])
        XCTAssertNil(fake.summary(crashed))
        XCTAssertNotNil(fake.summary(other), "another app's is never swept")
        XCTAssertNotNil(fake.summary(kept), "a record that wants it keeps it")
        XCTAssertTrue(fake.volumeNames.contains("overterm-claude-shop-1"), "the identity stays")

        // The records can't be read: whose this one is isn't known, so it is
        // no leftover — not at this launch, nor at the next ones, when the
        // file is set aside and there are no records at all.
        try Data("[{\"name\":".utf8).write(to: store.file)
        for launch in 1...2 {
            let swept = await AgentContainers.sweepAtLaunch(on: engine, store: store, registry: ContainerWorktrees(), owner: "me")
            XCTAssertEqual(swept, [], "launch \(launch)")
            XCTAssertNotNil(fake.summary(kept), "launch \(launch)")
        }
        XCTAssertTrue(UnreadableFile.isAnyAside(of: store.file))
    }

    // MARK: Waking, top

    func testWakeUnpausesAPausedOneAndStartsAStoppedOne() async throws {
        let socket = "/tmp/ot-wake-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let paused = fake.add(name: "p", image: "i", state: .paused)
        let stopped = fake.add(name: "s", image: "i", state: .exited)
        try await AgentContainers.wake(paused, on: engine)
        try await AgentContainers.wake(stopped, on: engine)
        XCTAssertEqual(fake.summary(paused)?.state, .running)
        XCTAssertEqual(fake.summary(stopped)?.state, .running)
        XCTAssertTrue(fake.requests.contains { $0.contains("/containers/\(paused)/unpause") })
        XCTAssertFalse(fake.requests.contains { $0.contains("/containers/\(paused)/start") })

        fake.setTop("s", titles: ["UID", "PID", "PPID", "C", "STIME", "TTY", "TIME", "CMD"], processes: [["1000", "77", "1", "0", "10:00", "pts/0", "00:00:01", "claude"]])
        let top = try await engine.top(stopped)
        let rows = AgentContainerTop(container: "s", titles: top.titles, rows: top.processes)
        XCTAssertEqual(rows.processes, [.init(pid: "77", user: "1000", command: "claude")])
        fake.setExecAnswer("s", AgentContainerListening.command, stdout: "  0: 00000000:A410 00000000:0000 0A x\n")
        let read = try await engine.exec(stopped, AgentContainerListening.command)
        XCTAssertEqual(AgentContainerListening.parse(read.stdout).map(\.port), [42000])
    }

    // MARK: Suspend as pause

    @MainActor
    func testAContainerIsPausedOnlyOnceEveryPaneInItIsSuspended() {
        let panes = AgentContainerPanes()
        let box = AgentContainerPane(name: "c", worktree: "/w", image: "i", agent: .claude)
        panes.register(box, tag: "a")
        panes.register(box, tag: "b")
        panes.register(AgentContainerPane(name: "d", worktree: "/v", image: "i"), tag: "z")
        XCTAssertEqual(panes.suspension(of: ["a"], suspended: true).pause, [], "one pane of two")
        XCTAssertEqual(panes.suspension(of: ["b"], suspended: true).pause, ["c"])
        XCTAssertEqual(panes.suspension(of: ["b"], suspended: true).pause, [], "said once")
        XCTAssertEqual(panes.suspension(of: ["a"], suspended: false).unpause, ["c"])
        XCTAssertEqual(panes.suspension(of: ["nobody"], suspended: true).pause, [])
        XCTAssertEqual(panes.suspension(of: ["z"], suspended: true).pause, ["d"])
        panes.closed("z")
        XCTAssertFalse(panes.paused.contains("d"), "its last pane gone: not paused by us any more")
    }
}
