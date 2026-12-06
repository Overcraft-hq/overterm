import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The rail's Docker panel and its right slot, against the fake engine:
/// a compose project opened where a container opens (DOCK-U5).
@MainActor
final class DockerPanelTests: XCTestCase {
    private var fake: FakeDockerEngine!
    private var model: DockerModel!
    private var socket = ""

    override func setUp() async throws {
        socket = "/tmp/ot-docker-panel-\(UUID().uuidString.prefix(8)).sock"
        fake = FakeDockerEngine(socket: socket)
        try fake.start()
        let endpoint = DockerEndpoint(address: .unix(socket), context: nil, source: "test")
        model = DockerModel(endpoint: { endpoint }, retries: [.milliseconds(50)], poll: .milliseconds(200))
    }

    override func tearDown() async throws {
        model.stop()
        fake.stop()
    }

    private func eventually(_ what: String, timeout: TimeInterval = 5, _ condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline {
                XCTFail("timed out: \(what)")
                return
            }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    // MARK: The keyboard (DOCK-U4)

    func testThePanelsKeys() {
        XCTAssertEqual(DockerPanelKey(keyCode: 125, characters: nil), .down)
        XCTAssertEqual(DockerPanelKey(keyCode: 0, characters: "k"), .up)
        XCTAssertEqual(DockerPanelKey(keyCode: 123, characters: nil), .fold)
        XCTAssertEqual(DockerPanelKey(keyCode: 124, characters: nil), .unfold)
        XCTAssertEqual(DockerPanelKey(keyCode: 36, characters: "\r"), .open)
        XCTAssertEqual(DockerPanelKey(keyCode: 0, characters: "l"), .logs, "Logs, as on the page — not → here")
        XCTAssertEqual(DockerPanelKey(keyCode: 0, characters: "i"), .inspect)
        XCTAssertEqual(DockerPanelKey(keyCode: 109, characters: nil), .menu)
        XCTAssertEqual(DockerPanelKey(keyCode: 0, characters: "s"), .verb("s"), "the page's letters: its verbs")
        XCTAssertEqual(DockerPanelKey(keyCode: 0, characters: "E"), .verb("E"), "shift kept")
        XCTAssertEqual(DockerPanelKey(keyCode: 51, characters: nil), .verb("⌫"))
        XCTAssertNil(DockerPanelKey(keyCode: 53, characters: "\u{1b}"), "Esc is the sidebar's")
        XCTAssertNil(DockerPanelKey(keyCode: 0, characters: "z"), "a letter no verb has")
        XCTAssertNil(DockerPanelKey(keyCode: 0, characters: "1"), "the page's sections aren't the panel's")
        XCTAssertEqual(DockerPanelKey.move(from: nil, by: 1, in: ["a", "b"]), "a")
        XCTAssertEqual(DockerPanelKey.move(from: nil, by: -1, in: ["a", "b"]), "b")
        XCTAssertEqual(DockerPanelKey.move(from: "b", by: 1, in: ["a", "b"]), "b", "held at the end")
        XCTAssertNil(DockerPanelKey.move(from: "a", by: 1, in: []))
    }

    /// The rows the keyboard walks are the ones drawn: a folded project's
    /// containers left out, what runs elsewhere only when listed.
    func testTheKeyboardWalksTheRowsDrawn() async throws {
        let web = fake.add(name: "shop-web-1", project: "shop", workingDir: "/Users/me/shop", service: "web")
        let db = fake.add(name: "shop-db-1", project: "shop", workingDir: "/Users/me/shop", service: "db")
        let redis = fake.add(name: "redis", image: "redis:7")
        model.start()
        try await eventually("the containers") { model.containers.count == 3 }
        let panel = DockerPanelModel(docker: model)
        defer { panel.close() }
        panel.checkout = URL(fileURLWithPath: "/Users/me/shop")
        let tag = DockerPageModel.projectTag("shop")
        let order = panel.here.first?.containers.map(\.Id) ?? []
        XCTAssertEqual(Set(order), [web, db])
        XCTAssertEqual(panel.keyRows(showAll: false), [tag] + order)
        XCTAssertEqual(panel.keyRows(showAll: true), [tag] + order + [redis])
        panel.collapsed.insert(tag)
        XCTAssertEqual(panel.keyRows(showAll: true), [tag, redis], "folded: its containers aren't rows")
        panel.moveKey(by: 1, showAll: true)
        XCTAssertEqual(panel.keyRow, tag)
        guard case .project(let project) = panel.keyItem(showAll: true) else { return XCTFail("the project's row") }
        XCTAssertEqual(project.name, "shop")
        panel.moveKey(by: 1, showAll: true)
        guard case .container(let container) = panel.keyItem(showAll: true) else { return XCTFail("redis's row") }
        XCTAssertEqual(container.Id, redis)
        XCTAssertNil(panel.keyItem(showAll: false), "a row not drawn is stood on by nothing")
        var took = 0
        panel.takeKeyboard = { took += 1 }
        panel.clicked(web)
        XCTAssertEqual(panel.keyRow, web)
        XCTAssertEqual(took, 1, "a click gives the sidebar the keyboard")
    }

    /// A verb of the panel's marks its row busy until the engine answers.
    func testARowIsBusyWhileItsVerbRuns() async throws {
        let id = fake.add(name: "api")
        model.start()
        try await eventually("the container") { model.container(id) != nil }
        let panel = DockerPanelModel(docker: model)
        defer { panel.close() }
        guard let container = model.container(id) else { return XCTFail("listed") }
        panel.act(.stop, on: [container])
        XCTAssertTrue(panel.busy.contains(id), "busy at once")
        try await eventually("stopped") { self.fake.summary(id)?.state == .exited }
        try await eventually("no longer busy") { panel.busy.isEmpty }
        XCTAssertNil(panel.error)
    }

    // MARK: Failures elsewhere (DOCK-U6)

    private func summary(_ id: String, _ state: String, _ status: String, labels: [String: String]? = nil) -> ContainerSummary {
        ContainerSummary(Id: id, Names: ["/" + id], Image: "x", Created: 1, Labels: labels, State: state, Status: status)
    }

    /// One seen up that exits non-zero stays for a while; one that crashed
    /// before anybody looked, one done (exit 0), a test run's, never.
    func testAContainerThatFailsWhileWatchedStaysAWhile() {
        var failures = DockerElsewhereFailures()
        let start = Date()
        let keep = DockerElsewhereFailures.keep
        let tests = ["org.testcontainers": "true"]
        failures.note(
            [
                summary("api", "running", "Up 2 minutes"), summary("job", "running", "Up 1 minute"), summary("pg", "running", "Up", labels: tests),
                summary("old", "exited", "Exited (1) 3 hours ago"),
            ], now: start)
        XCTAssertTrue(failures.since.isEmpty, "nothing wrong yet; a crash from before isn't one seen")
        let down = [
            summary("api", "exited", "Exited (137) 1 second ago"), summary("job", "exited", "Exited (0) 1 second ago"),
            summary("pg", "exited", "Exited (137) 1 second ago", labels: tests), summary("old", "exited", "Exited (1) 3 hours ago"),
        ]
        failures.note(down, now: start.addingTimeInterval(10))
        XCTAssertEqual(Set(failures.since.keys), ["api"], "exit 0 is done, a test run's 137 is its end")
        failures.note(down, now: start.addingTimeInterval(10 + keep - 1))
        XCTAssertTrue(failures.shows("api"), "still within its while")
        failures.note(down, now: start.addingTimeInterval(10 + keep + 1))
        XCTAssertFalse(failures.shows("api"), "gone after it")
    }

    /// One stopped on purpose — a `kill` (or `stop`) event, then its 137 —
    /// is no failure; one that dies 137 with no stop asked, or long after
    /// one, is.
    func testAContainerStoppedOnPurposeIsNotAFailure() {
        var failures = DockerElsewhereFailures()
        var asked = DockerStopsAsked()
        let start = Date()
        failures.note([summary("api", "running", "Up 2 minutes"), summary("web", "running", "Up 2 minutes")], now: start, asked: asked)
        let kill = DockerEvent(Type: "container", Action: "kill", Actor: .init(ID: "api", Attributes: ["signal": "15"]))
        asked.note(kill, at: start.addingTimeInterval(1))
        let down = [summary("api", "exited", "Exited (137) 1 second ago"), summary("web", "exited", "Exited (137) 1 second ago")]
        failures.note(down, now: start.addingTimeInterval(11), asked: asked)
        XCTAssertFalse(failures.shows("api"), "asked to stop: not listed")
        XCTAssertTrue(failures.shows("web"), "no stop asked: a failure")
        var late = DockerElsewhereFailures()
        late.note([summary("api", "running", "Up")], now: start, asked: asked)
        late.note([summary("api", "exited", "Exited (137) 1 second ago")], now: start.addingTimeInterval(1 + DockerAttention.asked + 1), asked: asked)
        XCTAssertTrue(late.shows("api"), "a stop asked long before isn't this exit's")
    }

    /// One unhealthy stays while it is; dismissed, it is gone until it is
    /// up and well again.
    func testAnUnhealthyOneStaysUntilDismissed() {
        var failures = DockerElsewhereFailures()
        let start = Date()
        let unhealthy = [summary("web", "running", "Up 5 minutes (unhealthy)")]
        failures.note(unhealthy, now: start)
        XCTAssertTrue(failures.shows("web"))
        failures.note(unhealthy, now: start.addingTimeInterval(DockerElsewhereFailures.keep * 2))
        XCTAssertTrue(failures.shows("web"), "kept while it is unhealthy")
        failures.dismiss("web")
        failures.note(unhealthy, now: start.addingTimeInterval(DockerElsewhereFailures.keep * 3))
        XCTAssertFalse(failures.shows("web"), "dismissed: not listed again")
        failures.note([summary("web", "running", "Up 6 minutes (healthy)")], now: start)
        failures.note(unhealthy, now: start)
        XCTAssertTrue(failures.shows("web"), "well again, then not: listed again")
        XCTAssertEqual(DockerPanelView.elsewhereTitle(showAll: true, failing: false), "Running elsewhere")
        XCTAssertEqual(DockerPanelView.elsewhereTitle(showAll: true, failing: true), "Elsewhere")
        XCTAssertEqual(DockerPanelView.elsewhereTitle(showAll: false, failing: true), "Failed elsewhere")
    }

    /// Against the engine: a stray container that crashes stays in the
    /// panel's elsewhere, listed even with Settings ▸ Docker showing
    /// nothing else; one in the checkout is the checkout's, not here.
    func testAStrayCrashStaysInThePanel() async throws {
        let mine = fake.add(name: "shop-web-1", project: "shop", workingDir: "/Users/me/shop", service: "web")
        let stray = fake.add(name: "stray", image: "redis:7")
        model.start()
        try await eventually("the containers") { model.containers.count == 2 }
        let panel = DockerPanelModel(docker: model)
        defer { panel.close() }
        panel.checkout = URL(fileURLWithPath: "/Users/me/shop")
        XCTAssertEqual(panel.elsewhere(showAll: true).map(\.Id), [stray])
        XCTAssertTrue(panel.elsewhere(showAll: false).isEmpty, "running: listed only when asked for")
        fake.set(stray, state: .exited, exitCode: 1)
        fake.set(mine, state: .exited, exitCode: 2)
        try await eventually("its crash kept") { panel.failures.shows(stray) }
        XCTAssertEqual(panel.elsewhere(showAll: true).map(\.Id), [stray], "the checkout's own isn't elsewhere")
        XCTAssertEqual(panel.elsewhere(showAll: false).map(\.Id), [stray], "a failure is listed whatever the setting")
        XCTAssertEqual(panel.keyRows(showAll: false).last, stray, "and the keyboard reaches it")
        panel.dismissFailure(stray)
        XCTAssertTrue(panel.elsewhere(showAll: true).isEmpty, "dismissed")
    }

    /// One thing in the slot at a time; a project's merged logs followed
    /// only while its Logs tab shows there.
    func testAProjectInTheSlotIsFollowedOnlyWhileItsLogsShow() async throws {
        let web = fake.add(name: "shop-web-1", project: "shop", workingDir: "/Users/me/shop", service: "web")
        fake.log(web, "hello")
        model.start()
        try await eventually("the project") { model.projects.first?.name == "shop" }
        try await eventually("listening") { fake.listening == 1 }
        let base = fake.openStreams
        let panel = DockerPanelModel(docker: model)
        defer { panel.close() }
        panel.picked = web
        panel.pickedProject = "shop"
        XCTAssertNil(panel.picked, "a project picked: the container goes")
        panel.slotVisible = true
        try await eventually("its logs followed") { panel.projectSession?.feed.lines.map(\.message) == ["hello"] && self.fake.openStreams == base + 1 }
        XCTAssertTrue(panel.showsLog)
        XCTAssertNil(panel.session, "no container's session meanwhile")
        panel.projectTab = .services
        try await eventually("nothing followed on Services") { self.fake.openStreams == base }
        XCTAssertFalse(panel.showsLog)
        if let project = panel.project(named: "shop"), let service = project.services.first {
            panel.showLogs(of: service, in: project)
        }
        XCTAssertEqual(panel.projectTab, .logs)
        XCTAssertEqual(panel.projectSession?.service, "web")
        try await eventually("followed again") { self.fake.openStreams == base + 1 }
        panel.slotVisible = false
        try await eventually("out of sight, nothing") { self.fake.openStreams == base }
        panel.picked = web
        XCTAssertNil(panel.pickedProject, "a container picked: the project goes")
        try await eventually("its session with it") { panel.projectSession == nil }
    }
}
