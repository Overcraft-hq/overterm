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

/// Docker's log tabs as Kubernetes' have theirs (DOCK-U1): older lines
/// asked of the engine by a longer tail, a name to save under, ⌘F to the
/// filter — against the fake engine, never the user's Docker.
@MainActor
final class DockerLogsTests: XCTestCase {
    private var fake: FakeDockerEngine!
    private var model: DockerModel!
    private var socket = ""

    override func setUp() async throws {
        socket = "/tmp/ot-docker-logs-\(UUID().uuidString.prefix(8)).sock"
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

    /// A line's stamp `second` seconds after a fixed time, as the engine writes it.
    private func stamp(_ second: Int) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter.string(from: Date(timeIntervalSince1970: 1_790_000_000 + Double(second)))
    }

    private func line(_ message: String, at stamp: String, source: String? = nil) -> LogLine {
        LogLine.lines(of: DockerLogChunk(stream: .stdout, text: stamp + " " + message + "\n"), timestamps: true, source: source)[0]
    }

    // MARK: Pure

    func testUntilIsTheStampsUnixTimeToTheNanosecond() {
        XCTAssertEqual(DockerLogSource.until("2026-10-27T10:00:00.123456789Z"), "1793095200.123456789")
        XCTAssertEqual(DockerLogSource.until("2026-10-27T10:00:00.12Z"), "1793095200.120000000", "a trimmed fraction padded")
        XCTAssertEqual(DockerLogSource.until("2026-10-27T10:00:00Z"), "1793095200", "a whole second")
        XCTAssertNil(DockerLogSource.until("not a time"))
    }

    /// The engine's `until` keeps that time's own lines: the ones shown go,
    /// another said at the same time stays.
    func testOlderLinesLeaveOutTheOnesShown() {
        let shown = [line("first shown", at: stamp(10)), line("next", at: stamp(11))]
        let fetched = [line("a", at: stamp(8)), line("b", at: stamp(10)), line("first shown", at: stamp(10))]
        XCTAssertEqual(DockerLogSource.older(fetched, than: shown).map(\.message), ["a", "b"])
        XCTAssertEqual(DockerLogSource.older(fetched, than: []).map(\.message), ["a", "b", "first shown"], "nothing shown: all of it")
    }

    func testAFileNameSaysWhoseLogAndWhen() throws {
        let date = try XCTUnwrap(Calendar.current.date(from: DateComponents(year: 2026, month: 11, day: 4, hour: 15, minute: 30, second: 12)))
        XCTAssertEqual(DockerLogSource.fileName(["ot-shop-web-1"], at: date), "ot-shop-web-1-20261104-153012.log")
        XCTAssertEqual(DockerLogSource.fileName(["ot-shop", "web/x"], at: date), "ot-shop-web_x-20261104-153012.log")
    }

    /// The daemon takes the whole log's last `tail` lines first, then cuts
    /// at `until`: a tail of 3 up to line 2 is lines 2 alone, not 0–2.
    func testTheFakeEngineAnswersUntilAsTheEngineDoes() {
        let lines: [(stream: DockerLogChunk.Stream, text: String, time: String)] = (0..<5).map { (.stdout, "line \($0)", stamp($0)) }
        let until = DockerLogSource.until(stamp(2))
        XCTAssertEqual(FakeDockerEngine.logLines(lines, tail: 10, until: until).map(\.text), ["line 0", "line 1", "line 2"])
        XCTAssertEqual(FakeDockerEngine.logLines(lines, tail: 3, until: until).map(\.text), ["line 2"], "the tail first, then until")
        XCTAssertEqual(FakeDockerEngine.logLines(lines, tail: 2, until: until).map(\.text), [])
        XCTAssertEqual(FakeDockerEngine.logLines(lines, tail: 2, until: nil).map(\.text), ["line 3", "line 4"])
    }

    // MARK: Against the fake engine

    /// A container's log scrolled to its top: what the engine has before
    /// the first line, put in front — a line of the same time as it, not
    /// shown, too — then nothing more to ask for.
    func testAContainersOlderLinesComeFromTheEngine() async throws {
        let id = fake.add(name: "chatty")
        for index in 0..<600 { fake.log(id, "line \(index)", at: stamp(index == 99 ? 100 : index)) }
        model.start()
        try await eventually("the container") { model.container(id) != nil }
        let session = ContainerSession(id: id, docker: model)
        defer { session.close() }
        session.showLogs()
        try await eventually("its last lines") { session.lines.count == ContainerSession.tail }
        XCTAssertEqual(session.lines.first?.message, "line 100")
        session.loadOlder()
        try await eventually("the older ones") { session.lines.count == 600 }
        XCTAssertEqual(session.lines.map(\.message), (0..<600).map { "line \($0)" }, "in order, none twice")
        XCTAssertTrue(session.reachedStart, "fewer than asked: the log's start")
        XCTAssertTrue(
            fake.requests.contains { $0.contains("/logs") && $0.contains("tail=1500") && $0.contains("follow=0") && !$0.contains("until=") },
            "what is held and what is wanted, no until: \(fake.requests.filter { $0.contains("/logs") })")
        let asked = fake.requests.count
        session.loadOlder()
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(fake.requests.count, asked, "at the start: nothing more is asked")
        XCTAssertTrue(session.logFileName.hasPrefix("chatty-") && session.logFileName.hasSuffix(".log"), session.logFileName)
    }

    /// A log longer than two loads: each Load Older brings the next older
    /// lines, none twice, and only the engine's whole log says the start —
    /// the daemon cuts at `until` after its tail, so a tail of 1,000 up to
    /// the oldest shown would have come back short and said it at once.
    func testLoadOlderKeepsGoingUntilTheTrueStart() async throws {
        let id = fake.add(name: "long")
        for index in 0..<2400 { fake.log(id, "line \(index)", at: stamp(index)) }
        model.start()
        try await eventually("the container") { model.container(id) != nil }
        let session = ContainerSession(id: id, docker: model)
        defer { session.close() }
        session.showLogs()
        try await eventually("its last lines") { session.lines.count == ContainerSession.tail }
        session.loadOlder()
        try await eventually("a first load") { session.lines.count == 1500 && !session.loadingOlder }
        XCTAssertEqual(session.lines.map(\.message), (900..<2400).map { "line \($0)" })
        XCTAssertFalse(session.reachedStart, "a whole tail came back: older lines are left")
        session.loadOlder()
        try await eventually("a second load") { session.lines.count == 2400 && !session.loadingOlder }
        XCTAssertEqual(session.lines.map(\.message), (0..<2400).map { "line \($0)" }, "in order, none twice")
        XCTAssertTrue(session.reachedStart, "fewer than the tail asked: the engine's whole log")
        let asked = fake.requests.count
        session.loadOlder()
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(fake.requests.count, asked, "at the start: nothing more is asked")
    }

    /// A quiet service's lines shown go back hours before a chatty one's:
    /// each is asked for what is older than its own oldest line, so the
    /// chatty one's lines in between come in, merged by time, not skipped.
    func testAProjectsQuietServiceLeavesNoGapInAChattyOnesLog() async throws {
        let chatty = fake.add(name: "shop-web-1", project: "shop", workingDir: "/Users/me/shop", service: "web")
        let quiet = fake.add(name: "shop-cron-1", project: "shop", workingDir: "/Users/me/shop", service: "cron")
        for index in 0..<300 { fake.log(quiet, "cron \(index)", at: stamp(-100_000 + index)) }
        for index in 0..<1500 { fake.log(chatty, "web \(index)", at: stamp(index)) }
        model.start()
        try await eventually("the project") { model.projects.first?.containers.count == 2 }
        let session = ProjectSession(name: "shop", docker: model)
        defer { session.close() }
        session.follow(shown: true)
        try await eventually("each service's last lines") { session.feed.lines.count == 400 }
        session.loadOlder()
        try await eventually("a first load") { session.feed.lines.count == 1500 && !session.loadingOlder }
        XCTAssertEqual(session.feed.lines.filter { $0.source == "web" }.map(\.message), (300..<1500).map { "web \($0)" }, "the chatty one's, no gap")
        XCTAssertEqual(session.feed.lines.filter { $0.source == "cron" }.map(\.message), (0..<300).map { "cron \($0)" })
        XCTAssertFalse(session.reachedStart, "the chatty one has older lines")
        session.loadOlder()
        try await eventually("a second load") { session.feed.lines.count == 1800 && !session.loadingOlder }
        XCTAssertEqual(session.feed.lines.filter { $0.source == "web" }.map(\.message), (0..<1500).map { "web \($0)" })
        let stamps = session.feed.lines.compactMap(\.timestamp).map(LogFeed.sortable)
        XCTAssertEqual(stamps, stamps.sorted(), "in time order")
        XCTAssertTrue(session.reachedStart)
    }

    /// Two replicas of one service: each asked for what is older than its
    /// own oldest line, by container — the quiet one's old boundary hides
    /// none of the chatty one's lines.
    func testAServicesReplicasLeaveNoGapInEachOthersLog() async throws {
        let chatty = fake.add(name: "shop-web-1", project: "shop", workingDir: "/Users/me/shop", service: "web")
        let quiet = fake.add(
            name: "shop-web-2", project: "shop", workingDir: "/Users/me/shop", service: "web", labels: ["com.docker.compose.container-number": "2"])
        for index in 0..<300 { fake.log(quiet, "quiet \(index)", at: stamp(-100_000 + index)) }
        for index in 0..<1500 { fake.log(chatty, "chatty \(index)", at: stamp(index)) }
        model.start()
        try await eventually("the project") { model.projects.first?.containers.count == 2 }
        let session = ProjectSession(name: "shop", docker: model)
        defer { session.close() }
        session.follow(shown: true)
        try await eventually("each replica's last lines") { session.feed.lines.count == 400 }
        XCTAssertEqual(Set(session.feed.lines.compactMap(\.source)), ["web"], "the picker's service, one for both")
        session.loadOlder()
        try await eventually("a first load") { session.feed.lines.count == 1500 && !session.loadingOlder }
        XCTAssertEqual(
            session.feed.lines.filter { $0.container == chatty }.map(\.message), (300..<1500).map { "chatty \($0)" }, "the chatty one's, no gap")
        XCTAssertEqual(session.feed.lines.filter { $0.container == quiet }.map(\.message), (0..<300).map { "quiet \($0)" })
        XCTAssertFalse(session.reachedStart, "the chatty one has older lines")
        session.loadOlder()
        try await eventually("a second load") { session.feed.lines.count == 1800 && !session.loadingOlder }
        XCTAssertEqual(session.feed.lines.filter { $0.container == chatty }.map(\.message), (0..<1500).map { "chatty \($0)" })
        XCTAssertTrue(session.reachedStart)
    }

    /// A project's merged log: each service's older lines, merged by time
    /// and put in front.
    func testAProjectsOlderLinesAreMergedByTime() async throws {
        let web = fake.add(name: "shop-web-1", project: "shop", workingDir: "/Users/me/shop", service: "web")
        let db = fake.add(name: "shop-db-1", project: "shop", workingDir: "/Users/me/shop", service: "db")
        for index in 0..<250 {
            fake.log(web, "web \(index)", at: stamp(index * 2))
            fake.log(db, "db \(index)", at: stamp(index * 2 + 1))
        }
        model.start()
        try await eventually("the project") { model.projects.first?.containers.count == 2 }
        let session = ProjectSession(name: "shop", docker: model)
        defer { session.close() }
        session.follow(shown: true)
        try await eventually("each service's last lines") { session.feed.lines.count == 400 }
        session.loadOlder()
        try await eventually("the older ones") { session.feed.lines.count == 500 }
        let stamps = session.feed.lines.compactMap(\.timestamp).map(LogFeed.sortable)
        XCTAssertEqual(stamps, stamps.sorted(), "in time order")
        XCTAssertEqual(Set(session.feed.lines.map(\.message)).count, 500, "none twice")
        XCTAssertTrue(session.reachedStart)
        session.service = "web"
        XCTAssertTrue(session.logFileName.hasPrefix("shop-web-"), session.logFileName)
    }

    /// ⌘F on the page is a log's filter only while a log shows in the
    /// detail; Save As goes through the page's save.
    func testCommandFIsTheLogsFilterWhileALogShows() async throws {
        let id = fake.add(name: "api")
        model.start()
        try await eventually("the container") { model.container(id) != nil }
        let page = DockerPageModel(docker: model)
        page.visible = true
        page.selection = [id]
        page.detailTab = .overview
        XCTAssertFalse(page.commandPress("f"), "no log shows: the menus'")
        page.detailTab = .logs
        XCTAssertTrue(page.commandPress("f"))
        XCTAssertEqual(page.focusLogFilter, 1)
        XCTAssertFalse(page.commandPress("k"), "another key: the menus'")
        page.visible = false
        XCTAssertFalse(page.commandPress("f"), "a hidden page's isn't")
        var saved: [String] = []
        page.saveList = { name, text in saved.append(name + ":" + text) }
        page.saveLogs("api.log", "one\n")
        XCTAssertEqual(saved, ["api.log:one\n"])
        page.close()
    }
}
