import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-G11: a `text/event-stream` response read as it comes.
@MainActor
final class APIEventStreamTests: XCTestCase {
    func testTheParserReadsEventsAsTheStandardDoes() {
        let text = ": a comment\nevent: greet\nid: 7\ndata: one\ndata:two\n\ndata\n\nevent: empty\n\nretry: 10\ndata: {\"n\":1}\r\n\r\ndata: last"
        let events = APIEventParser.events(in: text)
        XCTAssertEqual(events.map(\.data), ["one\ntwo", "", "{\"n\":1}", "last"])
        XCTAssertEqual(events.first?.name, "greet")
        XCTAssertEqual(events.first?.eventID, "7")
        XCTAssertEqual(events[2].eventID, "7", "the last id carries on")
        XCTAssertNil(events[2].name, "a name is the event's own")
        XCTAssertEqual(events.map(\.id), [0, 1, 2, 3])
        XCTAssertTrue(APIEventParser.isEventStream("text/event-stream; charset=utf-8"))
        XCTAssertFalse(APIEventParser.isEventStream("application/json"))
        XCTAssertEqual(APIResponseView.streamSummary(1, first: 140, end: nil), "1 event · first after 140 ms")
        XCTAssertEqual(APIResponseView.streamSummary(2, first: nil, end: "Stopped"), "2 events · Stopped")
    }

    func testTheClientHandsEachEventOnAndKeepsTheWhole() async throws {
        let server = E2EEchoServer()
        try server.start()
        defer { server.stop() }
        let seen = SeenEvents()
        let plan = APIRequestPlan(method: "GET", url: URL(string: "\(server.baseURL)/events?n=3&gap=20")!, headers: [], body: nil)
        let response = try await APIClient().send(plan, onEvent: { seen.add($0) })
        XCTAssertEqual(response.events?.map(\.data), ["{\"n\":0}", "{\"n\":1}", "{\"n\":2}"])
        XCTAssertEqual(response.events?.map(\.name), ["tick", "tick", "tick"])
        XCTAssertEqual(seen.all.count, 3, "each handed on as it came")
        XCTAssertNotNil(response.firstEvent)
        XCTAssertNil(response.streamEnd, "the server ended it")
        XCTAssertTrue(response.text.contains("data: {\"n\":2}"), "the body is the stream as it came")
        let plain = try await APIClient().send(APIRequestPlan(method: "GET", url: URL(string: "\(server.baseURL)/echo")!, headers: [], body: nil))
        XCTAssertNil(plain.events, "any other body isn't a stream")
        XCTAssertTrue(plain.isJSON)
    }

    /// Stop ends a stream that never ends, keeping what came.
    func testStopKeepsTheEventsThatCame() async throws {
        let server = E2EEchoServer()
        try server.start()
        defer { server.stop() }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-sse-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try #"{"version":"1","name":"Streams","type":"collection"}"#.write(to: dir.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        let url = dir.appendingPathComponent("Ticks.bru")
        let file = BruFile.newRequest(name: "Ticks", url: "\(server.baseURL)/events?n=2&gap=20&open=1", seq: 1)
        try file.text.write(to: url, atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.send(file, at: url)
        var deadline = Date().addingTimeInterval(5)
        while (workspace.liveEvents(for: url)?.count ?? 0) < 2, Date() < deadline { try await Task.sleep(nanoseconds: 20_000_000) }
        XCTAssertEqual(workspace.liveEvents(for: url)?.count, 2, "shown before the stream ends")
        XCTAssertNil(workspace.result(for: url), "no result while it runs")
        workspace.cancel(url)
        deadline = Date().addingTimeInterval(5)
        while workspace.result(for: url) == nil, Date() < deadline { try await Task.sleep(nanoseconds: 20_000_000) }
        let response = try XCTUnwrap(workspace.result(for: url)?.response)
        XCTAssertEqual(response.events?.count, 2)
        XCTAssertEqual(response.streamEnd, "Stopped")
        XCTAssertNil(workspace.liveEvents(for: url))
        XCTAssertFalse(workspace.isSending(url))
    }
}

/// Events handed on from the session's thread, gathered for a test.
private final class SeenEvents: @unchecked Sendable {
    private let lock = NSLock()
    private var events: [APIStreamEvent] = []
    func add(_ event: APIStreamEvent) { lock.withLock { events.append(event) } }
    var all: [APIStreamEvent] { lock.withLock { events } }
}
