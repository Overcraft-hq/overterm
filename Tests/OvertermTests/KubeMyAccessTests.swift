import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// My Access (K8S-G7): the rules read — a SelfSubjectRulesReview's and
/// `kubectl auth can-i --list`'s —, the cells, who holds which role, and
/// the window against the fake API server: reviews and lists only,
/// nothing written.
@MainActor
final class KubeMyAccessTests: XCTestCase {
    private var api: FakeKubeAPI!
    private var socket: String!
    private var contexts: KubeTestContexts!

    override func tearDown() async throws { api?.stop() }

    private func start() throws {
        socket = "/tmp/otkma-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        api.addNamespace("payments")
        api.addPod("web-1", namespace: "shop")
        api.serveRBAC()
    }

    private func until(_ what: String, _ timeout: TimeInterval = 5, _ condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return XCTFail("timed out: \(what)") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private static let pods = KubeResourceKind(
        group: "", version: "v1", resource: "pods", kind: "Pod", singular: "pod", namespaced: true, verbs: ["list", "watch"], shortNames: [], categories: [],
        subresources: [])
    private static let deployments = KubeResourceKind(
        group: "apps", version: "v1", resource: "deployments", kind: "Deployment", singular: "deployment", namespaced: true, verbs: ["list", "watch"],
        shortNames: [], categories: [], subresources: [])

    // MARK: Pure

    func testTheReviewsAnswerRead() throws {
        let body = try JSONSerialization.data(withJSONObject: [
            "status": [
                "resourceRules": [
                    ["verbs": ["get", "list", "watch"], "apiGroups": [""], "resources": ["pods", "pods/log"]],
                    ["verbs": ["*"], "apiGroups": ["apps"], "resources": ["deployments"], "resourceNames": ["web"]],
                ],
                "nonResourceRules": [["verbs": ["get"], "nonResourceURLs": ["/api"]]], "incomplete": true, "evaluationError": "webhook: unknown",
            ]
        ])
        let rules = try XCTUnwrap(KubeAccessRules.review(body))
        XCTAssertEqual(rules.resourceRules.count, 2)
        XCTAssertEqual(rules.resourceRules[1].resourceNames, ["web"])
        XCTAssertEqual(rules.nonResourceRules, 1)
        XCTAssertTrue(rules.incomplete)
        XCTAssertEqual(rules.evaluationError, "webhook: unknown")
        XCTAssertNil(KubeAccessRules.review(Data("{}".utf8)), "no status, no rules")
        XCTAssertEqual(
            KubeMyAccess.notes([("shop", rules)]),
            ["The cluster's answer for shop is incomplete: an authorizer it can't list (a webhook) may allow more.", "shop: webhook: unknown"])
    }

    func testKubectlsListRead() throws {
        let text = """
            Resources                                       Non-Resource URLs   Resource Names   Verbs
            selfsubjectreviews.authentication.k8s.io        []                  []               [create]
            pods                                            []                  []               [get list watch]
            deployments.apps                                []                  [web api]        [get patch]
            deployments.apps/scale                          []                  []               [update]
                                                            [/api/*]            []               [get]
            *.*                                             []                  []               [list]
            """
        let rules = try XCTUnwrap(KubeAccessRules.kubectlList(text))
        XCTAssertEqual(rules.nonResourceRules, 1)
        XCTAssertEqual(rules.resourceRules.count, 5)
        XCTAssertEqual(rules.resourceRules[1], KubeAccessRule(verbs: ["get", "list", "watch"], apiGroups: [""], resources: ["pods"]))
        XCTAssertEqual(
            rules.resourceRules[2], KubeAccessRule(verbs: ["get", "patch"], apiGroups: ["apps"], resources: ["deployments"], resourceNames: ["web", "api"]))
        XCTAssertEqual(rules.resourceRules[3].resources, ["deployments/scale"], "a subresource stays with its resource")
        XCTAssertEqual(rules.resourceRules[4], KubeAccessRule(verbs: ["list"], apiGroups: ["*"], resources: ["*"]))
        XCTAssertNil(KubeAccessRules.kubectlList("error: You must be logged in"))
        XCTAssertEqual(
            KubeRulesReview.kubectlArguments(context: "fake-dev", namespace: "shop"),
            ["auth", "can-i", "--list", "--context", "fake-dev", "-n", "shop", "--request-timeout=15s"])
    }

    func testACellSaysWhatItsRulesAllow() {
        let rules = [
            KubeAccessRule(verbs: ["get", "list", "watch"], apiGroups: [""], resources: ["pods"]),
            KubeAccessRule(verbs: ["delete"], apiGroups: [""], resources: ["pods"]),
            KubeAccessRule(verbs: ["patch"], apiGroups: ["apps"], resources: ["deployments"], resourceNames: ["web"]),
            KubeAccessRule(verbs: ["get"], apiGroups: ["apps"], resources: ["deployments"]),
            KubeAccessRule(verbs: ["*"], apiGroups: [""], resources: ["pods/exec"]),
        ]
        let pods = KubeAccessCell(group: "", resource: "pods", rules: rules)
        XCTAssertEqual(pods.said, "read, delete")
        XCTAssertEqual(pods.level, .write)
        let deployments = KubeAccessCell(group: "apps", resource: "deployments", rules: rules)
        XCTAssertEqual(deployments.said, "get; patch by name")
        XCTAssertEqual(deployments.level, .read)
        XCTAssertEqual(deployments.exact, "get — only on the objects a rule names: patch")
        XCTAssertEqual(KubeAccessCell(group: "", resource: "secrets", rules: rules).said, "—", "pods/exec is not secrets, nor pods")
        let everything = KubeAccessCell(group: "batch", resource: "jobs", rules: [KubeAccessRule(verbs: ["*"], apiGroups: ["*"], resources: ["*"])])
        XCTAssertEqual(everything.said, "all")
        XCTAssertEqual(everything.level, .all)
        XCTAssertEqual(KubeAccessCell(verbs: [], named: ["get"]).level, .named)
        XCTAssertEqual(
            KubeAccessCell(group: "apps", resource: "deployments", rules: [KubeAccessRule(verbs: ["create", "update", "patch"], apiGroups: ["apps"], resources: ["*"])])
                .said, "write")
    }

    func testTheNamespacesReviewed() {
        let context = KubeContext(
            name: "c", cluster: "c", server: nil, namespace: "team", user: "u", auth: nil, file: nil, contextClass: .local, settings: KubeContextSettings())
        XCTAssertEqual(KubeMyAccess.namespaces(scope: .all, context: context).names, ["team"], "all shown: the context's own")
        XCTAssertTrue(KubeMyAccess.namespaces(scope: .all, context: context).all)
        let many = KubeMyAccess.namespaces(scope: .of((0..<12).map { "ns\($0)" }), context: context)
        XCTAssertEqual(many.names.count, KubeMyAccess.namespaceCap)
        XCTAssertEqual(many.cut, 2)
        let bare = KubeContext(
            name: "c", cluster: "c", server: nil, namespace: nil, user: "u", auth: nil, file: nil, contextClass: .local, settings: KubeContextSettings())
        XCTAssertEqual(KubeMyAccess.namespaces(scope: .all, context: bare).names, ["default"])
    }

    func testWhoHoldsARole() {
        let bindings = [
            KubeRoleBinding(
                kind: "ClusterRoleBinding", namespace: nil, name: "admins", roleKind: "ClusterRole", roleName: "cluster-admin",
                subjects: [.init(kind: "Group", name: "platform")]),
            KubeRoleBinding(
                kind: "RoleBinding", namespace: "shop", name: "web-edit", roleKind: "ClusterRole", roleName: "edit",
                subjects: [.init(kind: "ServiceAccount", name: "web", namespace: "shop")]),
            KubeRoleBinding(
                kind: "RoleBinding", namespace: "shop", name: "readers", roleKind: "Role", roleName: "reader", subjects: [.init(kind: "User", name: "alice")]),
        ]
        let all = KubeRoleHolders.holdings(bindings)
        XCTAssertEqual(all.holdings.map(\.role.said), ["ClusterRole cluster-admin", "ClusterRole edit", "Role shop/reader"])
        XCTAssertEqual(KubeRoleHolders.holdings(bindings, filter: "ALICE").holdings.map(\.role.name), ["reader"], "by a subject")
        XCTAssertEqual(KubeRoleHolders.holdings(bindings, filter: "edit").holdings.map(\.role.name), ["edit"])
        XCTAssertEqual(KubeMyAccessView.line(bindings[1]), "RoleBinding shop/web-edit → ServiceAccount shop/web")
        XCTAssertEqual(
            KubeRoleHolders.paths(namespaces: nil, limit: 5).map(\.path),
            [
                "/apis/rbac.authorization.k8s.io/v1/clusterrolebindings?limit=5", "/apis/rbac.authorization.k8s.io/v1/rolebindings?limit=5",
            ])
    }

    // MARK: Against the fake

    func testTheRulesReviewThroughAWritableSocketOnly() async throws {
        try start()
        api.setAccessRules([["verbs": ["get", "list", "watch"], "apiGroups": [""], "resources": ["pods"]]], namespace: "shop")
        api.userName = "alice"
        let client = KubeClient(KubeSocketConnection(socket: socket, context: "kind-fake", writable: true))
        guard case .rules(let rules) = await client.rulesReview(namespace: "shop") else { return XCTFail("no rules") }
        XCTAssertEqual(KubeAccessCell(group: "", resource: "pods", rules: rules.resourceRules).said, "read")
        let who = await client.whoAmI()
        XCTAssertEqual(who, "alice (groups: system:authenticated)")
        let review = try XCTUnwrap(api.writes.first { $0.path == FakeKubeAPI.rulesReviewPath }?.json as? [String: Any])
        XCTAssertEqual((review["spec"] as? [String: Any])?["namespace"] as? String, "shop")

        let before = api.requests.count
        let readOnly = KubeClient(KubeSocketConnection(socket: socket, context: "fake-dev", writable: false))
        guard case .failed(let reason) = await readOnly.rulesReview(namespace: "shop") else { return XCTFail("a read-only socket took a review") }
        XCTAssertTrue(reason.contains("read-only"), reason)
        XCTAssertEqual(api.requests.count, before, "nothing sent")
    }

    func testTheBindingsReadAndCut() async throws {
        try start()
        api.addBinding("admins", roleKind: "ClusterRole", role: "cluster-admin", subjects: [["kind": "Group", "name": "platform"]])
        api.addBinding("readers", namespace: "shop", roleKind: "Role", role: "reader", subjects: [["kind": "User", "name": "alice"]])
        api.addBinding("pay-readers", namespace: "payments", roleKind: "Role", role: "reader", subjects: [["kind": "User", "name": "bob"]])
        let client = KubeClient(KubeSocketConnection(socket: socket, context: "kind-fake"))
        let shop = await client.roleBindings(namespaces: ["shop"])
        XCTAssertEqual(Set(shop.bindings.map(\.name)), ["admins", "readers"])
        XCTAssertTrue(shop.notes.isEmpty, "\(shop.notes)")
        let all = await client.roleBindings(namespaces: nil, limit: 1)
        XCTAssertEqual(all.bindings.count, 2, "a page each")
        XCTAssertEqual(all.notes, ["More than 1 RoleBindings in every namespace: only 1 were read."])
        XCTAssertTrue(api.writes.isEmpty, "lists only")
    }

    func testTheWindowOverThePage() async throws {
        try start()
        api.setAccessRules(
            [["verbs": ["get", "list", "watch"], "apiGroups": ["*"], "resources": ["*"]], ["verbs": ["delete"], "apiGroups": [""], "resources": ["pods"]]],
            namespace: "shop")
        api.setAccessRules([["verbs": ["get"], "apiGroups": [""], "resources": ["pods"]]], namespace: "payments")
        api.addBinding("readers", namespace: "shop", roleKind: "Role", role: "reader", subjects: [["kind": "User", "name": "alice"]])
        let model = KubernetesModel(proxies: KubeProxies())
        let contexts = KubeTestContexts(["fake-dev", "kind-fake"], current: "kind-fake")
        self.contexts = contexts
        model.load = { _ in contexts.value }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        let socket = self.socket!
        model.connectOverride = { context in KubeSocketConnection(socket: socket, context: context.name, writable: context.isWritable) }
        model.statusOverride = { _ in .open }
        let page = KubernetesPageModel(model: model)
        model.show()
        defer { model.hide() }
        try await until("discovered") { model.selectedName == "kind-fake" && model.discovery != nil && !model.catalog.kinds(in: .workloads).isEmpty }
        model.setScope(.of(["shop", "payments"]))
        page.openMyAccess()
        let session = try XCTUnwrap(page.myAccess)
        XCTAssertEqual(session.namespaces, ["payments", "shop"])
        try await until("reviewed") { session.state == .loaded }
        let pods = try XCTUnwrap(session.namespacedRows.first { $0.kind.fullName == "pods" })
        XCTAssertEqual(pods.cells.map { $0?.said }, ["get", "read, delete"])
        XCTAssertEqual(session.asked, 2)
        XCTAssertTrue(api.writes.allSatisfy { $0.path == FakeKubeAPI.rulesReviewPath || $0.path == FakeKubeAPI.whoAmIPath }, "\(api.writes)")
        XCTAssertTrue(api.requests.allSatisfy { !$0.path.contains("rolebindings") }, "the holders aren't read until shown")

        session.tab = .holders
        try await until("holders") { session.holdersState == .loaded }
        XCTAssertEqual(session.holdings.holdings.map(\.role.said), ["Role shop/reader"])
        XCTAssertTrue(api.requests.contains { $0.path == "/apis/rbac.authorization.k8s.io/v1/namespaces/shop/rolebindings" })

        XCTAssertTrue(page.press("\u{1B}"), "Esc closes it")
        XCTAssertNil(page.myAccess)

        // A read-only context: never its socket — the stand-in for kubectl.
        model.rulesOverride = { context, namespace in
            .rules(KubeAccessRules(resourceRules: [KubeAccessRule(verbs: ["list"], apiGroups: [""], resources: [context.name == "fake-dev" ? "pods" : "x"])]))
        }
        let dev = try XCTUnwrap(model.contexts.context(named: "fake-dev"))
        let reviews = api.writes.count
        page.openMyAccess(dev)
        let devSession = try XCTUnwrap(page.myAccess)
        try await until("reviewed") { devSession.state == .loaded }
        XCTAssertEqual(devSession.namespaces.count, 1, "another context than the page's: its own namespace")
        XCTAssertEqual(devSession.namespacedRows.first { $0.kind.fullName == "pods" }?.cells.first??.said, "list")
        XCTAssertEqual(api.writes.count, reviews, "no POST for a read-only context")
        page.closeMyAccess()
    }
}
