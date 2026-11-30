import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

@MainActor
final class KubeNamespaceChangesTests: XCTestCase {
    nonisolated(unsafe) private var api: FakeKubeAPI!
    nonisolated(unsafe) private var socket: String!

    override func tearDown() { api?.stop() }

    private func start() throws -> KubeClient {
        socket = "/tmp/otkn-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        api.serveFlux()
        return KubeClient(KubeSocketConnection(socket: socket, context: "fake-dev"))
    }

    private let namespace = KubeObjectRef(context: "fake-dev", kind: KubeResourceKind.namespaces, namespace: nil, name: "shop")

    /// A namespace whose last hour holds a rollout, a scale, an OOMKill, a
    /// Helm upgrade, a Flux reconcile and a warning — and a day-old
    /// revision outside it.
    private func fill(now: Date) {
        let web = ["app": "web"]
        api.add(
            "deployments.apps", "web", namespace: "shop", labels: web,
            fields: ["spec": ["selector": ["matchLabels": web], "replicas": 2], "status": ["replicas": 2]])
        api.addRevision(
            of: "web", namespace: "shop", name: "web-old", revision: 1, image: "web:1", labels: web, created: now.addingTimeInterval(-20 * 3600))
        api.addRevision(of: "web", namespace: "shop", name: "web-new", revision: 2, image: "web:2", labels: web, created: now.addingTimeInterval(-20 * 60))
        api.addEvent(
            about: "deployments.apps", "web", namespace: "shop", reason: "ScalingReplicaSet", message: "Scaled up replica set web-new from 0 to 2",
            last: now.addingTimeInterval(-19 * 60), component: "deployment-controller")
        var pod = FakeKubeAPI.Pod()
        pod.restarts = 3
        pod.lastReason = "OOMKilled"
        pod.lastExitCode = 137
        pod.lastFinished = now.addingTimeInterval(-5 * 60)
        api.addPod("web-new-abcde", namespace: "shop", pod, labels: web)
        api.addEvent(
            about: "pods", "web-new-abcde", namespace: "shop", type: "Warning", reason: "BackOff", message: "Back-off restarting failed container",
            count: 4, last: now.addingTimeInterval(-4 * 60))
        api.addHelmRelease("web", namespace: "shop", revision: 3, modified: now.addingTimeInterval(-30 * 60))
        api.addFlux(
            "kustomizations.kustomize.toolkit.fluxcd.io", "apps", namespace: "shop", spec: ["path": "./deploy"],
            status: ["conditions": [["type": "Ready", "status": "True", "reason": "ReconciliationSucceeded"]]])
        api.addEvent(
            about: "kustomizations.kustomize.toolkit.fluxcd.io", "apps", namespace: "shop", reason: "ReconciliationSucceeded",
            message: "Reconciliation finished in 2s, next run in 5m0s", last: now.addingTimeInterval(-10 * 60), component: "kustomize-controller")
    }

    func testOneFeedOfTheNamespacesLastHour() async throws {
        let client = try start()
        let now = Date()
        fill(now: now)
        let session = KubeNamespaceChangesSession(ref: namespace, client: client)
        session.load()
        let end = Date().addingTimeInterval(10)
        while session.state != .loaded, Date() < end { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertEqual(session.state, .loaded, "\(session.state) \(session.notes)")
        let kinds = session.changes.map(\.kind)
        XCTAssertEqual(kinds.first, .warning, "newest first: \(session.changes.map { "\($0.kind) \($0.subject) \($0.title)" })")
        for kind in [KubeNamespaceChange.Kind.oomKill, .gitOps, .scale, .rollout, .helm] {
            XCTAssertTrue(kinds.contains(kind), "\(kind) in \(kinds)")
        }
        let rollout = session.changes.first { $0.kind == .rollout }
        XCTAssertEqual(rollout?.subject, "deploy/web")
        XCTAssertEqual(rollout?.objectKind, "Deployment")
        XCTAssertTrue(rollout?.title.contains("web:2") == true || rollout?.detail?.contains("web:2") == true, "\(String(describing: rollout))")
        XCTAssertEqual(session.changes.filter { $0.kind == .rollout }.count, 1, "the day-old revision is outside the hour")
        let oom = session.changes.first { $0.kind == .oomKill }
        XCTAssertEqual(oom?.subject, "pod/web-new-abcde")
        XCTAssertEqual(oom?.detail, "3 restarts, exit code 137")
        XCTAssertEqual(session.changes.first { $0.kind == .gitOps }?.subject, "Kustomization apps")
        XCTAssertEqual(session.changes.first { $0.kind == .helm }?.title, "Helm revision 3 · deployed")
        XCTAssertNil(session.changes.first { $0.kind == .helm }?.objectKind, "a release has no object of its own to open")

        // A day: the older revision too, nothing asked again.
        api.forgetRequests()
        session.show(window: 24 * 3600)
        let wider = Date().addingTimeInterval(5)
        while session.changes.filter({ $0.kind == .rollout }).count < 2, Date() < wider { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(session.changes.filter { $0.kind == .rollout || $0.kind == .restart }.count, 2)
        XCTAssertTrue(api.requests.isEmpty, "another window reads nothing")
    }

    func testReadsOnlyBoundedListsAndNoSecretWhole() async throws {
        let client = try start()
        fill(now: Date())
        let session = KubeNamespaceChangesSession(ref: namespace, client: client)
        session.load()
        let end = Date().addingTimeInterval(10)
        while session.state != .loaded, Date() < end { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertTrue(api.writes.isEmpty, "reads only")
        let lists = api.requests.filter { !$0.path.contains("secrets") && !$0.path.contains("configmaps") }
        XCTAssertTrue(lists.allSatisfy { $0.query["limit"] != nil }, "every list bounded: \(lists.map(\.path))")
        XCTAssertFalse(
            api.requests.contains { $0.path.hasPrefix("/api/v1/namespaces/shop/secrets/") }, "no Secret read whole: \(api.requests.map(\.path))")
    }

    func testPureEdges() {
        let since = Date(timeIntervalSince1970: 1000)
        let pod: [String: Any] = [
            "metadata": ["name": "p"],
            "status": [
                "containerStatuses": [
                    ["name": "app", "restartCount": 0, "lastState": [:]],
                    ["name": "side", "restartCount": 1, "lastState": ["terminated": ["reason": "Error", "exitCode": 1, "finishedAt": "1970-01-01T00:20:00Z"]]],
                ]
            ],
        ]
        let made = KubeNamespaceChanges.changes(replicaSets: [], controllerRevisions: [], events: [], pods: [pod], helm: [], since: since)
        XCTAssertEqual(made.changes.map(\.title), ["Restarted: side (Error)"], "a container never restarted says nothing")
        XCTAssertEqual(made.changes.first?.detail, "1 restart, exit code 1")
        let many = (0..<5).map { i -> [String: Any] in
            var copy = pod
            copy["metadata"] = ["name": "p\(i)"]
            return copy
        }
        let cut = KubeNamespaceChanges.changes(replicaSets: [], controllerRevisions: [], events: [], pods: many, helm: [], since: since, limit: 3)
        XCTAssertEqual(cut.changes.count, 3)
        XCTAssertEqual(cut.cut, 2)
        XCTAssertEqual(KubeNamespaceChanges.short("Deployment", "web"), "deploy/web")
        XCTAssertNil(KubeNamespaceChanges.short("Widget", "x"))
        XCTAssertEqual(KubeNamespaceChanges.windowSaid(3600), "1 h")
        XCTAssertEqual(KubeNamespaceChanges.windowSaid(86400), "24 h")
        XCTAssertTrue(namespace.hasHistory, "a namespace's detail has the History tab")
        XCTAssertTrue(namespace.isNamespace)
    }
}
