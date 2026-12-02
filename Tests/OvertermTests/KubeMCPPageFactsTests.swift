import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// `k8s_health`, `k8s_tree` and `k8s_helm` (K8S-G10) against `FakeKubeAPI`
/// on a socket of the test's own, through a `KubernetesModel` whose
/// kubeconfig is two fictional contexts — never ~/.kube: what the page
/// already holds answered with no request, only while fresh and of the
/// same cluster; else one bounded read of their own; a Secret named in a
/// tree, never read; a Helm release's values masked, one record read, none
/// on production without the person's leave. Every test ends with only
/// GETs, and no Secret's object read but a Helm record.
@MainActor
final class KubeMCPPageFactsTests: XCTestCase {
    nonisolated(unsafe) private var api: FakeKubeAPI!
    nonisolated(unsafe) private var socket: String!
    private lazy var model: KubernetesModel = makeModel()

    nonisolated static let secretValue = "pagefacts-secret-value-Zq81"
    nonisolated static let password = "pagefacts-helm-pw-Rk27"

    override func setUpWithError() throws {
        socket = "/tmp/otkf-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        api.addNamespace("payments")
        seed()
        api.addHelmRelease("web", namespace: "shop", revision: 1, status: "superseded", config: ["image": ["tag": "1.25"]])
        api.addHelmRelease("web", namespace: "shop", revision: 2, config: ["auth": ["password": Self.password], "image": ["tag": "1.27"]])
        api.addHelmRelease("pay", namespace: "payments", status: "failed")
        MainActor.assumeIsolated { KubeMCP.forgetDiscoveries() }
    }

    override func tearDown() {
        if let api {
            XCTAssertEqual(api.writes, [], "only GETs")
            XCTAssertEqual(api.subresourceRequests, [], "no subresource")
            let secretGETs = api.requests.filter { $0.path.contains("/secrets/") }
            XCTAssertTrue(secretGETs.allSatisfy { $0.path.contains("/secrets/sh.helm.release.v1.") }, "no Secret read but a Helm record: \(secretGETs)")
            XCTAssertFalse(api.requests.contains { $0.path.contains("/configmaps/") }, "no ConfigMap read")
            api.stop()
        }
        api = nil
    }

    private func makeModel() -> KubernetesModel {
        let model = KubernetesModel(proxies: KubeProxies())
        let list = Self.list()
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        let socket = self.socket!
        model.connectOverride = { context in KubeSocketConnection(socket: socket, context: context.name) }
        model.statusOverride = { _ in .open }
        return model
    }

    /// fake-dev (remote, namespace shop) and fake-prod (production); `cluster` another cluster under fake-dev's name.
    nonisolated static func list(cluster: String? = nil) -> KubeContextList {
        let contexts = ["fake-dev", "fake-prod"].map { name in
            let clusterName = name == "fake-dev" ? cluster ?? name : name
            return KubeContext(
                name: name, cluster: clusterName, server: "http://127.0.0.1:1", namespace: "shop", user: "fake-user-\(name)", auth: KubeAuth.none,
                file: nil, contextClass: KubeClassifier.classify(context: name, cluster: clusterName, set: nil), settings: KubeContextSettings())
        }
        return KubeContextList(contexts: contexts, current: "fake-dev")
    }

    /// The shop: Deployment web on :latest without probes, using a Secret
    /// (its value never read) and a ConfigMap that isn't there, its
    /// ReplicaSet and pods (one crashing), a Service selecting them and one
    /// selecting nothing.
    nonisolated private func seed() {
        api.add(
            "deployments.apps", "web", namespace: "shop", values: ["Ready": "1/2"],
            fields: [
                "spec": [
                    "replicas": 2, "selector": ["matchLabels": ["app": "web"]],
                    "template": [
                        "metadata": ["labels": ["app": "web"]],
                        "spec": [
                            "containers": [
                                [
                                    "name": "app", "image": "nginx:latest", "envFrom": [["configMapRef": ["name": "web-env"]]],
                                    "env": [["name": "DB_PASSWORD", "valueFrom": ["secretKeyRef": ["name": "web-db", "key": "password"]]]],
                                ]
                            ]
                        ],
                    ],
                ],
                "status": ["observedGeneration": 0, "replicas": 2, "readyReplicas": 1, "updatedReplicas": 2, "availableReplicas": 1],
            ])
        let deployUID = api.uid("deployments.apps", "web", namespace: "shop")!
        api.add(
            "replicasets.apps", "web-7d9", namespace: "shop", labels: ["app": "web"],
            fields: [
                "metadata": ["ownerReferences": [["apiVersion": "apps/v1", "kind": "Deployment", "name": "web", "uid": deployUID, "controller": true]]],
                "spec": ["replicas": 2], "status": ["replicas": 2, "readyReplicas": 1],
            ])
        let setUID = api.uid("replicasets.apps", "web-7d9", namespace: "shop")!
        for (name, status) in [("web-7d9-a", "Running"), ("web-7d9-b", "CrashLoopBackOff")] {
            var pod = FakeKubeAPI.Pod(status: status)
            if status != "Running" { pod.ready = 0 }
            api.addPod(name, namespace: "shop", pod, labels: ["app": "web"])
            api.setFields(
                "pods", name, namespace: "shop",
                ["metadata": ["ownerReferences": [["apiVersion": "apps/v1", "kind": "ReplicaSet", "name": "web-7d9", "uid": setUID, "controller": true]]]])
        }
        api.add("secrets", "web-db", namespace: "shop", values: ["Type": "Opaque"], data: ["password": Self.secretValue])
        api.add("services", "web", namespace: "shop", fields: ["spec": ["selector": ["app": "web"], "ports": [["port": 80, "protocol": "TCP"]]]])
        api.add("services", "idle", namespace: "shop", fields: ["spec": ["selector": ["app": "nobody"], "ports": [["port": 80, "protocol": "TCP"]]]])
    }

    private func pageSelected() async throws {
        guard model.selectedName == nil else { return }
        model.reloadContexts()
        try await until(5, "a context selected") { model.selectedName != nil }
    }

    private func until(_ seconds: Double, _ what: String, _ condition: () -> Bool) async throws {
        let end = Date().addingTimeInterval(seconds)
        while !condition() {
            guard Date() < end else { return XCTFail("timed out: \(what)") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func text(_ name: String, _ arguments: [String: Any] = [:]) async throws -> String {
        try await pageSelected()
        let result = try await KubeMCP.call(name, arguments, kubernetes: model)
        XCTAssertNil(result["isError"], "\(name): \(result)")
        return ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    private func refused(_ name: String, _ arguments: [String: Any]) async throws -> String? {
        try await pageSelected()
        do {
            _ = try await KubeMCP.call(name, arguments, kubernetes: model)
            return nil
        } catch let error as BrowserMCP.ToolError {
            return error.message
        }
    }

    private func assertClean(_ text: String, file: StaticString = #filePath, line: UInt = #line) {
        for needle in [Self.secretValue, Data(Self.secretValue.utf8).base64EncodedString(), Self.password] {
            XCTAssertFalse(text.contains(needle), "\(needle) in:\n\(text)", file: file, line: line)
        }
    }

    // MARK: The tools

    func testTheThreeAreReadsOffered() {
        let names = KubeMCP.tools.compactMap { $0["name"] as? String }
        for name in ["k8s_health", "k8s_tree", "k8s_helm"] {
            XCTAssertTrue(names.contains(name), name)
            XCTAssertTrue(KubeMCP.reads.contains(name), name)
            XCTAssertFalse(KubeMCP.writes.contains(name), name)
        }
    }

    // MARK: k8s_health

    func testHealthReadsTheChecksOnceWhenThePageHasNone() async throws {
        let said = try await text("k8s_health")
        XCTAssertTrue(said.hasPrefix("Context fake-dev"), said)
        XCTAssertTrue(said.contains("Read for this answer"), said)
        XCTAssertTrue(said.contains("K105 warning deployment/web in shop"), "the :latest image, on the Deployment's template: \(said)")
        XCTAssertTrue(said.contains("K101"), "no readiness probe: \(said)")
        XCTAssertTrue(said.contains("K201 problem service/idle in shop"), "a Service selecting no pod: \(said)")
        XCTAssertTrue(said.contains("Passed, over lists read whole:"), said)
        assertClean(said)
        XCTAssertFalse(api.requests.contains { $0.path.hasSuffix("/secrets") || $0.path.hasSuffix("/configmaps") }, "never a Secret or ConfigMap list")
        XCTAssertTrue(api.requests.filter { $0.path.hasSuffix("/pods") }.allSatisfy { $0.query["limit"] != nil }, "bounded")

        let problems = try await text("k8s_health", ["errors_only": true])
        XCTAssertFalse(problems.contains("K105"), problems)
        XCTAssertTrue(problems.contains("K201"), problems)
        let one = try await text("k8s_health", ["check": "k201"])
        XCTAssertFalse(one.contains("K101 "), one)
        let bad = try await refused("k8s_health", ["check": "K999"])
        XCTAssertTrue(bad?.contains("K101") == true, bad ?? "answered")
    }

    func testHealthFromThePageAnswersWithNoRequestOnlyWhileFreshAndTheSameCluster() async throws {
        try await pageSelected()
        let dev = try XCTUnwrap(model.contexts.context(named: "fake-dev"))
        let owner = NSObject()
        let finding = KubeHealth.Finding(
            check: .recentRestarts, subject: .init(apiVersion: "v1", kind: "Pod", namespace: "shop", name: "kept-pod"), sentence: "restarted 4 times")
        var report = KubeHealth.Report(findings: [finding], checked: 7)
        report.ran = [.recentRestarts]
        model.pageFacts.keepHealth(.init(context: dev, scope: .namespace("shop"), value: report, at: Date().addingTimeInterval(-120)), by: owner)
        api.forgetRequests()
        let said = try await text("k8s_health")
        XCTAssertTrue(said.contains("From the Kubernetes page's Overview, checked 2m ago"), said)
        XCTAssertTrue(said.contains("K501 problem pod/kept-pod in shop: restarted 4 times"), said)
        XCTAssertTrue(api.requests.isEmpty, "nothing read: \(api.requests)")

        // Another scope: the page's report says nothing of it.
        let payments = try await text("k8s_health", ["namespace": "payments"])
        XCTAssertTrue(payments.contains("Read for this answer"), payments)

        // Stale: read again.
        model.pageFacts.keepHealth(.init(context: dev, scope: .namespace("shop"), value: report, at: Date().addingTimeInterval(-400)), by: owner)
        let stale = try await text("k8s_health")
        XCTAssertTrue(stale.contains("Read for this answer"), stale)

        // The name now reaches another cluster: the kept one isn't its answer.
        let other = Self.list(cluster: "elsewhere").contexts[0]
        model.pageFacts.keepHealth(.init(context: other, scope: .namespace("shop"), value: report, at: Date()), by: owner)
        let elsewhere = try await text("k8s_health")
        XCTAssertFalse(elsewhere.contains("kept-pod"), elsewhere)
        model.pageFacts.forget(by: owner)
    }

    // MARK: k8s_tree

    func testTreeNamesASecretNeverReadsIt() async throws {
        let said = try await text("k8s_tree", ["kind": "deploy", "name": "web"])
        XCTAssertTrue(said.contains("Read for this answer"), said)
        XCTAssertTrue(said.contains("- deployment/web"), said)
        XCTAssertTrue(said.contains("replicaset/web-7d9 (owns)"), said)
        XCTAssertTrue(said.contains("pod/web-7d9-b (owns)") && said.contains("[Failing]"), said)
        XCTAssertTrue(said.contains("secret/web-db (uses"), said)
        XCTAssertTrue(said.contains("configmap/web-env (uses") && said.contains("[Missing]"), said)
        XCTAssertTrue(said.contains("red —"), said)
        assertClean(said)
        let secretLists = api.requests.filter { $0.path == "/api/v1/namespaces/shop/secrets" }
        XCTAssertEqual(secretLists.count, 1)
        XCTAssertTrue(secretLists.allSatisfy { $0.accept.contains("as=Table") && $0.query["includeObject"] == "None" }, "names only")

        let secret = try await refused("k8s_tree", ["kind": "secret", "name": "web-db"])
        XCTAssertTrue(secret?.contains("k8s_tree is a pod's") == true, secret ?? "answered")
        let service = try await text("k8s_tree", ["kind": "svc", "name": "idle"])
        XCTAssertTrue(service.contains("selects no pod"), service)
    }

    func testTreeFromThePagesDetailAnswersWithNoRequest() async throws {
        try await pageSelected()
        model.show()
        defer { model.hide() }
        let page = KubernetesPageModel(model: model)
        page.visible = true
        try await until(5, "discovery") { model.knownDiscovery(of: "fake-dev") != nil }
        let kind = try XCTUnwrap(model.knownDiscovery(of: "fake-dev")?.kinds.first { $0.group == "apps" && $0.resource == "deployments" })
        page.open(KubeObjectRef(context: "fake-dev", kind: kind, namespace: "shop", name: "web"), from: .list)
        let dev = try XCTUnwrap(model.contexts.context(named: "fake-dev"))
        try await until(5, "the detail's tree kept") { model.pageFacts.tree(of: dev, kind: kind, namespace: "shop", name: "web") != nil }
        api.forgetRequests()
        let said = try await text("k8s_tree", ["kind": "deployment", "name": "web"])
        XCTAssertTrue(said.contains("From the object's detail on the Kubernetes page"), said)
        XCTAssertTrue(said.contains("secret/web-db"), said)
        XCTAssertFalse(api.requests.contains { $0.path.contains("/deployments/web") || $0.path.hasSuffix("/secrets") }, "\(api.requests)")
        assertClean(said)
    }

    // MARK: k8s_helm

    func testHelmListsReleasesAndARevisionsValuesMasked() async throws {
        let list = try await text("k8s_helm")
        XCTAssertTrue(list.contains("- web in shop: revision 2, deployed"), list)
        XCTAssertFalse(list.contains("pay in payments"), "the namespace's only: \(list)")
        XCTAssertTrue(api.requests.filter { $0.path.hasSuffix("/secrets") }.allSatisfy { $0.accept == KubeClient.metadataListAccept }, "metadata only")
        XCTAssertFalse(api.requests.contains { $0.path.contains("/secrets/") }, "no record read for the list")

        let all = try await text("k8s_helm", ["namespace": "all"])
        XCTAssertTrue(all.contains("1 Helm release") == false && all.contains("pay in payments: revision 1, failed"), all)
        XCTAssertLessThan(all.range(of: "pay in payments")!.lowerBound, all.range(of: "web in shop")!.lowerBound, "failing first")

        let web = try await text("k8s_helm", ["release": "web"])
        XCTAssertTrue(web.contains("- v2 deployed") && web.contains("- v1 superseded"), web)
        XCTAssertTrue(web.contains("Revision 2 (deployed): chart web-1.0.0"), web)
        XCTAssertTrue(web.contains("password: \"••••••\""), web)
        XCTAssertTrue(web.contains("tag: \"1.27\"") || web.contains("tag: 1.27") || web.contains("tag: '1.27'"), web)
        assertClean(web)
        XCTAssertEqual(api.requests.filter { $0.path.contains("/secrets/") }.map(\.path), ["/api/v1/namespaces/shop/secrets/sh.helm.release.v1.web.v2"])

        let first = try await text("k8s_helm", ["release": "web", "revision": 1])
        XCTAssertTrue(first.contains("Revision 1 (superseded)"), first)
        let missing = try await refused("k8s_helm", ["release": "web", "revision": 9])
        XCTAssertTrue(missing?.contains("keeps revisions 2, 1") == true, missing ?? "answered")
        let none = try await text("k8s_helm", ["release": "nope"])
        XCTAssertTrue(none.contains("No release “nope” listed here."), none)
    }

    func testHelmOnProductionReadsNoValuesWithoutThePersonsLeave() async throws {
        let said = try await text("k8s_helm", ["release": "web", "context": "fake-prod", "namespace": "shop"])
        XCTAssertTrue(said.contains("Values not read: fake-prod is production"), said)
        XCTAssertFalse(api.requests.contains { $0.path.contains("/secrets/") }, "no record read")
        model.secretConsent.grant("fake-prod")
        let allowed = try await text("k8s_helm", ["release": "web", "context": "fake-prod", "namespace": "shop"])
        XCTAssertTrue(allowed.contains("password: \"••••••\""), allowed)
        assertClean(allowed)
    }

    func testHelmFromThePagesListAsksNothingForTheList() async throws {
        try await pageSelected()
        let dev = try XCTUnwrap(model.contexts.context(named: "fake-dev"))
        let owner = NSObject()
        let record = KubeHelmRecord(
            storage: .secret, namespace: "shop", object: "sh.helm.release.v1.kept.v3", release: "kept", revision: 3, status: "deployed", updated: nil)
        let release = KubeHelmRelease(name: "kept", namespace: "shop", storage: .secret, history: [record])
        let chart = KubeHelmChart(chart: "kept", version: "3.1.0", appVersion: nil)
        model.pageFacts.keepHelm(
            .init(context: dev, scope: .all, value: .init(releases: [release], secretsRefused: nil, unlisted: nil, charts: [release.id: chart]), at: Date()), by: owner)
        defer { model.pageFacts.forget(by: owner) }
        api.forgetRequests()
        let said = try await text("k8s_helm")
        XCTAssertTrue(said.contains("From the Helm section on the Kubernetes page"), said)
        XCTAssertTrue(said.contains("- kept in shop: revision 3, deployed, chart kept-3.1.0"), said)
        XCTAssertTrue(api.requests.isEmpty, "\(api.requests)")
    }

    // MARK: The store

    func testTheStoreCoversScopesAndForgets() {
        XCTAssertTrue(KubePageFacts.covers(.all, .namespace("shop")))
        XCTAssertTrue(KubePageFacts.covers(.of(["shop", "payments"]), .namespace("shop")))
        XCTAssertFalse(KubePageFacts.covers(.namespace("shop"), .all))
        XCTAssertFalse(KubePageFacts.covers(.namespace("shop"), .namespace("payments")))
        let facts = KubePageFacts()
        let context = Self.list().contexts[0]
        let owner = NSObject()
        facts.keepHealth(.init(context: context, scope: .all, value: KubeHealth.Report(), at: Date()), by: owner)
        XCTAssertNotNil(facts.health(of: context, scope: .all))
        XCTAssertNil(facts.health(of: context, scope: .namespace("shop")), "another scope")
        facts.forget(by: owner)
        XCTAssertNil(facts.health(of: context, scope: .all))
    }
}
