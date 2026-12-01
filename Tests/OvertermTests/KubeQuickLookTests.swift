import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermKubernetes

/// Space's quick look on a list's row (K8S-N10): the row's cells, why it
/// fails from its object, whose log and which instance, the newest events
/// — pure; then against `FakeKubeAPI` on a socket of the test's own: the
/// detail's own GETs, a pod's log once and bounded, never a Secret's object.
@MainActor
final class KubeQuickLookTests: XCTestCase {
    nonisolated(unsafe) private var api: FakeKubeAPI?

    override func tearDown() {
        if let api {
            XCTAssertEqual(api.requests.filter { $0.method != "GET" }, [], "only GETs")
            XCTAssertFalse(api.requests.contains { $0.query["watch"] != nil || $0.query["follow"] != nil }, "nothing followed")
            api.stop()
        }
    }

    private static func pod(_ statuses: [[String: Any]], phase: String = "Running", conditions: [[String: Any]] = []) -> [String: Any] {
        [
            "kind": "Pod", "apiVersion": "v1", "metadata": ["name": "web-7d9", "namespace": "shop"],
            "spec": ["containers": statuses.map { ["name": $0["name"] ?? "?"] }],
            "status": ["phase": phase, "containerStatuses": statuses, "conditions": conditions],
        ]
    }

    // MARK: The row

    func testFactsAreTheDefaultCellsButTheName() {
        let columns = [
            KubeColumn(name: "Name", format: "name"), KubeColumn(name: "Ready"), KubeColumn(name: "Status"), KubeColumn(name: "Restarts", type: "integer"),
            KubeColumn(name: "IP", priority: 1), KubeColumn(name: "Age"),
        ]
        let row = KubeRow(
            id: KubeRowID(namespace: "shop", name: "web-7d9"),
            cells: [.text("web-7d9"), .text("0/1"), .text("CrashLoopBackOff"), .text("5 (2m ago)"), .text("10.0.0.9"), .text("")])
        XCTAssertEqual(
            KubeQuickLook.facts(row, columns: columns).map { "\($0.name) \($0.value)" }, ["Ready 0/1", "Status CrashLoopBackOff", "Restarts 5 (2m ago)"],
            "no name, no wide column, no empty cell")
    }

    func testOnlyAPodsOrADeploymentsObjectIsRead() {
        XCTAssertTrue(KubeQuickLook.readsObject(KubeObjectRef(context: "c", kind: .pods, namespace: "shop", name: "p")))
        XCTAssertTrue(KubeQuickLook.readsObject(KubeObjectRef(context: "c", kind: .deployments, namespace: "shop", name: "d")))
        XCTAssertFalse(KubeQuickLook.readsObject(KubeObjectRef(context: "c", kind: .secrets, namespace: "shop", name: "s")), "rule 9")
        XCTAssertFalse(KubeQuickLook.readsObject(KubeObjectRef(context: "c", kind: .services, namespace: "shop", name: "m")))
    }

    // MARK: Why

    func testACrashLoopSaysItsContainerAndHowItLastEnded() {
        let pod = Self.pod([
            [
                "name": "web", "ready": false, "restartCount": 5,
                "state": ["waiting": ["reason": "CrashLoopBackOff", "message": "back-off 5m0s restarting failed container=web"]],
                "lastState": ["terminated": ["reason": "Error", "exitCode": 127]],
            ]
        ])
        let lines = KubeQuickLook.reasons(pod)
        XCTAssertEqual(lines.first?.text, "CrashLoopBackOff — container web")
        XCTAssertTrue(lines.contains { $0.text == "web: waiting — CrashLoopBackOff: back-off 5m0s restarting failed container=web" }, "\(lines)")
        XCTAssertTrue(lines.contains { $0.text.hasPrefix("web: restarted 5×, last Error, exit 127 (a command wasn't found") }, "\(lines)")
        XCTAssertTrue(lines.allSatisfy(\.bad))
    }

    func testAPendingPodSaysWhyItIsntScheduled() {
        let pod = Self.pod(
            [], phase: "Pending",
            conditions: [["type": "PodScheduled", "status": "False", "reason": "Unschedulable", "message": "0/3 nodes are available: 3 Insufficient cpu."]])
        XCTAssertEqual(KubeQuickLook.reasons(pod).map(\.text), ["Pending", "PodScheduled false (Unschedulable): 0/3 nodes are available: 3 Insufficient cpu."])
    }

    func testARunningPodHasNoReasons() {
        let pod = Self.pod([["name": "web", "ready": true, "restartCount": 0, "state": ["running": ["startedAt": "2026-11-01T10:00:00Z"]]]])
        XCTAssertEqual(KubeQuickLook.reasons(pod), [])
    }

    func testReasonsAreBounded() {
        let statuses = (0..<10).map { ["name": "c\($0)", "ready": false, "restartCount": 0, "state": ["waiting": ["reason": "ImagePullBackOff"]]] as [String: Any] }
        XCTAssertEqual(KubeQuickLook.reasons(Self.pod(statuses)).count, KubeQuickLook.maxReasons)
    }

    // MARK: The log

    func testWhoseLogAndWhichInstance() {
        let crashing = Self.pod([
            ["name": "web", "ready": false, "restartCount": 3, "state": ["waiting": ["reason": "CrashLoopBackOff"]], "lastState": ["terminated": ["exitCode": 1]]]
        ])
        XCTAssertEqual(KubeQuickLook.logTarget(crashing).target, .init(container: "web", previous: true), "the instance that crashed")
        let running = Self.pod([["name": "web", "ready": true, "restartCount": 0, "state": ["running": [:]]]])
        XCTAssertEqual(KubeQuickLook.logTarget(running).target, .init(container: "web", previous: false))
        let pulling = Self.pod([["name": "web", "ready": false, "restartCount": 0, "state": ["waiting": ["reason": "ImagePullBackOff"]]]])
        let none = KubeQuickLook.logTarget(pulling)
        XCTAssertNil(none.target)
        XCTAssertEqual(none.why, "No log yet: web is waiting (ImagePullBackOff).")
        XCTAssertEqual(KubeQuickLook.logTarget(Self.pod([], phase: "Pending")).why, "No log yet: no container has started.")
    }

    func testTheLogsRequestIsBounded() {
        let query = KubeQuickLook.logQuery(.init(container: "web", previous: true))
        XCTAssertEqual(query.tailLines, KubeQuickLook.logLines)
        XCTAssertEqual(query.limitBytes, KubeQuickLook.logReadBytes)
        XCTAssertTrue(query.previous)
        XCTAssertFalse(query.follow)
    }

    // MARK: Events

    func testTheNewestEventsAWarningMarked() {
        let now = Date()
        let events = (0..<8).map { index in
            KubeEvent(
                id: "\(index)", type: index == 0 ? "Warning" : "Normal", reason: index == 0 ? "BackOff" : "Pulled", message: "line\nbreak", count: index == 0 ? 12 : 1,
                first: nil, last: now.addingTimeInterval(-120), source: "kubelet")
        }
        let lines = KubeQuickLook.events(events, now: now)
        XCTAssertEqual(lines.count, KubeQuickLook.maxEvents)
        XCTAssertEqual(lines.first?.text, "BackOff ×12, 2m ago: line break")
        XCTAssertEqual(lines.map(\.bad), [true, false, false, false, false])
    }

    func testOnlyTheListsMovingKeysPassUnderTheCard() {
        XCTAssertTrue(KubernetesPageModel.movesSelection("\u{F701}"))
        XCTAssertTrue(KubernetesPageModel.movesSelection("\u{F700}"))
        XCTAssertFalse(KubernetesPageModel.movesSelection("l"))
        XCTAssertFalse(KubernetesPageModel.movesSelection(" "))
        XCTAssertEqual(KubernetesKey.of(" "), .quickLook)
    }

    // MARK: Against the fake

    private func start() throws -> (FakeKubeAPI, KubeClient) {
        let socket = "/tmp/otql-\(UInt32.random(in: 0...UInt32.max)).sock"
        let api = FakeKubeAPI(socket: socket)
        try api.start()
        self.api = api
        api.addNamespace("shop")
        return (api, KubeClient(KubeSocketConnection(socket: socket, context: "fake-dev")))
    }

    private func wait(_ session: KubeQuickLookSession) async throws {
        let deadline = Date().addingTimeInterval(5)
        while !session.isRead, Date() < deadline { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertTrue(session.isRead)
    }

    func testAFailingPodsCardReadsItsObjectEventsAndPreviousLogOnce() async throws {
        let (api, client) = try start()
        api.addPod("web-7d9", namespace: "shop", FakeKubeAPI.Pod(status: "CrashLoopBackOff", ready: 0, restarts: 4, lastReason: "Error", lastExitCode: 1))
        let container = try XCTUnwrap(
            ((api.object("pods", "web-7d9", namespace: "shop")?["spec"] as? [String: Any])?["containers"] as? [[String: Any]])?.first?["name"] as? String)
        api.setLog("web-7d9", namespace: "shop", (1...40).map { "line \($0)" }, previous: true)
        api.setLog("web-7d9", namespace: "shop", ["starting"])
        api.addEvent(about: "pods", "web-7d9", namespace: "shop", type: "Warning", reason: "BackOff", message: "Back-off restarting failed container", count: 9)
        api.forgetRequests()
        let ref = KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "web-7d9")
        let session = KubeQuickLookSession(ref: ref, facts: [])
        session.load(client: client)
        try await wait(session)
        XCTAssertEqual(session.reasons.value?.first?.text, "CrashLoopBackOff — container \(container)")
        XCTAssertEqual(session.logTitle, "\(container), before its last restart")
        XCTAssertEqual(session.log.value?.map(\.text), (26...40).map { "line \($0)" }, "the crashed instance's last lines")
        XCTAssertEqual(session.events.value?.first?.text.hasPrefix("BackOff ×9"), true, "\(String(describing: session.events))")
        let paths = api.requests.map(\.path)
        XCTAssertEqual(paths.filter { $0 == "/api/v1/namespaces/shop/pods/web-7d9" }.count, 1, "\(paths)")
        XCTAssertEqual(paths.filter { $0 == "/api/v1/namespaces/shop/events" }.count, 1, "\(paths)")
        let logs = api.requests.filter { $0.path.hasSuffix("/log") }
        XCTAssertEqual(logs.count, 1)
        XCTAssertEqual(logs.first?.query["previous"], "true")
        XCTAssertEqual(logs.first?.query["tailLines"], String(KubeQuickLook.logLines))
        XCTAssertEqual(logs.first?.query["limitBytes"], String(KubeQuickLook.logReadBytes))
        XCTAssertEqual(api.requests.count, 3, "nothing else")
    }

    func testASecretsCardNeverReadsItsObject() async throws {
        let (api, client) = try start()
        api.add("secrets", "db", namespace: "shop", data: ["password": "hunter2"])
        api.forgetRequests()
        let session = KubeQuickLookSession(ref: KubeObjectRef(context: "fake-dev", kind: .secrets, namespace: "shop", name: "db"), facts: [])
        XCTAssertEqual(session.reasons, .none)
        XCTAssertEqual(session.log, .none)
        session.load(client: client)
        try await wait(session)
        XCTAssertEqual(api.requests.map(\.path), ["/api/v1/namespaces/shop/events"], "its events only")
    }

    func testFollowingWaitsAndACancelledReadAsksNothing() async throws {
        let (api, client) = try start()
        api.addPod("web-1", namespace: "shop")
        api.forgetRequests()
        let session = KubeQuickLookSession(ref: KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "web-1"), facts: [])
        session.load(client: client, delay: .milliseconds(200))
        session.cancel()
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(api.requests, [], "a row passed over is never read")
    }
}
