import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// All Pinned (K8S-G9): one kind's rows across the pinned contexts, read
/// as rows through each context's own connection, never written.
@MainActor
final class KubeAllPinnedTests: XCTestCase {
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
        let socket = "/tmp/otap-\(name)-\(UInt32.random(in: 0...UInt32.max)).sock"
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

    private static func table(_ names: [(String, String)], columns: [KubeColumn]) -> KubeTable {
        KubeTable(columns: columns, rows: names.map { KubeRow(id: KubeRowID(namespace: "shop", name: $0.0), cells: [.text($0.0), .text($0.1)]) })
    }

    func testRowsAreMergedUnderOneSetOfColumnsWithTheirContext() {
        let first = [KubeColumn(name: "Name", format: "name"), KubeColumn(name: "Ready"), KubeColumn(name: "Node", priority: 1)]
        // Another server, its columns in another order: lined up by name.
        let second = [KubeColumn(name: "Ready"), KubeColumn(name: "Name", format: "name")]
        let sources = [
            KubeAllPinned.Source(
                context: "dev", displayName: "dev", production: false, scope: .namespace("shop"),
                state: .read(Self.table([("web", "1/1"), ("api", "0/1")], columns: first), at: Date())),
            KubeAllPinned.Source(
                context: "prod", displayName: "prod", production: true, scope: .namespace("shop"),
                state: .read(
                    KubeTable(columns: second, rows: [KubeRow(id: KubeRowID(namespace: "shop", name: "web"), cells: [.text("3/3"), .text("web")])]), at: Date())),
            KubeAllPinned.Source(context: "gone", displayName: "gone", production: false, scope: .all, state: .notRead("not in the kubeconfig")),
        ]
        let columns = KubeAllPinned.columns(sources, namespaced: true, wide: false)
        XCTAssertEqual(columns.map(\.name), [KubeAllPinned.contextColumn, KubeAllPinned.namespaceColumn, "Name", "Ready"], "-o wide's only with wide")
        XCTAssertEqual(KubeAllPinned.columns(sources, namespaced: false, wide: true).map(\.name), [KubeAllPinned.contextColumn, "Name", "Ready", "Node"])
        let rows = KubeAllPinned.rows(sources)
        XCTAssertEqual(rows.map(\.context), ["dev", "dev", "prod"], "the pinned order")
        XCTAssertEqual(Set(rows.map(\.id)).count, 3, "the same name in two contexts is two rows")
        XCTAssertEqual(rows[2].text("Ready"), "3/3", "by the column's name, not its place")
        XCTAssertEqual(rows[2].text("Name"), "web")
        XCTAssertTrue(rows[2].production)
        XCTAssertEqual(rows[0].text("Node"), "", "a column its server didn't send is empty")
        XCTAssertEqual(KubeAllPinned.rows(sources, filter: "WEB prod").map(\.context), ["prod"], "every word, any case")
        let sorted = KubeAllPinned.sorted(rows, by: ResourceSort(column: "Name"))
        XCTAssertEqual(sorted.map(\.row.id.name), ["api", "web", "web"])
        XCTAssertEqual(KubeAllPinned.summary(sources, shown: 3), "3 across 3 pinned contexts (2 read) · read-only")
        XCTAssertEqual(sources[2].said, "gone: not in the kubeconfig")
    }

    func testTheKindIsTakenAsEachContextServesIt() {
        var served = Self.deployments
        served.version = "v1beta2"
        let discovery = KubeDiscovery(kinds: [served])
        XCTAssertEqual(KubeAllPinned.kind(Self.deployments, in: discovery).version, "v1beta2")
        XCTAssertEqual(KubeAllPinned.kind(Self.deployments, in: nil), Self.deployments)
    }

    func testEachPinnedContextIsReadAsRowsWhileShownAndNotAfter() async throws {
        let (dev, devSocket) = try startFake("dev")
        let (stage, stageSocket) = try startFake("stage")
        dev.add("deployments.apps", "web", namespace: "shop", values: ["Ready": "1/1"])
        stage.add("deployments.apps", "web", namespace: "shop", values: ["Ready": "0/2"])
        stage.add("deployments.apps", "api", namespace: "shop", values: ["Ready": "1/1"])
        let list = KubeContextList(contexts: ["fake-dev", "fake-stage"].map { KubeWritesTests.context($0) }, current: "fake-dev")
        let sockets = ["fake-dev": devSocket, "fake-stage": stageSocket]
        let session = KubeAllPinnedSession()
        session.interval = .milliseconds(100)
        let show = {
            session.show(
                kind: Self.deployments, pinned: ["fake-stage", "fake-dev", "acme-gone"], contexts: list, discovery: { _ in nil },
                target: { context in (KubeClient(KubeSocketConnection(socket: sockets[context.name]!, context: context.name)), .namespace("shop")) })
        }
        show()
        XCTAssertEqual(session.sources.map(\.context), ["fake-stage", "fake-dev", "acme-gone"])
        XCTAssertEqual(session.sources.last?.state, .notRead(KubeAllPinnedSession.gone))
        let read = await eventually { session.sources.prefix(2).allSatisfy { $0.table != nil } }
        XCTAssertTrue(read, "\(session.sources.map(\.state))")
        let rows = KubeAllPinned.rows(session.sources)
        XCTAssertEqual(
            rows.map { "\($0.context) \($0.row.id.description) \($0.text("Ready"))" }.sorted(),
            [
                "fake-dev shop/web 1/1", "fake-stage shop/api 1/1", "fake-stage shop/web 0/2",
            ])
        let path = "/apis/apps/v1/namespaces/shop/deployments"
        XCTAssertTrue(stage.requests.contains { $0.path == path && $0.query["limit"] == String(KubeAllPinned.limit) && $0.query["includeObject"] == "None" })
        XCTAssertFalse((stage.requests + dev.requests).contains(where: \.isWatch), "rows, never a watch")
        let polled = await eventually { stage.requests.filter { $0.path == path }.count >= 2 }
        XCTAssertTrue(polled, "read again while shown")
        // Shown again as it is: kept, not read from scratch.
        show()
        XCTAssertNotEqual(session.sources.first?.state, .waiting)
        session.hide()
        XCTAssertEqual(session.sources, [])
        XCTAssertFalse(session.isReading)
        try await Task.sleep(for: .milliseconds(150))
        stage.forgetRequests()
        dev.forgetRequests()
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(stage.requests + dev.requests, [], "hidden, nothing is asked")
    }

    func testAContextThatServesNoneOrHasNoClientSaysWhy() async throws {
        let (api, socket) = try startFake("crd")
        _ = api
        let widgets = KubeResourceKind(
            group: "acme.io", version: "v1", resource: "widgets", kind: "Widget", singular: "widget", namespaced: true, verbs: ["get", "list", "watch"])
        let list = KubeContextList(contexts: ["fake-a", "fake-b"].map { KubeWritesTests.context($0) }, current: "fake-a")
        let session = KubeAllPinnedSession()
        session.show(
            kind: widgets, pinned: ["fake-a", "fake-b"], contexts: list, discovery: { _ in nil },
            target: { context in
                context.name == "fake-a" ? (KubeClient(KubeSocketConnection(socket: socket, context: context.name)), .namespace("shop")) : nil
            })
        let said = await eventually {
            session.sources.allSatisfy { if case .notRead = $0.state { true } else { false } }
        }
        XCTAssertTrue(said, "\(session.sources.map(\.state))")
        XCTAssertEqual(session.sources.last?.state, .notRead(KubeAllPinnedSession.off))
        session.hide()
    }
}
