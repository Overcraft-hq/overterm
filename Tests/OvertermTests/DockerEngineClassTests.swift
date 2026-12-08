import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// DOCK-G1: an engine's class by its name and address, raised by hand
/// only; what each write asks on it; and agents' writes off on a remote or
/// production engine unless its entry allows them.
@MainActor
final class DockerEngineClassTests: XCTestCase {
    private func ssh(_ host: String, user: String? = nil) -> DockerEndpoint {
        DockerEndpoint(address: .ssh(DockerSSHTarget(user: user, host: host)), source: "DOCKER_HOST")
    }

    func testTheNameAndTheAddressSuggest() {
        let local = DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default")
        XCTAssertEqual(DockerEngineClassifier.suggested(local), .local)
        XCTAssertEqual(DockerEngineClassifier.suggested(DockerEndpoint(address: .tcp(host: "127.0.0.1", port: 2375), source: "DOCKER_HOST")), .local)
        XCTAssertEqual(DockerEngineClassifier.suggested(DockerEndpoint(address: .unix("/x.sock"), context: "orbstack", source: "context orbstack")), .local)
        XCTAssertEqual(DockerEngineClassifier.suggested(ssh("build-box.internal")), .remote)
        XCTAssertEqual(DockerEngineClassifier.suggested(DockerEndpoint(address: .tcp(host: "10.0.0.4", port: 2376), source: "DOCKER_HOST")), .remote)
        // Production by a word of the host or the context, wherever it is.
        XCTAssertEqual(DockerEngineClassifier.suggested(ssh("docker.prod.example.com")), .production)
        XCTAssertEqual(DockerEngineClassifier.suggested(ssh("prod2-docker")), .production)
        XCTAssertEqual(DockerEngineClassifier.suggested(ssh("live")), .production)
        XCTAssertEqual(
            DockerEngineClassifier.suggested(DockerEndpoint(address: .unix("/tmp/tunnel.sock"), context: "acme-prod", source: "context acme-prod")),
            .production, "a tunnel's socket on this Mac to a production engine")
        // Not a word: product, produce, delivery.
        XCTAssertEqual(DockerEngineClassifier.suggested(ssh("product-api.example.com")), .remote)
        XCTAssertEqual(DockerEngineClassifier.suggested(ssh("delivery")), .remote)
    }

    func testAHandChangeOnlyRaises() {
        let local = DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default")
        XCTAssertEqual(DockerEngineClassifier.classify(local, set: .production), .production)
        XCTAssertEqual(DockerEngineClassifier.classify(local, set: .remote), .remote)
        XCTAssertEqual(DockerEngineClassifier.classify(ssh("prod-box"), set: .local), .production, "local on a production name changes nothing")
        XCTAssertEqual(DockerEngineClassifier.classify(ssh("build-box"), set: .local), .remote)
        XCTAssertEqual(DockerEngineClassifier.classify(ssh("build-box"), set: nil), .remote)
    }

    func testTheEntryIsFoundByContextThenHost() {
        let entries = DockerEngineSettings.all(
            from: .entries([
                "acme": ["class": .string("production"), "writable": .bool(false)],
                "build-box": ["agentWrites": .bool(true)],
                "tcp://10.0.0.4:2376": ["class": .string("production")],
                "odd": ["class": .string("staging")],
            ]))
        let context = DockerEndpoint(address: .ssh(DockerSSHTarget(host: "build-box")), context: "acme", source: "context acme")
        XCTAssertEqual(DockerEngineClassifier.settings(of: context, in: entries), DockerEngineSettings(engineClass: .production, writable: false))
        XCTAssertEqual(DockerEngineClassifier.settings(of: ssh("build-box"), in: entries).agentWrites, true)
        XCTAssertEqual(
            DockerEngineClassifier.settings(of: DockerEndpoint(address: .tcp(host: "10.0.0.4", port: 2376), source: "DOCKER_HOST"), in: entries).engineClass,
            .production)
        XCTAssertNil(entries["odd"]?.engineClass, "a class Overterm doesn't know is none")
        XCTAssertEqual(DockerEngineClassifier.settings(of: ssh("elsewhere"), in: entries), DockerEngineSettings())
    }

    func testEachWriteAsks() {
        let runtime = DockerRuntime.engine
        let local = DockerEngineGuard(endpoint: DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default"), runtime: runtime, settings: [:])
        let remote = DockerEngineGuard(endpoint: ssh("build-box"), runtime: runtime, settings: [:])
        let production = DockerEngineGuard(endpoint: ssh("prod-box", user: "ops"), runtime: runtime, settings: [:])
        let writes: [DockerWrite] = [.remove, .down, .prune, .exec, .stop, .restart, .other]
        // Today's flow, nothing more, where it isn't production.
        for write in writes {
            XCTAssertEqual(local.gate(write), DockerWriteGate.none, "\(write)")
            XCTAssertEqual(remote.gate(write), DockerWriteGate.none, "\(write)")
        }
        XCTAssertEqual(production.name, "prod-box")
        for write in [DockerWrite.remove, .down, .prune, .exec] { XCTAssertEqual(production.gate(write), .typed("prod-box"), "\(write)") }
        XCTAssertEqual(production.gate(.stop), .plain)
        XCTAssertEqual(production.gate(.restart), .plain)
        XCTAssertEqual(production.gate(.other), DockerWriteGate.none, "start, pause: nothing more")
        XCTAssertEqual(DockerWrite.of(.stop), .stop)
        XCTAssertEqual(DockerWrite.of(.kill), .stop)
        XCTAssertEqual(DockerWrite.of(.restart), .restart)
        XCTAssertEqual(DockerWrite.of(.pause), .other)
        XCTAssertTrue(production.questionScope.hasPrefix(WriteConfirmation.productionMark), production.questionScope)
        XCTAssertTrue(production.questionScope.contains("Remote engine on prod-box"), production.questionScope)
        XCTAssertFalse(remote.questionScope.hasPrefix(WriteConfirmation.productionMark))
        XCTAssertEqual(production.label, "Production")
        XCTAssertNil(local.label)
        XCTAssertNil(remote.label)

        // Read-only: every write refused, production or not; nothing locked otherwise.
        let readOnly = DockerEngineGuard(endpoint: ssh("build-box"), runtime: runtime, settings: ["build-box": DockerEngineSettings(writable: false)])
        for write in writes {
            guard case .refused(let why) = readOnly.gate(write) else { return XCTFail("\(write) not refused") }
            XCTAssertTrue(why.contains("writable: false"), why)
        }
        XCTAssertEqual(readOnly.label, "Read-only")
        let named = DockerEngineGuard(
            endpoint: DockerEndpoint(address: .unix("/x.sock"), context: "acme-live", source: "context acme-live"), runtime: runtime, settings: [:])
        XCTAssertEqual(named.name, "acme-live", "a context on this Mac goes by its name")
        XCTAssertEqual(named.gate(.remove), .typed("acme-live"))
    }

    func testAgentsWriteOnlyOnALocalEngineByDefault() {
        let runtime = DockerRuntime.engine
        let local = DockerEngineGuard(endpoint: DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default"), runtime: runtime, settings: [:])
        XCTAssertNil(local.agentRefusal(agentWrites: true), "a local engine keeps docker.agentWrites")
        XCTAssertTrue(local.agentRefusal(agentWrites: false)?.contains("Agents only read Docker") == true)

        let remote = DockerEngineGuard(endpoint: ssh("build-box"), runtime: runtime, settings: [:])
        XCTAssertTrue(remote.agentRefusal(agentWrites: true)?.contains("remote engine build-box") == true, remote.agentRefusal(agentWrites: true) ?? "")
        let production = DockerEngineGuard(endpoint: ssh("prod-box"), runtime: runtime, settings: [:])
        XCTAssertTrue(production.agentRefusal(agentWrites: true)?.contains("production engine prod-box") == true)
        XCTAssertTrue(production.agentRefusal(agentWrites: true)?.contains("agentWrites: true") == true)

        let allowed = DockerEngineGuard(endpoint: ssh("prod-box"), runtime: runtime, settings: ["prod-box": DockerEngineSettings(agentWrites: true)])
        XCTAssertNil(allowed.agentRefusal(agentWrites: true), "allowed by its entry")
        XCTAssertNotNil(allowed.agentRefusal(agentWrites: false), "never past docker.agentWrites")
        let readOnly = DockerEngineGuard(
            endpoint: ssh("prod-box"), runtime: runtime, settings: ["prod-box": DockerEngineSettings(writable: false, agentWrites: true)])
        XCTAssertTrue(readOnly.agentRefusal(agentWrites: true)?.contains("read-only") == true)
        let localReadOnly = DockerEngineGuard(
            endpoint: DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default"), runtime: runtime,
            settings: ["unix:///var/run/docker.sock": DockerEngineSettings(writable: false)])
        XCTAssertTrue(localReadOnly.agentRefusal(agentWrites: true)?.contains("read-only") == true)
    }

    // MARK: Against the fake engine

    private var fake: FakeDockerEngine!
    private var web = ""

    private func connect(context: String?) async throws -> DockerModel {
        let socket = "/tmp/ot-dockerclass-\(UUID().uuidString.prefix(8)).sock"
        fake = FakeDockerEngine(socket: socket)
        try fake.start()
        let endpoint = DockerEndpoint(address: .unix(socket), context: context, source: context.map { "context \($0)" } ?? "test")
        let model = DockerModel(endpoint: { endpoint }, retries: [.milliseconds(50)])
        web = fake.add(name: "shop-web-1", image: "nginx:1.27", project: "shop", workingDir: "/w/shop", service: "web")
        model.start()
        let deadline = Date().addingTimeInterval(5)
        while model.containers.isEmpty || !model.connection.isRunning, Date() < deadline { try await Task.sleep(for: .milliseconds(20)) }
        return model
    }

    override func tearDown() async throws {
        DockerMCP.askOverride = nil
        DockerMCP.typedOverride = nil
        fake?.stop()
    }

    private func refusal(_ name: String, _ arguments: [String: Any], _ model: DockerModel) async -> String? {
        do {
            _ = try await DockerMCP.call(name, arguments, docker: model)
            return nil
        } catch {
            return (error as? BrowserMCP.ToolError)?.message ?? "\(error)"
        }
    }

    /// An agent's write on a production engine with no entry: refused
    /// before anything is asked or sent.
    func testAnAgentsWriteOnProductionIsRefusedUnasked() async throws {
        let model = try await connect(context: "acme-prod")
        defer { model.stop() }
        XCTAssertEqual(model.engineGuard?.engineClass, .production)
        var asked = 0
        DockerMCP.askOverride = { _ in
            asked += 1
            return true
        }
        let said = await refusal("docker_action", ["container": "shop-web-1", "action": "stop"], model)
        XCTAssertTrue(said?.contains("production engine acme-prod") == true, said ?? "done")
        XCTAssertEqual(asked, 0)
        XCTAssertTrue(fake.requests.allSatisfy { !$0.hasPrefix("POST /containers") }, "\(fake.requests.suffix(3))")
        // Reads stay.
        let list = try await DockerMCP.call("docker_containers", [:], docker: model)
        XCTAssertNotNil(list["content"])
    }

    /// The local engine keeps today's flow: asked, naming the engine, no
    /// name typed.
    func testAnAgentsWriteOnTheLocalEngineIsAskedNamingIt() async throws {
        let model = try await connect(context: nil)
        defer { model.stop() }
        XCTAssertEqual(model.engineGuard?.engineClass, .local)
        var question = ""
        DockerMCP.askOverride = {
            question = $0
            return true
        }
        _ = try await DockerMCP.call("docker_action", ["container": "shop-web-1", "action": "stop"], docker: model)
        XCTAssertTrue(question.contains("on this Mac"), question)
        XCTAssertFalse(question.contains("Type "), "no name to type: \(question)")
    }

    /// On production an agent's exec takes the engine's name typed: a
    /// wrong one is refused with nothing run, the right one allowed.
    func testAProductionExecTakesTheNameTyped() async throws {
        let model = try await connect(context: "acme-prod")
        defer { model.stop() }
        var question = ""
        DockerMCP.typedOverride = {
            question = $0
            return "acme"
        }
        do {
            _ = try await DockerMCP.allow("An agent wants to run this in “shop-web-1”", "ls", write: .exec, docker: model)
            XCTFail("a wrong name allowed it")
        } catch {
            XCTAssertTrue((error as? BrowserMCP.ToolError)?.message.contains("wasn't acme-prod") == true, "\(error)")
        }
        XCTAssertTrue(question.contains(WriteConfirmation.productionMark), question)
        XCTAssertTrue(question.contains("Type acme-prod"), question)
        DockerMCP.typedOverride = { _ in " acme-prod " }
        let allowed = try await DockerMCP.allow("An agent wants to run this in “shop-web-1”", "ls", write: .exec, docker: model)
        XCTAssertTrue(allowed)
        DockerMCP.typedOverride = { _ in nil }
        let declined = try await DockerMCP.allow("An agent wants to run this in “shop-web-1”", "ls", write: .exec, docker: model)
        XCTAssertFalse(declined)
        // Stop on production: a plain Allow, no name.
        DockerMCP.typedOverride = { _ in
            XCTFail("a stop asked for a name"); return nil
        }
        DockerMCP.askOverride = { _ in true }
        let stop = try await DockerMCP.allow("An agent wants to stop “shop-web-1”", "nginx", write: .stop, docker: model)
        XCTAssertTrue(stop)
    }

    /// The page: a production remove goes to the typed question with the
    /// engine's name, a stop to a plain question, a start straight through;
    /// a local engine's remove is today's question.
    func testThePageAsksAsTheClassSays() async throws {
        let model = try await connect(context: "acme-prod")
        defer { model.stop() }
        let page = DockerPageModel(docker: model)
        var typed: [(title: String, name: String, destroys: Bool)] = []
        var plain: [String] = []
        var destroyed: [String] = []
        var actions = DockerActions(run: { _, _ in }, confirm: { title, detail, _, _ in plain.append(title + "\n" + detail) }, open: { _ in }, copy: { _ in }, settings: {})
        actions.destroy = { title, _, _, _ in destroyed.append(title) }
        actions.confirmTyped = { title, _, _, name, destroys, _ in typed.append((title, name, destroys)) }
        page.actions = actions
        let container = try XCTUnwrap(model.container(web))
        page.confirmRemove([container])
        XCTAssertEqual(typed.map(\.name), ["acme-prod"])
        XCTAssertEqual(typed.first?.destroys, true)
        XCTAssertTrue(destroyed.isEmpty)
        page.act(.stop, on: [container])
        XCTAssertEqual(plain.count, 1)
        XCTAssertTrue(plain.first?.contains(WriteConfirmation.productionMark) == true && plain.first?.contains("context acme-prod") == true, plain.first ?? "")
        let shell = try XCTUnwrap(page.verbs(for: container).first { $0.title == "Shell in a Tab" })
        shell.perform()
        XCTAssertEqual(typed.last?.name, "acme-prod")
        XCTAssertEqual(typed.last?.destroys, false, "a shell deletes nothing")
        // The shell in the detail's Terminal tab is asked the same, before
        // any terminal is made.
        var made: [String] = []
        page.actions?.makeTerminal = { command in
            made.append(command)
            return nil
        }
        let asked = typed.count
        try XCTUnwrap(page.verbs(for: container).first { $0.title == "Shell" }).perform()
        XCTAssertEqual(typed.count, asked + 1)
        XCTAssertEqual(typed.last?.name, "acme-prod")
        XCTAssertTrue(made.isEmpty, "asked first: nothing made until the name is typed")
        let requests = fake.requests.count
        page.act(.pause, on: [container])
        XCTAssertEqual(plain.count, 1, "a pause asks nothing more")
        let deadline = Date().addingTimeInterval(3)
        while fake.requests.count == requests, Date() < deadline { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(fake.requests.dropFirst(requests).contains { $0.contains("/pause") }, "\(fake.requests.suffix(3))")
    }

    /// `writable: false` makes nothing new either: New Volume… and New
    /// Network… are refused with why, and nothing reaches the engine.
    func testAReadOnlyEngineMakesNoVolumeOrNetwork() async throws {
        Settings.shared.set("docker.engines", .entries(["build-box": ["writable": .bool(false)]]))
        defer { Settings.shared.set("docker.engines", nil) }
        let model = try await connect(context: "build-box")
        defer { model.stop() }
        XCTAssertNotNil(model.engineGuard?.readOnlyReason)
        let page = DockerPageModel(docker: model)
        var alerts: [String] = []
        var actions = DockerActions(run: { _, _ in }, confirm: { _, _, _, _ in }, open: { _ in }, copy: { _ in }, settings: {})
        actions.alert = { _, why in alerts.append(why) }
        page.actions = actions
        let requests = fake.requests.count
        page.createVolume("scratch")
        page.createNetwork("backend")
        XCTAssertEqual(alerts.count, 2, "each refusal said")
        XCTAssertTrue(alerts.allSatisfy { $0.contains("writable: false") }, "\(alerts)")
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertFalse(fake.requests.dropFirst(requests).contains { $0.contains("/volumes/create") || $0.contains("/networks/create") }, "\(fake.requests.suffix(3))")
    }

    func testTheLocalPageIsUnchanged() async throws {
        let model = try await connect(context: nil)
        defer { model.stop() }
        let page = DockerPageModel(docker: model)
        var destroyed: [String] = []
        var asked = 0
        var actions = DockerActions(run: { _, _ in }, confirm: { _, _, _, _ in asked += 1 }, open: { _ in }, copy: { _ in }, settings: {})
        actions.destroy = { title, _, _, _ in destroyed.append(title) }
        actions.confirmTyped = { _, _, _, _, _, _ in XCTFail("a local engine asked for a name") }
        page.actions = actions
        let container = try XCTUnwrap(model.container(web))
        page.confirmRemove([container])
        XCTAssertEqual(destroyed, ["Remove “shop-web-1”?"])
        page.act(.stop, on: [container])
        XCTAssertEqual(asked, 0, "a stop asks nothing")
    }
}
