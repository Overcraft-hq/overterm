import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes

/// A pod's connection: its forward found, started again for the person
/// alone, once for two — played kubectls over `FakeKubeAPI`.
@MainActor
final class DatabaseOriginPodTests: XCTestCase {
    nonisolated(unsafe) private var api: FakeKubeAPI!
    nonisolated(unsafe) private var socket: String!
    private let launches = KubeForwardsTests.Launches()

    override func setUp() async throws {
        socket = "/tmp/otdo-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        for name in ["db-0", "db-1"] {
            api.addPod(name, namespace: "shop", FakeKubeAPI.Pod(image: "postgres:16", ports: [FakeKubeAPI.ContainerPort(5432)]), labels: ["app": "db"])
        }
        api.addPod("pg-abc-1", namespace: "shop", FakeKubeAPI.Pod(image: "postgres:16", ports: [FakeKubeAPI.ContainerPort(5432)]), labels: ["app": "pg"])
        let template: [String: Any] = ["spec": ["containers": [["name": "db", "image": "postgres:16", "ports": [["containerPort": 5432]]]]]]
        api.add("statefulsets.apps", "db", namespace: "shop", fields: ["spec": ["selector": ["matchLabels": ["app": "db"]], "template": template]])
        api.add("deployments.apps", "pg", namespace: "shop", fields: ["spec": ["selector": ["matchLabels": ["app": "pg"]], "template": template]])
        api.add("services", "pg", namespace: "shop", fields: ["spec": ["selector": ["app": "pg"], "ports": [["port": 6432, "targetPort": 5432, "protocol": "TCP"]]]])
        api.add(
            "endpointslices.discovery.k8s.io", "pg-x", namespace: "shop", labels: ["kubernetes.io/service-name": "pg"],
            fields: ["endpoints": [["conditions": ["ready": true], "targetRef": ["kind": "Pod", "name": "pg-abc-1"]]]])
    }

    override func tearDown() async throws {
        XCTAssertEqual(api.writes, [], "only GETs")
        api.stop()
    }

    private static func context(_ name: String = "fake-dev", _ kind: KubeContextClass = .remote) -> KubeContext {
        KubeContext(
            name: name, cluster: name, server: "http://127.0.0.1:1", namespace: "shop", user: "anonymous", auth: KubeAuth.none, file: nil, contextClass: kind,
            settings: KubeContextSettings())
    }

    private func model() -> KubernetesModel {
        let socket = self.socket!
        let model = KubernetesModel(proxies: KubeProxies())
        let list = KubeContextList(contexts: [Self.context(), Self.context("fake-prod", .production)], current: "fake-dev")
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        model.connectOverride = { context in KubeSocketConnection(socket: socket, context: context.name) }
        model.statusOverride = { _ in .open }
        model.access.run = { _, _, _ in .yes }
        return model
    }

    private func forwards() -> KubeForwards {
        let socket = self.socket!, launches = launches
        let forwards = KubeForwards(
            client: { context in KubeClient(KubeSocketConnection(socket: socket, context: context.name)) }, canI: { _, _ in .yes },
            launch: { _, spec, pinned in
                try? await Task.sleep(for: .milliseconds(50))
                let played = KubeForwardsTests.Played(pid: pid_t(43000 + launches.played.count), pod: pinned.pod, local: spec.localPort)
                launches.add(played)
                return played
            })
        forwards.podCheckInterval = .milliseconds(50)
        forwards.processCheckInterval = .milliseconds(20)
        forwards.backoffScale = 0.01
        return forwards
    }

    private func connection(_ owner: DatabaseOrigin.Pod.Owner, _ name: String, port: Int = 5432, pod: String? = nil, context: String = "fake-dev") -> DatabaseConnection {
        var connection = DatabaseConnection(name: "db", kind: .postgres)
        connection.host = "127.0.0.1"
        connection.port = 35432
        connection.origin = DatabaseOrigin(.pod(DatabaseOrigin.Pod(context: context, namespace: "shop", owner: owner, name: name, pod: pod, port: port)))
        return connection
    }

    private func port(_ connection: DatabaseConnection, _ model: KubernetesModel, _ forwards: KubeForwards, byPerson: Bool = true) async throws -> Int {
        try await KubeDatabaseOrigin.address(of: connection, model: model, forwards: forwards, byPerson: byPerson, isPortBound: { _ in false }).port
    }

    func testAnEndedForwardIsStartedOnceForTwoWhoAsk() async throws {
        let model = model(), forwards = forwards()
        defer { forwards.stopAll() }
        let connection = connection(.deployment, "pg")
        let one = Task { @MainActor in try await self.port(connection, model, forwards) }
        let two = Task { @MainActor in try await self.port(connection, model, forwards) }
        let ports = [try await one.value, try await two.value]
        XCTAssertEqual(ports, [35432, 35432], "the port it was saved with, free")
        XCTAssertEqual(launches.played.map(\.pod), ["pg-abc-1"])
        XCTAssertEqual(forwards.forwards.count, 1)

        // The pod replaced, its forward stopped: again, to the Deployment's next.
        let id = try XCTUnwrap(forwards.forwards.first?.id)
        forwards.stop(id)
        api.deletePod("pg-abc-1", namespace: "shop")
        api.addPod("pg-def-2", namespace: "shop", FakeKubeAPI.Pod(image: "postgres:16", ports: [FakeKubeAPI.ContainerPort(5432)]), labels: ["app": "pg"])
        _ = try await port(connection, model, forwards)
        XCTAssertEqual(launches.played.map(\.pod), ["pg-abc-1", "pg-def-2"])
    }

    func testAnyoneElseUsesOneRunningAndStartsNone() async throws {
        let model = model(), forwards = forwards()
        defer { forwards.stopAll() }
        let connection = connection(.statefulset, "db", pod: "db-1")
        do {
            _ = try await port(connection, model, forwards, byPerson: false)
            XCTFail("it was reached")
        } catch { XCTAssertTrue("\(error.localizedDescription)".contains("only you start one"), "\(error)") }
        XCTAssertTrue(forwards.forwards.isEmpty && launches.played.isEmpty)
        XCTAssertTrue(api.requests.isEmpty, "nothing asked of the cluster: \(api.requests.map(\.path))")
        _ = try await port(connection, model, forwards)
        XCTAssertEqual(launches.played.map(\.pod), ["db-1"], "the one it was made from, while ready")
        let theirs = try await port(connection, model, forwards, byPerson: false)
        XCTAssertEqual(theirs, 35432)
        XCTAssertEqual(launches.played.count, 1)
    }

    func testAStatefulSetsNextPodWhenItsOwnIsGone() async throws {
        let model = model(), forwards = forwards()
        defer { forwards.stopAll() }
        api.deletePod("db-1", namespace: "shop")
        _ = try await port(connection(.statefulset, "db", pod: "db-1"), model, forwards)
        XCTAssertEqual(launches.played.map(\.pod), ["db-0"])
        do {
            _ = try await port(connection(.statefulset, "gone"), model, forwards)
            XCTFail("reached")
        } catch { XCTAssertTrue(error.localizedDescription.contains("sts/gone is gone"), "\(error)") }
    }

    func testProductionIsAskedFirst() async throws {
        let model = model(), forwards = forwards(), asked = KubeDatabaseOrigin.askProduction
        defer {
            forwards.stopAll()
            KubeDatabaseOrigin.askProduction = asked
        }
        var questions: [String] = []
        KubeDatabaseOrigin.askProduction = { what, context in
            questions.append("\(what) on \(context.name)")
            return false
        }
        do {
            _ = try await port(connection(.deployment, "pg", context: "fake-prod"), model, forwards)
            XCTFail("reached")
        } catch { XCTAssertTrue(error.localizedDescription.contains("production"), "\(error)") }
        XCTAssertEqual(questions, ["deploy/pg:5432 in shop on fake-prod"])
        XCTAssertTrue(launches.played.isEmpty)
        do {
            _ = try await port(connection(.deployment, "pg", context: "left"), model, forwards)
            XCTFail("reached")
        } catch { XCTAssertTrue(error.localizedDescription.contains("no longer in the kubeconfig"), "\(error)") }
    }

    /// `d` on a workload and on a Service: what is forwarded, and what the connection remembers.
    func testDOpensAWorkloadsAndAServices() async throws {
        let model = model(), forwards = forwards()
        defer { forwards.stopAll() }
        let page = KubernetesPageModel(model: model, forwards: forwards)
        page.isPortBound = { _ in false }
        var opened: [DockerDatabaseGuess.Guess] = []
        var actions = KubernetesActions(run: { _ in }, settings: { _ in }, copy: { _ in }, copySecret: { _ in })
        actions.openDatabase = { opened.append($0) }
        page.actions = actions
        model.show()
        defer { model.hide() }
        let deadline = Date().addingTimeInterval(8)
        while model.rows.count == 0, Date() < deadline { try await Task.sleep(for: .milliseconds(20)) }
        for (kind, name, owner, port) in [
            (KubeResourceKind.deployments, "pg", DatabaseOrigin.Pod.Owner.deployment, 5432), (.statefulSets, "db", .statefulset, 5432), (.services, "pg", .service, 6432),
        ] {
            let before = opened.count
            page.openInDatabase(KubeObjectRef(context: "fake-dev", kind: kind, namespace: "shop", name: name))
            while opened.count == before, page.commandProblem == nil, Date() < deadline { try await Task.sleep(for: .milliseconds(20)) }
            XCTAssertNil(page.commandProblem)
            guard case .pod(let pod)? = opened.last?.connection.origin?.place else { return XCTFail("no origin for \(name)") }
            XCTAssertEqual(pod, DatabaseOrigin.Pod(context: "fake-dev", namespace: "shop", owner: owner, name: name, pod: owner == .statefulset ? "db-0" : nil, port: port))
            XCTAssertEqual(opened.last?.connection.name, "\(name) · fake-dev/shop")
        }
        XCTAssertEqual(forwards.forwards.map(\.spec.target.description).sorted(), ["deploy/pg", "pod/db-0", "svc/pg"])
    }

    func testAPodsOwnerIsReadFromIt() {
        func pod(_ kind: String, _ name: String, hash: String? = nil) -> [String: Any] {
            ["metadata": ["labels": hash.map { ["pod-template-hash": $0] } ?? [:], "ownerReferences": [["kind": kind, "name": name, "controller": true]]]]
        }
        XCTAssertTrue(KubeDatabase.controller(of: pod("StatefulSet", "db"))! == (.statefulset, "db"))
        XCTAssertTrue(KubeDatabase.controller(of: pod("ReplicaSet", "pg-5f6", hash: "5f6"))! == (.deployment, "pg"))
        XCTAssertNil(KubeDatabase.controller(of: pod("ReplicaSet", "pg", hash: nil)))
        XCTAssertNil(KubeDatabase.controller(of: pod("Job", "load")))
        XCTAssertNil(KubeDatabase.controller(of: [:]))
        XCTAssertTrue(KubeDatabaseOrigin.isMember("db-12", of: "db"))
        XCTAssertFalse(KubeDatabaseOrigin.isMember("db-replica-0", of: "db"))
        XCTAssertFalse(KubeDatabaseOrigin.isMember("db-", of: "db"))
    }
}
