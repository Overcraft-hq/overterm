import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// An agent container's network and Codex in it (docs/architecture.md,
/// Agent containers, "The network" and "Codex"): the create requests per
/// mode, the egress's network, container and config, the egress script's
/// decisions and a live run of it on 127.0.0.1, the settings, and Codex's
/// launch line read back through zsh — against the fake engine, never the
/// user's Docker.
final class AgentContainerNetworkTests: XCTestCase {
    private let repo = "/Users/me/workspace/shop"

    private func spec(_ network: AgentContainerNetwork, ports: [Int] = [3000, 3001]) -> AgentContainerSpec {
        AgentContainerSpec(
            name: "overterm-shop-feat-x", image: "overterm/agent:3",
            checkout: .init(
                worktree: repo + "/.worktrees/feat-x", gitDir: repo + "/.git/worktrees/feat-x", commonDir: repo + "/.git", hasWorktreesFolder: true),
            task: "feat/x", limits: .init(memory: 4 << 30, cpus: 4, pids: 2048), ports: ports, network: network,
            claudeVolume: AgentContainerSpec.claudeVolumeName(repository: repo), codexVolume: AgentContainerSpec.codexVolumeName(repository: repo),
            home: "/Users/me")
    }

    private func json(_ data: Data) throws -> [String: Any] { try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any]) }

    // MARK: The agent's container

    func testOpenKeepsTodaysCreateRequest() throws {
        let body = try json(try spec(.open).createBody())
        let host = try XCTUnwrap(body["HostConfig"] as? [String: Any])
        XCTAssertEqual(host["NetworkMode"] as? String, "bridge")
        XCTAssertNotNil((host["PortBindings"] as? [String: Any])?["3000/tcp"], "open publishes its ports itself")
        let env = body["Env"] as? [String] ?? []
        XCTAssertFalse(env.contains { $0.uppercased().hasPrefix("HTTPS_PROXY=") || $0.hasPrefix("HTTP_PROXY=") }, "\(env)")
        XCTAssertTrue(env.contains("CODEX_HOME=/home/agent/.codex"), "\(env)")
        XCTAssertFalse(spec(.open).line().contains("--network"))
    }

    func testAPolicyPutsItOnItsInternalNetworkBehindTheProxy() throws {
        for mode in [AgentContainerNetwork.internet, .allowed] {
            let made = spec(mode)
            let body = try json(try made.createBody())
            let host = try XCTUnwrap(body["HostConfig"] as? [String: Any])
            XCTAssertEqual(host["NetworkMode"] as? String, "overterm-shop-feat-x-net", mode.rawValue)
            XCTAssertTrue((host["PortBindings"] as? [String: Any] ?? [:]).isEmpty, "the egress publishes the ports, not the agent's container")
            let env = body["Env"] as? [String] ?? []
            for name in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
                XCTAssertTrue(env.contains("\(name)=http://egress:3128"), "\(name): \(env)")
            }
            XCTAssertTrue(env.contains("NO_PROXY=egress,localhost,127.0.0.1,::1"), "\(env)")
            XCTAssertFalse(env.contains { $0.contains("host.docker.internal") }, "nothing names the Mac")
            let line = made.line()
            XCTAssertTrue(line.contains("--network overterm-shop-feat-x-net"), line)
            XCTAssertFalse(line.contains(" -p "), line)
            // Both identity volumes, each the repository's own.
            let mounts = (host["Mounts"] as? [[String: Any]] ?? []).compactMap { $0["Target"] as? String }
            XCTAssertTrue(mounts.contains("/home/agent/.claude") && mounts.contains("/home/agent/.codex"), "\(mounts)")
        }
        XCTAssertNotEqual(AgentContainerSpec.codexVolumeName(repository: repo), AgentContainerSpec.claudeVolumeName(repository: repo))
        XCTAssertNotEqual(AgentContainerSpec.codexVolumeName(repository: repo), AgentContainerSpec.codexVolumeName(repository: repo + "2"))
    }

    func testTheBridgeIsReachedInEveryMode() {
        XCTAssertEqual(AgentContainerSpec.bridgeURL(port: 51234, paneTag: "T"), "http://host.docker.internal:51234/mcp/T")
        XCTAssertEqual(AgentContainerSpec.bridgeURL(port: 51234, paneTag: "T", network: .internet), "http://egress:8765/mcp/T")
        XCTAssertEqual(AgentContainerSpec.bridgeURL(port: 51234, paneTag: "T", network: .allowed), "http://egress:8765/mcp/T")
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-net-\(UUID().uuidString.prefix(8))/mcp")
        addTeardownBlock { try? FileManager.default.removeItem(at: folder.deletingLastPathComponent()) }
        let file = AgentContainerPanes.writeConfig(port: 51234, tag: "T", into: folder, network: .allowed)
        let text = file.flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
        XCTAssertTrue(text.contains("http://egress:8765/mcp/T"), text)
        XCTAssertFalse(text.contains("host.docker.internal"), text)
        // The egress is never proxied to: the bridge's name is in NO_PROXY.
        XCTAssertTrue(AgentContainerEgress.noProxy.split(separator: ",").contains("egress"))
    }

    // MARK: The egress

    func testTheEgressBodies() throws {
        let egress = AgentEgressSpec(for: spec(.allowed), configFolder: "/Users/me/Library/Application Support/Overterm/agent-containers/x/egress")
        XCTAssertNil(egress.refusal)
        XCTAssertEqual(egress.name, "overterm-shop-feat-x-egress")
        let network = try json(try egress.networkBody())
        XCTAssertEqual(network["Name"] as? String, "overterm-shop-feat-x-net")
        XCTAssertEqual(network["Internal"] as? Bool, true)
        let body = try json(try egress.createBody())
        let host = try XCTUnwrap(body["HostConfig"] as? [String: Any])
        XCTAssertEqual(host["NetworkMode"] as? String, "bridge")
        XCTAssertEqual(host["ReadonlyRootfs"] as? Bool, true)
        XCTAssertEqual(host["CapDrop"] as? [String], ["ALL"])
        XCTAssertEqual(host["SecurityOpt"] as? [String], ["no-new-privileges"])
        let binding = ((host["PortBindings"] as? [String: Any])?["3000/tcp"] as? [[String: String]])?.first
        XCTAssertEqual(binding?["HostIp"], "127.0.0.1", "published on this Mac's loopback only")
        let mounts = host["Mounts"] as? [[String: Any]] ?? []
        XCTAssertEqual(mounts.count, 1)
        XCTAssertEqual(mounts.first?["ReadOnly"] as? Bool, true)
        XCTAssertEqual(mounts.first?["Target"] as? String, "/etc/overterm-egress")
        XCTAssertEqual(body["User"] as? String, "1000:1000")
        XCTAssertEqual(body["Cmd"] as? [String], ["python3", "-I", "/usr/local/lib/overterm/egress.py", "/etc/overterm-egress/config.json"])
        let connect = try json(try egress.connectBody(container: "abc"))
        XCTAssertEqual((connect["EndpointConfig"] as? [String: Any])?["Aliases"] as? [String], ["egress"])

        // The config: the allow list only where it is the rule, normalized.
        let config = try json(egress.config(allow: [" API.Anthropic.com. ", "*.githubusercontent.com", "", "api.anthropic.com"], bridgePort: 51234))
        XCTAssertEqual(config["mode"] as? String, "allowed")
        XCTAssertEqual(config["allow"] as? [String], ["api.anthropic.com", "*.githubusercontent.com"])
        XCTAssertEqual(config["bridgePort"] as? Int, 51234)
        XCTAssertEqual(config["ports"] as? [Int], [3000, 3001])
        XCTAssertEqual(config["target"] as? String, "overterm-shop-feat-x")
        let internet = AgentEgressSpec(for: spec(.internet), configFolder: "/x")
        XCTAssertEqual(try json(internet.config(allow: ["a.com"], bridgePort: nil))["allow"] as? [String], [])

        // Refused: an open network has none; ports that are its own; a path that climbs.
        XCTAssertNotNil(AgentEgressSpec(for: spec(.open), configFolder: "/x").refusal)
        XCTAssertNotNil(AgentEgressSpec(for: spec(.allowed, ports: [3128]), configFolder: "/x").refusal)
        XCTAssertNotNil(AgentEgressSpec(for: spec(.allowed), configFolder: "/x/../y").refusal)
        XCTAssertNotNil(AgentEgressSpec(for: spec(.allowed), configFolder: "relative").refusal)
    }

    func testMadeBehindItsEgressAndRemovedWithItOnTheFakeEngine() async throws {
        let socket = "/tmp/ot-agent-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        fake.operatingSystem = "Docker Desktop"
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-\(UUID().uuidString.prefix(8))", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: root) }
        let repoURL = root.appendingPathComponent("shop", isDirectory: true)
        try FileManager.default.createDirectory(at: repoURL, withIntermediateDirectories: true)
        for args in [["init", "-q", "-b", "main"], ["commit", "-q", "--allow-empty", "-m", "init"], ["worktree", "add", "-q", "-b", "feat/x", ".worktrees/feat-x"]] {
            _ = try await Git.run(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"] + args, in: repoURL)
        }
        let checkout = try await AgentContainers.checkout(of: repoURL.appendingPathComponent(".worktrees/feat-x"))
        let folder = root.appendingPathComponent("store", isDirectory: true)
        let store = AgentContainerStore(folder: folder)
        let registry = ContainerWorktrees()
        let name = AgentContainerSpec.containerName(repository: checkout.repository, branch: "feat/x")
        let made = AgentContainerSpec(
            name: name, image: AgentContainers.image, checkout: checkout, task: "feat/x", ports: [3000], network: .allowed,
            codexVolume: AgentContainerSpec.codexVolumeName(repository: checkout.repository), owner: "test-owner", home: "/nonexistent-home")

        let record = try await AgentContainers.make(made, on: engine, store: store, registry: registry)
        XCTAssertEqual(record.networkMode, .allowed)
        let egressID = try XCTUnwrap(record.egress)
        // The network: internal, made first; the egress on the bridge and joined to it as `egress`.
        let network = try XCTUnwrap(fake.network(named: name + "-net"))
        XCTAssertEqual(network.Internal, true)
        XCTAssertNotNil(network.Containers?[egressID], "the egress is on the agent's network")
        let egress = try XCTUnwrap(fake.created(egressID))
        XCTAssertEqual(egress.HostConfig?.NetworkMode, "bridge")
        XCTAssertEqual(egress.HostConfig?.ReadonlyRootfs, true)
        XCTAssertEqual(egress.HostConfig?.PortBindings?["3000/tcp"]?.first?.HostIp, "127.0.0.1")
        let agent = try XCTUnwrap(fake.created(record.id))
        XCTAssertEqual(agent.HostConfig?.NetworkMode, name + "-net")
        XCTAssertTrue(agent.HostConfig?.PortBindings?.isEmpty ?? true)
        // Its config written where the egress reads it, the defaults' hosts in it.
        let config = AgentContainers.egressFolder(name, in: folder).appendingPathComponent("config.json")
        let text = try String(contentsOf: config, encoding: .utf8)
        XCTAssertTrue(text.contains("api.anthropic.com") && text.contains("\"allowed\""), text)
        let order = fake.requests.filter { $0.hasPrefix("POST") }
        let net = order.firstIndex { $0.contains("/networks/create") }
        let created = order.firstIndex { $0.contains("/containers/create?name=\(name)-egress") }
        let own = order.firstIndex { $0.contains("/containers/create?name=\(name)") && !$0.contains("-egress") }
        XCTAssertTrue(net! < created! && created! < own!, "\(order)")

        // Woken: the egress first, then the agent's; stopped both.
        try await AgentContainers.wake(record, on: engine, in: folder)
        XCTAssertEqual(fake.summary(egressID)?.state, .running)
        XCTAssertEqual(fake.summary(record.id)?.state, .running)
        await AgentContainers.stop(record, on: engine)
        XCTAssertEqual(fake.summary(egressID)?.state, .exited)
        XCTAssertEqual(fake.summary(record.id)?.state, .exited)

        // A leftover egress whose agent no record names is swept; one whose record is there, kept.
        let listed = try await engine.containers(all: true)
        XCTAssertTrue(AgentContainers.leftovers(listed, records: [record], owner: "test-owner", worktreeExists: { _ in true }).isEmpty)
        XCTAssertEqual(
            Set(AgentContainers.leftovers(listed, records: [], owner: "test-owner", worktreeExists: { _ in true }).map(\.Id)), [record.id, egressID])

        // Removed: the three of them.
        try await AgentContainers.remove(record, on: engine, store: store, registry: registry)
        XCTAssertNil(fake.summary(record.id))
        XCTAssertNil(fake.summary(egressID))
        XCTAssertNil(fake.network(named: name + "-net"))
        XCTAssertTrue(store.load().isEmpty)
    }

    /// An agent's container and its egress share a long name's start: the
    /// fake engine once gave them one id (the name's bytes cut to 64 hex).
    func testTheFakeEngineGivesLongNamesTheirOwnIds() {
        let fake = FakeDockerEngine(socket: "/tmp/ot-unused-\(UUID().uuidString.prefix(6)).sock")
        let agent = fake.add(name: "overterm-ot-agent-network-feat-fenced")
        let egress = fake.add(name: "overterm-ot-agent-network-feat-fenced-egress")
        XCTAssertNotEqual(agent, egress)
        XCTAssertEqual(agent.count, 64)
        XCTAssertTrue(agent.allSatisfy(\.isHexDigit))
    }

    func testAFailedCreateLeavesNoEgressBehind() async throws {
        let socket = "/tmp/ot-agent-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        fake.operatingSystem = "Docker Desktop"
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix(socket), context: nil, source: "test"))
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ot-agent-\(UUID().uuidString.prefix(8))", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: root) }
        let repoURL = root.appendingPathComponent("shop", isDirectory: true)
        try FileManager.default.createDirectory(at: repoURL, withIntermediateDirectories: true)
        _ = try await Git.run(["init", "-q", "-b", "main"], in: repoURL)
        let checkout = try await AgentContainers.checkout(of: repoURL)
        let store = AgentContainerStore(folder: root.appendingPathComponent("store"))
        let name = AgentContainerSpec.containerName(repository: checkout.repository, branch: "main")
        // The agent's name taken already: its create is refused (409) after the egress was made.
        fake.add(name: name, image: "x", state: .exited)
        let made = AgentContainerSpec(name: name, image: AgentContainers.image, checkout: checkout, task: "main", network: .internet, home: "/nonexistent-home")
        do {
            try await AgentContainers.make(made, on: engine, store: store, registry: ContainerWorktrees())
            XCTFail("made over a taken name")
        } catch {}
        XCTAssertNil(fake.network(named: name + "-net"))
        let left = try await engine.containers(all: true)
        XCTAssertFalse(left.contains { $0.name == name + "-egress" })
    }

    // MARK: The egress script

    private var script: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/agent-container/egress.py")
    }

    private func python(_ arguments: [String], environment: [String: String] = [:]) throws -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        process.arguments = ["-I", script.path] + arguments
        process.environment = environment.merging(["PATH": "/usr/bin:/bin"]) { a, _ in a }
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func testTheEgressDecides() throws {
        guard FileManager.default.isExecutableFile(atPath: "/usr/bin/python3") else { throw XCTSkip("no python3") }
        let allow = ["OVERTERM_EGRESS_ALLOW": "api.anthropic.com,*.githubusercontent.com"]
        func decide(_ mode: String, _ host: String, _ port: Int, _ addresses: [String]) throws -> String {
            try python(["--decide", mode, host, String(port)] + addresses, environment: allow)
        }
        // Internet only: any public name, never this Mac or a private range — whatever the name.
        XCTAssertTrue(try decide("internet", "example.com", 443, ["93.184.215.14"]).hasPrefix("allowed"))
        XCTAssertTrue(try decide("internet", "example.com", 8443, ["93.184.215.14"]).hasPrefix("allowed"))
        for local in ["127.0.0.1", "192.168.65.254", "10.0.0.5", "172.17.0.1", "169.254.169.254", "100.64.0.1", "::1", "fd00::1", "::ffff:127.0.0.1"] {
            XCTAssertTrue(try decide("internet", "rebind.example", 443, [local]).hasPrefix("refused"), local)
        }
        XCTAssertTrue(try decide("internet", "host.docker.internal", 80, ["192.168.65.254"]).hasPrefix("refused"))
        // Only the public of mixed answers is dialled.
        XCTAssertEqual(try decide("internet", "mixed.example", 443, ["127.0.0.1", "93.184.215.14"]), "allowed 93.184.215.14")
        // Allowed hosts only: the list, ports 80 and 443.
        XCTAssertTrue(try decide("allowed", "api.anthropic.com", 443, ["160.79.104.10"]).hasPrefix("allowed"))
        XCTAssertTrue(try decide("allowed", "API.Anthropic.com.", 443, ["160.79.104.10"]).hasPrefix("allowed"))
        XCTAssertTrue(try decide("allowed", "objects.githubusercontent.com", 443, ["185.199.108.133"]).hasPrefix("allowed"))
        XCTAssertTrue(try decide("allowed", "githubusercontent.com", 443, ["185.199.108.133"]).hasPrefix("refused"), "*.name isn't the name")
        XCTAssertTrue(try decide("allowed", "example.com", 443, ["93.184.215.14"]).hasPrefix("refused not an allowed host"))
        XCTAssertTrue(try decide("allowed", "api.anthropic.com", 22, ["160.79.104.10"]).hasPrefix("refused port"))
        XCTAssertTrue(try decide("allowed", "api.anthropic.com", 443, ["127.0.0.1"]).hasPrefix("refused"))
        XCTAssertTrue(try decide("open", "example.com", 443, ["93.184.215.14"]).hasPrefix("refused"), "an egress is only ever a policy's")
    }

    /// A free TCP port on 127.0.0.1, as the kernel hands one out.
    private func freePort() -> Int {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        defer { close(fd) }
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        address.sin_port = 0
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafePointer(to: &address) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.bind(fd, $0, length) } }
        _ = withUnsafeMutablePointer(to: &address) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { getsockname(fd, $0, &length) } }
        return Int(UInt16(bigEndian: address.sin_port))
    }

    /// One request through a TCP connection, its answer's first line.
    private func ask(_ port: Int, _ text: String) async throws -> String {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global().async {
                let fd = socket(AF_INET, SOCK_STREAM, 0)
                defer { close(fd) }
                var address = sockaddr_in()
                address.sin_family = sa_family_t(AF_INET)
                address.sin_addr.s_addr = inet_addr("127.0.0.1")
                address.sin_port = UInt16(port).bigEndian
                var timeout = timeval(tv_sec: 5, tv_usec: 0)
                setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
                let connected = withUnsafePointer(to: &address) {
                    $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) }
                }
                guard connected == 0 else { return continuation.resume(throwing: POSIXError(.ECONNREFUSED)) }
                _ = text.withCString { send(fd, $0, strlen($0), 0) }
                var buffer = [UInt8](repeating: 0, count: 4096)
                let count = recv(fd, &buffer, buffer.count, 0)
                let answer = String(decoding: buffer.prefix(max(count, 0)), as: UTF8.self)
                continuation.resume(returning: answer.components(separatedBy: "\r\n").first ?? "")
            }
        }
    }

    /// What a program just started answers, asked again until it is there: a
    /// busy machine takes half a minute to start Python.
    private func answer(_ port: Int, _ text: String, of process: Process, like wanted: String) async throws -> String {
        let deadline = ContinuousClock.now + .seconds(90)
        var last = "no answer"
        while process.isRunning, ContinuousClock.now < deadline {
            do {
                last = try await ask(port, text)
                if last.contains(wanted) { return last }
            } catch { last = "\(error)" }
            try await Task.sleep(for: .milliseconds(100))
        }
        return process.isRunning ? last : "it ended: \(last)"
    }

    /// The script run as the egress runs it, on this Mac's loopback: a
    /// request for this Mac refused, the bridge's port forwarded to a
    /// stand-in bridge — nothing leaves the machine.
    func testTheEgressRefusesThisMacAndForwardsTheBridge() async throws {
        guard FileManager.default.isExecutableFile(atPath: "/usr/bin/python3") else { throw XCTSkip("no python3") }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-egress-\(UUID().uuidString.prefix(8))", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        // A stand-in bridge: Python's own HTTP server on a port of its own.
        let bridgePort = freePort()
        let bridge = Process()
        bridge.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        bridge.arguments = ["-I", "-m", "http.server", String(bridgePort), "--bind", "127.0.0.1", "--directory", folder.path]
        bridge.standardOutput = FileHandle.nullDevice
        bridge.standardError = FileHandle.nullDevice
        try bridge.run()
        defer { bridge.terminate() }
        let proxyPort = freePort()
        let listen = freePort()
        let config: [String: Any] = [
            "mode": "internet", "allow": [String](), "proxyPort": proxyPort, "bridgeListen": listen, "bridgeHost": "127.0.0.1",
            "bridgePort": bridgePort, "target": "", "ports": [Int](),
        ]
        let file = folder.appendingPathComponent("config.json")
        try JSONSerialization.data(withJSONObject: config).write(to: file)
        let egress = Process()
        egress.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        egress.arguments = ["-I", script.path, file.path]
        let said = folder.appendingPathComponent("said")
        FileManager.default.createFile(atPath: said.path, contents: nil)
        let output = try FileHandle(forWritingTo: said)
        egress.standardOutput = output
        egress.standardError = output
        try egress.run()
        defer { egress.terminate() }
        func log() -> String { (try? String(contentsOf: said, encoding: .utf8)) ?? "" }

        let refused = try await answer(proxyPort, "CONNECT 127.0.0.1:\(bridgePort) HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", of: egress, like: "403")
        guard refused.contains("403") else { return XCTFail("the egress refuses this Mac: \(refused) \(log())") }
        let local = try await ask(proxyPort, "GET http://localhost:\(bridgePort)/ HTTP/1.1\r\nHost: localhost\r\n\r\n")
        XCTAssertTrue(local.contains("403"), local)
        // The stand-in bridge up first, then through the forward.
        let get = "GET / HTTP/1.1\r\nHost: egress\r\nConnection: close\r\n\r\n"
        let direct = try await answer(bridgePort, get, of: bridge, like: "200")
        guard direct.contains("200") else { return XCTFail("the stand-in bridge answers: \(direct)") }
        let forwarded = try await answer(listen, get, of: egress, like: "200")
        XCTAssertTrue(forwarded.contains("200"), "the bridge's forward reaches it: \(forwarded) \(log())")
    }

    // MARK: Settings

    @MainActor
    func testTheSettings() throws {
        let network = try XCTUnwrap(SettingsSchema.all.first { $0.key == "agents.containerNetwork" })
        XCTAssertEqual(network.defaultValue, .string("open"), "open stays the default: the owner decides")
        XCTAssertTrue(network.heldWhenEditedOutside)
        let hosts = try XCTUnwrap(SettingsSchema.all.first { $0.key == "agents.containerAllowedHosts" })
        XCTAssertTrue(hosts.heldWhenEditedOutside)
        XCTAssertEqual(hosts.defaultValue, .list(AgentContainerEgress.defaultAllowedHosts))
        for host in ["api.anthropic.com", "api.openai.com", "registry.npmjs.org", "github.com", "pypi.org"] {
            XCTAssertTrue(AgentContainerEgress.defaultAllowedHosts.contains(host), host)
        }
        XCTAssertEqual(AgentContainerNetwork.from("allowed"), .allowed)
        XCTAssertEqual(AgentContainerNetwork.from("nonsense"), .open)
        XCTAssertEqual(AgentContainerEgress.normalized(["A.com", "a.com.", "  ", "[::1]"]), ["a.com", "::1"])
    }

    func testTheChipSaysWhich() {
        let box = AgentContainerPane(name: "c", worktree: "/r", image: "i", agent: .claude)
        XCTAssertEqual(box.chip, "container · network: open, this Mac's local services too")
        var internet = box
        internet.network = .internet
        XCTAssertEqual(internet.chip, "container · network: internet only")
        var allowed = box
        allowed.network = .allowed
        XCTAssertEqual(AgentSandbox.said(.contained(allowed), agent: .claude)?.text, "container · network: allowed hosts only")
        XCTAssertTrue(allowed.help.contains("Settings"), allowed.help)
        let notes = AgentContainerOffer.notes(imageBuilt: true, image: "i", hasTask: false, hasPin: false, network: .allowed, agent: .codex)
        XCTAssertFalse(notes.joined().isEmpty)
    }

    // MARK: Codex

    func testCodexRunsWithTheContainerAsItsSandbox() {
        XCTAssertEqual(AgentContainerLaunch.added(.codex, arguments: ""), "--sandbox danger-full-access")
        XCTAssertNil(AgentContainerLaunch.added(.codex, arguments: "--sandbox read-only"), "the person's own choice is kept")
        XCTAssertNil(AgentContainerLaunch.added(.codex, arguments: "-s workspace-write"))
        XCTAssertNil(AgentContainerLaunch.added(.codex, arguments: "--dangerously-bypass-approvals-and-sandbox"))
        XCTAssertNil(AgentContainerLaunch.added(.claude, arguments: ""))
        XCTAssertTrue(AgentContainerOffer.agents.contains(.codex))
    }

    /// Codex's launch line in a policy container, read back through zsh
    /// (the pane's shell; `docker` a function printing its words) and its
    /// script through bash (the container's; `codex` printing its own):
    /// the bridge by the egress, the pane's own path, the sandbox flag.
    func testCodexsLaunchLineReadBackThroughZsh() throws {
        var launch = AgentLaunch.make(.codex, .init(serving: true))
        if let added = AgentContainerLaunch.added(.codex, arguments: launch.arguments) { launch.arguments += " " + added }
        let script = Agent.codex.command(launch)
        let line = AgentContainerSpec.execLine(
            container: "overterm-shop-feat-x", worktree: "/r/shop", script: script, passing: ["OVERTERM_MCP_TOKEN"],
            bridge: AgentContainerNetwork.allowed.bridge(port: 51234))
        let suffix = " && exit"
        XCTAssertTrue(line.hasSuffix(suffix), line)

        func run(_ shell: String, _ arguments: [String], _ environment: [String: String]) throws -> [String] {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: shell)
            process.arguments = arguments
            process.environment = environment.merging(["PATH": "/usr/bin:/bin"]) { a, _ in a }
            let pipe = Pipe()
            process.standardOutput = pipe
            process.standardError = pipe
            try process.run()
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return String(decoding: data, as: UTF8.self).split(separator: "\n").map(String.init)
        }
        let words = try run("/bin/zsh", ["-f", "-c", "docker() { printf '%s\\n' \"$@\"; }\n" + line.dropLast(suffix.count)], ["OVERTERM_TAB_ID": "TAG-1"])
        XCTAssertTrue(words.contains("OVERTERM_MCP_URL=http://egress:8765/mcp/TAG-1"), "\(words)")
        XCTAssertFalse(words.contains { $0.contains("host.docker.internal") }, "\(words)")
        let inner = try XCTUnwrap(words.last)
        XCTAssertTrue(inner.contains("--sandbox danger-full-access"), inner)

        // Inside: the URL expanded from the exec's environment, the token by its name only.
        let codex = try run(
            "/bin/bash", ["-c", "codex() { printf '%s\\n' \"$@\"; }\n" + inner.replacingOccurrences(of: "; bash -l; true", with: "")],
            ["OVERTERM_MCP_URL": "http://egress:8765/mcp/TAG-1"])
        XCTAssertTrue(codex.contains { $0.contains("mcp_servers.") && $0.contains("url=") && $0.contains("http://egress:8765/mcp/TAG-1") }, "\(codex)")
        XCTAssertTrue(codex.contains { $0.contains("bearer_token_env_var") && $0.contains("OVERTERM_MCP_TOKEN") }, "\(codex)")
        XCTAssertEqual(Array(codex.suffix(2)), ["--sandbox", "danger-full-access"], "\(codex)")
    }

    func testTheImageInstallsCodexPinnedAndChecked() throws {
        let file = script.deletingLastPathComponent().appendingPathComponent("Dockerfile")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertNotNil(text.range(of: #"ARG CODEX_VERSION=\d+\.\d+\.\d+"#, options: .regularExpression))
        XCTAssertNotNil(text.range(of: #"ARG CODEX_SHA256_ARM64=[0-9a-f]{64}"#, options: .regularExpression), "arm64's digest pinned")
        XCTAssertNotNil(text.range(of: #"ARG CODEX_SHA256_AMD64=[0-9a-f]{64}"#, options: .regularExpression), "amd64's digest pinned")
        XCTAssertTrue(text.contains("sha256sum -c"), "checked before it is installed")
        XCTAssertTrue(text.contains("egress.py"))
        XCTAssertEqual(AgentContainers.image, "overterm/agent:3")
    }
}
