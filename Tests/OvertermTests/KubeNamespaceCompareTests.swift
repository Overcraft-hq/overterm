import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// Compare Namespace with… (K8S-N6): two namespaces kind by kind — objects
/// by hash, ConfigMaps by keys, Secrets by name — read as lists, never a
/// value kept.
@MainActor
final class KubeNamespaceCompareTests: XCTestCase {
    nonisolated(unsafe) private var fakes: [FakeKubeAPI] = []
    private static let configValue = "acme-nsc-config-V4q"
    private static let secretValue = "acme-nsc-secret-P8w"

    override func tearDown() {
        for api in fakes {
            XCTAssertEqual(api.requests.filter { $0.method != "GET" }, [], "only GETs")
            api.stop()
        }
        fakes = []
        super.tearDown()
    }

    private func startFake(_ name: String) throws -> (FakeKubeAPI, String) {
        let socket = "/tmp/otnc-\(name)-\(UInt32.random(in: 0...UInt32.max)).sock"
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

    private static func service(clusterIP: String, nodePort: Int, port: Int = 80) -> [String: Any] {
        [
            "kind": "Service", "metadata": ["name": "web", "namespace": "shop", "uid": UUID().uuidString, "resourceVersion": "\(nodePort)"],
            "spec": ["clusterIP": clusterIP, "clusterIPs": [clusterIP], "type": "NodePort", "ports": [["port": port, "nodePort": nodePort]], "selector": ["app": "web"]],
        ]
    }

    func testWhatEachClusterAssignsIsNotADifference() {
        XCTAssertEqual(
            KubeNamespaceCompare.hash(Self.service(clusterIP: "10.0.0.1", nodePort: 30001)), KubeNamespaceCompare.hash(Self.service(clusterIP: "10.9.9.9", nodePort: 31999)),
            "cluster IPs, node ports, uid and resourceVersion are each copy's own")
        XCTAssertNotEqual(
            KubeNamespaceCompare.hash(Self.service(clusterIP: "10.0.0.1", nodePort: 30001)),
            KubeNamespaceCompare.hash(Self.service(clusterIP: "10.0.0.1", nodePort: 30001, port: 8080)))
        let deployment: (String) -> [String: Any] = { revision in
            [
                "kind": "Deployment", "metadata": ["name": "web", "annotations": ["deployment.kubernetes.io/revision": revision]],
                "spec": ["replicas": 2], "status": ["readyReplicas": revision == "1" ? 2 : 0],
            ]
        }
        XCTAssertEqual(KubeNamespaceCompare.hash(deployment("1")), KubeNamespaceCompare.hash(deployment("7")), "its revision and status aren't")
    }

    func testAListIsReducedAsItIsRead() throws {
        let list: [String: Any] = [
            "kind": "ConfigMapList", "metadata": ["continue": "abc"],
            "items": [["metadata": ["name": "app"], "data": ["MODE": Self.configValue, "LEVEL": "info"], "binaryData": ["blob": "AAAA"]]],
        ]
        let reduced = KubeNamespaceCompare.prints(list: try JSONSerialization.data(withJSONObject: list), how: .keys)
        XCTAssertEqual(reduced.prints["app"], .keys(["LEVEL", "MODE", "blob"]))
        XCTAssertTrue(reduced.cut)
        XCTAssertFalse("\(reduced)".contains(Self.configValue), "a value is never kept")
    }

    func testSectionsSayWhatDiffersAndNeverOnlyWhereASideWasNotRead() {
        let kind = KubeNamespaceCompare.kinds.first { $0.how == .keys }!
        var here = KubeNamespaceCompare.Read()
        here.prints = ["app": .keys(["A", "B"]), "same": .keys(["X"]), "mine": .keys([])]
        var there = KubeNamespaceCompare.Read()
        there.prints = ["app": .keys(["A", "C"]), "same": .keys(["X"]), "theirs": .keys([])]
        let section = KubeNamespaceCompare.section(kind, here: here, there: there, sides: ("dev/shop", "stage/shop"))
        XCTAssertEqual(section.items.map { "\($0.name) \($0.verdict.rawValue)" }, ["app differs", "mine only here", "theirs only there", "same same"])
        XCTAssertEqual(section.items.first?.detail, "+B −C")
        XCTAssertEqual(section.differences, 3)
        XCTAssertFalse(section.items[0].opensDiff, "a ConfigMap's diff would show its values")
        there.refused = "forbidden"
        let refused = KubeNamespaceCompare.section(kind, here: here, there: there, sides: ("dev/shop", "stage/shop"))
        XCTAssertEqual(refused.items, [], "nothing is only here when there wasn't read")
        XCTAssertEqual(refused.notes, ["stage/shop: forbidden"])
        let secrets = KubeNamespaceCompare.kinds.first { $0.how == .name }!
        let named = KubeNamespaceCompare.section(
            secrets, here: .init(prints: ["db": .present]), there: .init(prints: ["db": .present]), sides: ("a", "b"))
        XCTAssertEqual(named.items.first?.verdict, .bothNamed)
        XCTAssertEqual(named.differences, 0)
    }

    func testTwoContextsAreReadAsListsSecretsAsRowsAndNoValueIsKept() async throws {
        let (dev, devSocket) = try startFake("dev")
        let (stage, stageSocket) = try startFake("stage")
        for (api, image, key) in [(dev, "nginx:1.25", "MODE"), (stage, "nginx:1.27", "LEVEL")] {
            api.add(
                "deployments.apps", "drift", namespace: "shop", values: ["Ready": "1/1"],
                fields: ["spec": ["replicas": 1, "template": ["spec": ["containers": [["name": "app", "image": image]]]]]])
            api.add("deployments.apps", "same", namespace: "shop", values: ["Ready": "1/1"], fields: ["spec": ["replicas": 3]])
            api.add("configmaps", "app", namespace: "shop", data: [key: Self.configValue])
            api.add("secrets", "db", namespace: "shop", data: ["password": Self.secretValue])
        }
        dev.add("services", "only-dev", namespace: "shop", fields: ["spec": ["ports": [["port": 80]]]])
        let sockets = ["fake-dev": devSocket, "fake-stage": stageSocket]
        func client(_ name: String) -> KubeClient { KubeClient(KubeSocketConnection(socket: sockets[name]!, context: name)) }
        let session = KubeNamespaceCompareSession(
            here: .init(context: "fake-dev", namespace: "shop", production: false), there: .init(context: "fake-stage", namespace: "shop", production: false))
        session.start(hereClient: client("fake-dev"), thereClient: client("fake-stage"), discovery: { _ in nil })
        let done = await eventually(10) { !session.reading }
        XCTAssertTrue(done)
        func items(_ resource: String) -> [String] {
            session.sections.first { $0.kind.kind.resource == resource }?.items.map { "\($0.name) \($0.verdict.rawValue)" } ?? []
        }
        XCTAssertEqual(items("deployments"), ["drift differs", "same same"])
        XCTAssertEqual(items("services"), ["only-dev only here"])
        XCTAssertEqual(items("configmaps"), ["app differs"])
        XCTAssertEqual(session.sections.first { $0.kind.kind.resource == "configmaps" }?.items.first?.detail, "+MODE −LEVEL")
        XCTAssertEqual(items("secrets"), ["db both, by name only"])
        XCTAssertEqual(session.sections.count, KubeNamespaceCompare.kinds.count)
        for api in [dev, stage] {
            let secrets = api.requests.filter { $0.path.contains("/secrets") }
            XCTAssertEqual(secrets.count, 1)
            XCTAssertEqual(secrets.first?.query["includeObject"], "None", "Secrets as Table rows only")
            XCTAssertTrue(secrets.first?.accept.contains("as=Table") == true, "\(String(describing: secrets.first?.accept))")
            XCTAssertTrue(api.requests.allSatisfy { $0.query["limit"] == String(KubeNamespaceCompare.limit) }, "every list one bounded page")
            XCTAssertFalse(api.requests.contains(where: \.isWatch))
        }
        let kept = "\(session.sections)"
        XCTAssertFalse(kept.contains(Self.configValue) || kept.contains(Self.secretValue), "no value kept")
    }
}
