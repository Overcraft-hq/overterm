import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// K8S-U1 (Overcraft-hq/issue-tracker#84): the detail's YAML and Events
/// tabs, the tab before and after, Compare, Quick Forward and Drain from
/// the keyboard — in `?`'s list and the verbs' hints — against `FakeKubeAPI`.
@MainActor
final class KubeDetailKeysTests: XCTestCase {
    private var api: FakeKubeAPI!
    private var socket: String!

    override func setUp() async throws {
        socket = "/tmp/otdk-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        api.addPod("web-1", namespace: "shop")
    }

    override func tearDown() async throws {
        if let api {
            XCTAssertEqual(api.writes, [], "only GETs")
            api.stop()
        }
    }

    func testTheKeysAreFreeAndListed() {
        XCTAssertTrue(KubernetesKey.isWellFormed, "no key twice")
        XCTAssertEqual(KubernetesKey.of("i"), .yaml)
        XCTAssertEqual(KubernetesKey.of("v"), .events)
        XCTAssertEqual(KubernetesKey.of("{"), .previousTab)
        XCTAssertEqual(KubernetesKey.of("}"), .nextTab)
        XCTAssertEqual(KubernetesKey.of("C"), .compare)
        XCTAssertEqual(KubernetesKey.of("F"), .quickForward)
        XCTAssertEqual(KubernetesKey.of("D"), .drain)
        // None is a section's.
        for key in [KubernetesKey.yaml, .events, .previousTab, .nextTab, .compare, .quickForward, .drain] {
            XCTAssertNil(key.section)
            XCTAssertNil(KubeSection.allCases.first { $0.key == key.key }, "\(key.key) is a section's")
        }
        // `?` lists each, the writes' among the writes.
        let groups = KubeKeySheet.groups { _ in nil }
        func rows(_ group: KubeKeyGroup) -> [String] { groups.first { $0.group == group }?.rows.map(\.key) ?? [] }
        XCTAssertTrue(Set(["i", "v", "C", "F"]).isSubset(of: rows(.verbs)), "\(rows(.verbs))")
        XCTAssertTrue(Set(["{", "}"]).isSubset(of: rows(.navigation)))
        XCTAssertTrue(rows(.writes).contains("D"))
        // The tabs' tooltips name theirs.
        XCTAssertEqual(KubeDetailTab.yaml.key, "i")
        XCTAssertEqual(KubeDetailTab.events.key, "v")
        XCTAssertEqual(KubeDetailTab.logs.key, "l")
        XCTAssertNil(KubeDetailTab.overview.key)
    }

    func testATabStepsRoundTheEnd() {
        let tabs: [KubeDetailTab] = [.overview, .yaml, .events]
        XCTAssertEqual(KubeDetailTab.step(from: .overview, by: 1, in: tabs), .yaml)
        XCTAssertEqual(KubeDetailTab.step(from: .events, by: 1, in: tabs), .overview)
        XCTAssertEqual(KubeDetailTab.step(from: .overview, by: -1, in: tabs), .events)
        XCTAssertEqual(KubeDetailTab.step(from: .logs, by: 1, in: tabs), .overview, "a tab not there: the first")
        XCTAssertEqual(KubeDetailTab.step(from: .logs, by: -1, in: tabs), .events, "or the last")
        XCTAssertNil(KubeDetailTab.step(from: .overview, by: 1, in: []))
    }

    func testTheKeysReachTheDetailsTabsAndVerbs() async throws {
        let model = model([Self.context("fake-dev", namespace: "shop"), Self.context("fake-stage", namespace: "shop")], current: "fake-dev")
        let page = KubernetesPageModel(model: model)
        model.show()
        defer { model.hide() }
        try await until("the pod") { model.rows.sorted.map(\.id.description) == ["shop/web-1"] }

        XCTAssertFalse(page.press("i"), "nothing selected, no detail: nothing")
        XCTAssertFalse(page.press("}"), "no detail: no tab to step")
        XCTAssertFalse(page.press("C"), "nothing to compare")

        page.selection = ["shop/web-1"]
        XCTAssertTrue(page.press("i"), "i: the selected row's detail, on YAML")
        XCTAssertEqual(page.detail?.ref.name, "web-1")
        XCTAssertEqual(page.detailTab, .yaml)
        XCTAssertTrue(page.press("v"))
        XCTAssertEqual(page.detailTab, .events)
        try await until("its events asked") { self.api.requests.contains { $0.path == "/api/v1/namespaces/shop/events" } }

        let tabs = KubeDetailTab.tabs(for: try XCTUnwrap(page.detail?.ref))
        let events = try XCTUnwrap(tabs.firstIndex(of: .events))
        XCTAssertTrue(page.press("}"))
        XCTAssertEqual(page.detailTab, tabs[(events + 1) % tabs.count])
        XCTAssertTrue(page.press("{"))
        XCTAssertEqual(page.detailTab, .events)
        page.showTab(tabs[0])
        XCTAssertTrue(page.press("{"))
        XCTAssertEqual(page.detailTab, tabs.last, "round the start")

        // The verbs say their keys; D is a node's only.
        let detail = try XCTUnwrap(page.detail)
        let verbs = page.detailVerbs(for: detail.ref)
        XCTAssertEqual(verbs.first { $0.title == KubernetesPageModel.compareTitle }?.key, "C")
        XCTAssertEqual(verbs.first { $0.title == "Quick Forward" }?.key, "F")
        XCTAssertFalse(page.press("D"), "a pod has no drain")
        let node = KubeObjectRef(
            context: "fake-dev", kind: KubeResourceKind(group: "", version: "v1", resource: "nodes", kind: "Node", singular: "node", namespaced: false, verbs: ["get"]), namespace: nil,
            name: "fake-node-1")
        XCTAssertEqual(page.tabWriteVerbs(for: node).first { $0.title == KubeTabWrite.title(.drain) }?.key, "D")

        // C: Compare with…'s picker, as its menu item opens it.
        XCTAssertTrue(page.press("C"))
        guard case .compare = page.picker?.kind else { return XCTFail("C opens the compare picker: \(String(describing: page.picker?.kind))") }
        XCTAssertEqual(page.compareRef, detail.ref)
    }

    // MARK: Helpers

    private static func context(_ name: String, namespace: String? = nil) -> KubeContext {
        KubeContext(
            name: name, cluster: name, server: "http://127.0.0.1:1", namespace: namespace, user: "anonymous", auth: KubeAuth.none, file: nil,
            contextClass: KubeClassifier.classify(context: name, cluster: name, set: nil), settings: KubeContextSettings())
    }

    private func model(_ contexts: [KubeContext], current: String? = nil) -> KubernetesModel {
        let model = KubernetesModel(proxies: KubeProxies())
        let list = KubeContextList(contexts: contexts, current: current)
        model.load = { _ in list }
        model.readConfiguration = { KubernetesModel.Configuration() }
        model.watchesSettings = false
        model.remembersSelection = false
        model.flushInterval = .milliseconds(20)
        model.statusInterval = .milliseconds(50)
        let socket = self.socket!
        model.connectOverride = { context in KubeSocketConnection(socket: socket, context: context.name) }
        model.statusOverride = { _ in .open }
        return model
    }

    private func until(_ what: String, _ timeout: TimeInterval = 5, _ condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return XCTFail("timed out: \(what)") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }
}
