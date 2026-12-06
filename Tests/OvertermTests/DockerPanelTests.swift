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
