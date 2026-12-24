import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// K8S-U2 (Overcraft-hq/issue-tracker#84): an open detail's Overview follows
/// from the YAML's own watch while it shows, is read again where nothing
/// follows it, and its Events are asked again while they show — against
/// `FakeKubeAPI`, GETs and watches only.
@MainActor
final class KubeDetailFollowTests: XCTestCase {
    private var api: FakeKubeAPI!
    private var socket: String!

    override func setUp() async throws {
        socket = "/tmp/otdf-\(UInt32.random(in: 0...UInt32.max)).sock"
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

    func testTheOverviewFollowsFromTheYAMLsWatch() async throws {
        let model = model()
        let page = KubernetesPageModel(model: model)
        model.show()
        defer { model.hide() }
        page.visible = true
        try await until("the pod") { model.rows.sorted.map(\.id.description) == ["shop/web-1"] }
        page.selection = ["shop/web-1"]
        XCTAssertTrue(page.openSelected())
        let detail = try XCTUnwrap(page.detail)
        page.showTab(.overview)
        try await until("read") { detail.state == .loaded }
        XCTAssertEqual(detail.overview?.item("Phase")?.value, "Running")
        try await until("followed while the Overview shows") { detail.isFollowed }
        let watches = api.requests.filter { $0.query["watch"] == "true" && $0.path.hasSuffix("/pods") }.count

        api.updatePod("web-1", namespace: "shop") {
            $0.phase = "Failed"
            $0.status = "Error"
        }
        try await until("the Overview says the change") { detail.overview?.item("Phase")?.value == "Failed" }

        // The YAML shows the same follow: no second watch.
        page.showTab(.yaml)
        XCTAssertTrue(detail.isFollowed)
        try await Task.sleep(for: .milliseconds(200))
        let after = api.requests.filter { $0.query["watch"] == "true" && $0.path.hasSuffix("/pods") }.count
        XCTAssertLessThanOrEqual(after, watches + 1, "the list's own and the buffer's — not one a tab")

        // Another tab, or the page hidden: not followed.
        page.showTab(.events)
        XCTAssertFalse(detail.isFollowed, "the Events tab doesn't follow the object")
        page.showTab(.overview)
        XCTAssertTrue(detail.isFollowed || detail.resource?.wantsFollowing == true)
        page.visible = false
        XCTAssertFalse(detail.isFollowed, "hidden: nothing followed")
    }

    /// A detail's view goes a turn after its detail: what it asks then
    /// neither reads another context nor is kept.
    func testAClosedDetailNoLongerFillsTheVersionMap() async throws {
        let model = model(pinned: ["fake-stage"])
        let page = KubernetesPageModel(model: model)
        api.add("deployments.apps", "web", namespace: "shop", values: ["Ready": "1/1"])
        model.show()
        defer { model.hide() }
        page.visible = true
        try await until("the pod") { model.rows.count == 1 }
        page.open(KubeObjectRef(context: "fake-dev", kind: .deployments, namespace: "shop", name: "web"), from: .list)
        let detail = try XCTUnwrap(page.detail)
        try await until("read") { detail.state == .loaded }
        page.showVersionMap(detail)
        XCTAssertEqual(page.versionMap.ref, detail.ref)
        page.closeDetail()
        XCTAssertTrue(page.versionMap.cells.isEmpty)
        page.showVersionMap(detail)
        XCTAssertNil(page.versionMap.ref)
        XCTAssertTrue(page.versionMap.cells.isEmpty)
    }

    func testADetailThatCouldntBeReadIsAskedForAgain() async throws {
        let model = model()
        let page = KubernetesPageModel(model: model)
        model.show()
        defer { model.hide() }
        page.visible = true
        try await until("the pod") { model.rows.count == 1 }
        api.failingResources = ["pods"]
        page.selection = ["shop/web-1"]
        XCTAssertTrue(page.openSelected())
        try await until("failed") { if case .failed = page.detail?.state { true } else { false } }
        let first = page.detail
        api.failingResources = []
        page.retryDetail()
        XCTAssertFalse(page.detail === first, "a session of its own")
        XCTAssertEqual(page.detail?.ref.name, "web-1")
        try await until("read") { page.detail?.state == .loaded }
        let read = page.detail
        page.retryDetail()
        XCTAssertTrue(page.detail === read, "nothing to try again")
    }

    func testWithoutAFollowARowMovedOrAWriteReadsItAgain() async throws {
        let model = model()
        let page = KubernetesPageModel(model: model)
        model.show()
        defer { model.hide() }
        page.visible = true
        try await until("the pod") { model.rows.sorted.map(\.id.description) == ["shop/web-1"] }
        page.selection = ["shop/web-1"]
        XCTAssertTrue(page.openSelected())
        let detail = try XCTUnwrap(page.detail)
        detail.refreshDelay = .milliseconds(20)
        // On its Logs (a pod's ↩): nothing follows the object.
        XCTAssertEqual(page.detailTab, .logs)
        try await until("read") { detail.state == .loaded }
        XCTAssertFalse(detail.isFollowed)
        let gets = { self.api.requests.filter { $0.path == "/api/v1/namespaces/shop/pods/web-1" }.count }
        let before = gets()

        api.updatePod("web-1", namespace: "shop") {
            $0.phase = "Failed"
            $0.status = "Error"
            $0.ready = 0
        }
        try await until("its row moved, read again") { detail.overview?.item("Phase")?.value == "Failed" }
        XCTAssertEqual(gets(), before + 1, "one GET for the move")

        // A write landed: read again too.
        api.updatePod("web-1", namespace: "shop") { $0.phase = "Succeeded" }
        page.writeStatus = .done("Restarted pod web-1.")
        try await until("read after the write") { detail.overview?.item("Phase")?.value == "Succeeded" }
    }

    func testTheEventsTabIsAskedAgainWhileItShows() async throws {
        let model = model()
        let page = KubernetesPageModel(model: model)
        model.show()
        defer { model.hide() }
        page.visible = true
        try await until("the pod") { model.rows.sorted.map(\.id.description) == ["shop/web-1"] }
        api.addEvent(about: "pods", "web-1", namespace: "shop", reason: "Scheduled", message: "placed")
        page.selection = ["shop/web-1"]
        XCTAssertTrue(page.openSelected())
        let detail = try XCTUnwrap(page.detail)
        detail.eventsInterval = .milliseconds(100)
        try await until("read") { detail.state == .loaded }
        page.showTab(.events)
        try await until("its events") { detail.events.value?.map(\.reason) == ["Scheduled"] }
        XCTAssertNotNil(detail.eventsReadAt)

        api.addEvent(about: "pods", "web-1", namespace: "shop", type: "Warning", reason: "BackOff", message: "restarting")
        try await until("asked again while shown") { detail.events.value?.contains { $0.reason == "BackOff" } == true }

        // Gone from the Events tab: asked no more.
        page.showTab(.overview)
        let asked = api.requests.filter { $0.path == "/api/v1/namespaces/shop/events" }.count
        try await Task.sleep(for: .milliseconds(350))
        XCTAssertEqual(api.requests.filter { $0.path == "/api/v1/namespaces/shop/events" }.count, asked)
    }

    func testPureParts() {
        var row = KubeRow(id: KubeRowID(namespace: "shop", name: "web-1"), cells: [.text("Running")])
        XCTAssertFalse(KubernetesPageModel.rowMoved(nil, row), "come: the list's")
        XCTAssertFalse(KubernetesPageModel.rowMoved(row, nil), "gone: the list's")
        XCTAssertFalse(KubernetesPageModel.rowMoved(row, row))
        let before = row
        row.cells = [.text("Error")]
        XCTAssertTrue(KubernetesPageModel.rowMoved(before, row))

        let now = Date()
        XCTAssertNil(KubeReadAge.said(nil, now: now))
        XCTAssertEqual(KubeReadAge.said(now.addingTimeInterval(-3), now: now), "read just now")
        XCTAssertEqual(KubeReadAge.said(now.addingTimeInterval(-42), now: now), "read 42 s ago")
        XCTAssertEqual(KubeReadAge.said(now.addingTimeInterval(-300), now: now), "read 5 min ago")
        XCTAssertEqual(KubeReadAge.said(now.addingTimeInterval(-7300), now: now), "read 2 h ago")
    }

    // MARK: Helpers

    private func model(pinned: [String] = []) -> KubernetesModel {
        let context = KubeContext(
            name: "fake-dev", cluster: "fake-dev", server: "http://127.0.0.1:1", namespace: "shop", user: "anonymous", auth: KubeAuth.none, file: nil,
            contextClass: KubeClassifier.classify(context: "fake-dev", cluster: "fake-dev", set: nil), settings: KubeContextSettings())
        let model = KubernetesModel(proxies: KubeProxies())
        let list = KubeContextList(contexts: [context], current: "fake-dev")
        model.load = { _ in list }
        model.readConfiguration = {
            var configuration = KubernetesModel.Configuration()
            configuration.pinned = pinned
            return configuration
        }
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
