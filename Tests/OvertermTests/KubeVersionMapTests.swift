import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// Which version runs where (K8S-N11): a workload's images and rollout
/// time in each pinned context, production read only on a press.
@MainActor
final class KubeVersionMapTests: XCTestCase {
    nonisolated(unsafe) private var fakes: [FakeKubeAPI] = []

    override func tearDown() {
        for api in fakes {
            XCTAssertEqual(api.requests.filter { $0.method != "GET" }, [], "only GETs")
            api.stop()
        }
        fakes = []
        super.tearDown()
    }

    private func startFake(_ name: String) throws -> (FakeKubeAPI, String) {
        let socket = "/tmp/otvm-\(name)-\(UInt32.random(in: 0...UInt32.max)).sock"
        let api = FakeKubeAPI(socket: socket)
        try api.start()
        fakes.append(api)
        api.addNamespace("shop")
        return (api, socket)
    }

    private func eventually(_ seconds: Double = 5, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return condition()
    }

    private static let deployments = KubeResourceKind(
        group: "apps", version: "v1", resource: "deployments", kind: "Deployment", singular: "deployment", namespaced: true, verbs: ["get", "list", "watch"])

    private static func deployment(image: String, sidecar: String? = nil) -> [String: Any] {
        var containers: [[String: Any]] = [["name": "app", "image": image, "env": [["name": "DB_PASSWORD", "value": "acme-vm-pw-Z9"]]]]
        if let sidecar { containers.append(["name": "side", "image": sidecar]) }
        return [
            "spec": ["replicas": 1, "selector": ["matchLabels": ["app": "web"]], "template": ["spec": ["containers": containers]]],
            "status": [
                "conditions": [
                    ["type": "Available", "status": "True", "lastUpdateTime": "2026-11-01T00:00:00Z"],
                    ["type": "Progressing", "status": "True", "reason": "NewReplicaSetAvailable", "lastUpdateTime": "2026-12-01T10:00:00Z"],
                ]
            ],
        ]
    }

    func testTheImagesAndTheRolloutTimeAreAllThatIsTaken() {
        var object = Self.deployment(image: "ghcr.io/acme/web:main-1a2b3c4d", sidecar: "envoyproxy/envoy@sha256:0123456789abcdef0123")
        var spec = object["spec"] as! [String: Any]
        spec["template"] = [
            "spec": ["initContainers": [["name": "migrate", "image": "acme/migrate:2.0"]], "containers": (((spec["template"] as! [String: Any])["spec"] as! [String: Any])["containers"])!]
        ]
        object["spec"] = spec
        let running = KubeVersionMap.running(object)
        XCTAssertEqual(running.images, ["acme/migrate:2.0", "ghcr.io/acme/web:main-1a2b3c4d", "envoyproxy/envoy@sha256:0123456789abcdef0123"])
        XCTAssertEqual(running.said, "migrate:2.0, web:main-1a2b3c4d, envoy@0123456789ab")
        XCTAssertEqual(running.commit, "1a2b3c4")
        XCTAssertEqual(running.since, KubeTime.date("2026-12-01T10:00:00Z"), "the Progressing condition's, once its ReplicaSet is available")
        XCTAssertFalse("\(running)".contains("acme-vm-pw-Z9"), "nothing else of the object is kept")
        // No such condition: the newest manager's write.
        let statefulSet: [String: Any] = [
            "metadata": ["creationTimestamp": "2026-01-01T00:00:00Z", "managedFields": [["time": "2026-11-20T00:00:00Z"], ["time": "2026-11-25T00:00:00Z"]]],
            "spec": ["template": ["spec": ["containers": [["image": "redis:7"]]]]],
        ]
        XCTAssertEqual(KubeVersionMap.running(statefulSet).since, KubeTime.date("2026-11-25T00:00:00Z"))
        XCTAssertNil(KubeVersionMap.running(statefulSet).commit, "a version tag isn't a commit")
        XCTAssertEqual(KubeVersionMap.age(KubeTime.date("2026-12-01T10:00:00Z"), now: KubeTime.date("2026-12-01T13:00:00Z")!), "3h ago")
    }

    func testCellsHoldProductionAndSayWhatDiffers() {
        let list = KubeContextList(
            contexts: [KubeWritesTests.context("fake-dev"), KubeWritesTests.context("fake-stage"), KubeWritesTests.context("acme-prod")], current: "fake-dev")
        XCTAssertTrue(list.context(named: "acme-prod")?.isProduction == true)
        var cells = KubeVersionMap.cells(here: "fake-dev", pinned: ["fake-stage", "acme-prod", "fake-dev", "gone"], contexts: list)
        XCTAssertEqual(cells.map(\.context), ["fake-dev", "fake-stage", "acme-prod", "gone"], "the detail's first, each once")
        XCTAssertEqual(cells.map(\.state), [.waiting, .waiting, .held, .notRead("not in the kubeconfig")])
        XCTAssertTrue(cells[0].isHere)
        cells[0].state = .read(.init(images: ["acme/web:1.4"], since: nil))
        cells[1].state = .read(.init(images: ["acme/web:1.5"], since: nil))
        XCTAssertEqual(KubeVersionMap.match(cells[1], against: cells[0].running), .differs)
        XCTAssertEqual(KubeVersionMap.match(cells[0], against: cells[0].running), .same)
        XCTAssertEqual(KubeVersionMap.match(cells[2], against: cells[0].running), .unknown)
        let text = KubeVersionMap.text(cells, name: "deployment/web", now: Date())
        XCTAssertTrue(text.contains("fake-stage: web:1.5 — differs"), text)
        XCTAssertTrue(text.contains("acme-prod (production): not read — production, read on a press"), text)
        // A production context the detail shows is the detail's: never held.
        XCTAssertEqual(KubeVersionMap.cells(here: "acme-prod", pinned: [], contexts: list).first?.state, .waiting)
    }

    func testOfferedOnWorkloadsOnly() {
        func ref(_ group: String, _ resource: String) -> KubeObjectRef {
            KubeObjectRef(
                context: "a", kind: KubeResourceKind(group: group, version: "v1", resource: resource, kind: "", singular: "", namespaced: true, verbs: []),
                namespace: "shop", name: "x")
        }
        XCTAssertTrue(KubeVersionMap.offered(ref("apps", "deployments")))
        XCTAssertTrue(KubeVersionMap.offered(ref("apps", "statefulsets")))
        XCTAssertTrue(KubeVersionMap.offered(ref("argoproj.io", "rollouts")))
        XCTAssertFalse(KubeVersionMap.offered(ref("", "pods")))
        XCTAssertFalse(KubeVersionMap.offered(ref("", "secrets")))
    }

    func testEachPinnedContextIsOneGetAndProductionWaitsForItsPress() async throws {
        let (stage, stageSocket) = try startFake("stage")
        let (prod, prodSocket) = try startFake("prod")
        let (other, otherSocket) = try startFake("other")
        stage.add("deployments.apps", "web", namespace: "shop", values: ["Ready": "1/1"], fields: Self.deployment(image: "acme/web:1.5"))
        prod.add("deployments.apps", "web", namespace: "shop", values: ["Ready": "1/1"], fields: Self.deployment(image: "acme/web:1.4"))
        _ = other
        let list = KubeContextList(
            contexts: ["fake-dev", "fake-stage", "acme-prod", "fake-other"].map { KubeWritesTests.context($0) }, current: "fake-dev")
        let sockets = ["fake-stage": stageSocket, "acme-prod": prodSocket, "fake-other": otherSocket]
        let ref = KubeObjectRef(context: "fake-dev", kind: Self.deployments, namespace: "shop", name: "web")
        let session = KubeVersionMapSession()
        var here = Self.deployment(image: "acme/web:1.4")
        here["metadata"] = ["name": "web", "namespace": "shop"]
        session.show(
            ref: ref, here: here, pinned: ["fake-stage", "acme-prod", "fake-other"], contexts: list, discovery: { _ in nil },
            target: { context in KubeClient(KubeSocketConnection(socket: sockets[context.name]!, context: context.name)) })
        XCTAssertEqual(session.cells.first?.running?.images, ["acme/web:1.4"], "the detail's own object, not read again")
        let read = await eventually { session.cells[1].running != nil && session.cells[3].state == .absent }
        XCTAssertTrue(read, "\(session.cells.map(\.state))")
        XCTAssertEqual(session.cells[1].running?.images, ["acme/web:1.5"])
        XCTAssertEqual(KubeVersionMap.match(session.cells[1], against: session.cells[0].running), .differs)
        XCTAssertEqual(stage.requests.map(\.path), ["/apis/apps/v1/namespaces/shop/deployments/web"], "one GET")
        XCTAssertEqual(session.cells[2].state, .held)
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(prod.requests, [], "production isn't read unasked")
        session.refresh()
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(prod.requests, [], "nor by Refresh")
        session.read("acme-prod")
        let pressed = await eventually { session.cells[2].running != nil }
        XCTAssertTrue(pressed, "\(session.cells.map(\.state))")
        XCTAssertEqual(KubeVersionMap.match(session.cells[2], against: session.cells[0].running), .same)
        XCTAssertEqual(prod.requests.map(\.path), ["/apis/apps/v1/namespaces/shop/deployments/web"])
        session.hide(KubeObjectRef(context: "fake-dev", kind: Self.deployments, namespace: "shop", name: "other"))
        XCTAssertFalse(session.cells.isEmpty, "another detail's hide leaves this one")
        session.hide(ref)
        XCTAssertEqual(session.cells, [])
    }
}
