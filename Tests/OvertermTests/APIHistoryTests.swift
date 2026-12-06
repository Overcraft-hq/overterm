import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-G3: a request's responses this session, in memory, newest first.
@MainActor
final class APIHistoryTests: XCTestCase {
    private func result(status: Int, body: String) -> APIExecution.Result {
        APIExecution.Result(response: APIResponse(status: status, headers: [.init(name: "Content-Type", value: "text/plain")], body: Data(body.utf8), duration: 12))
    }

    func testAListKeepsTheNewestFirstAndOnlySoMany() {
        var list: [APIHistoryEntry] = []
        for index in 0..<(APIHistory.perRequest + 5) {
            list = APIHistory.adding(APIHistoryEntry(result(status: 200, body: "\(index)")), to: list)
        }
        XCTAssertEqual(list.count, APIHistory.perRequest)
        XCTAssertEqual(list.first?.body, "\(APIHistory.perRequest + 4)")
    }

    func testABodyIsCutAndTheEntrySaysSo() {
        let long = String(repeating: "x", count: APIHistory.bodyLimit + 10)
        let entry = APIHistoryEntry(result(status: 200, body: long))
        XCTAssertTrue(entry.cut)
        XCTAssertEqual(entry.body.count, APIHistory.bodyLimit)
        XCTAssertFalse(APIHistoryEntry(result(status: 200, body: "short")).cut)
    }

    func testTwoResponsesAreComparedByStatusHeadersAndBody() {
        let before = APIHistoryEntry(result(status: 200, body: "one\ntwo\n"), sent: Date(timeIntervalSince1970: 0))
        let after = APIHistoryEntry(result(status: 404, body: "one\nthree\n"), sent: Date(timeIntervalSince1970: 60))
        let difference = APIHistory.difference(from: before, to: after)
        XCTAssertTrue(difference.text.contains("-200 OK"), difference.text)
        XCTAssertTrue(difference.text.contains("+404 Not Found"), difference.text)
        XCTAssertTrue(difference.text.contains("-two") && difference.text.contains("+three"), difference.text)
        XCTAssertEqual(difference.added, 2)
        XCTAssertEqual(APIHistory.difference(from: before, to: before).text, "", "the same response: nothing")
        XCTAssertTrue(after.title.contains("404 Not Found"), after.title)
        let failed = APIHistoryEntry(APIExecution.Result(error: "Could not connect"))
        XCTAssertTrue(failed.title.hasSuffix("— Could not connect"), failed.title)
    }

    /// Each send of a request is kept, newest first; a rename takes them along.
    func testEachSendIsKeptForTheSession() async throws {
        let server = E2EEchoServer()
        try server.start()
        defer { server.stop() }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-history-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try #"{"version":"1","name":"History","type":"collection"}"#.write(to: dir.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        let url = dir.appendingPathComponent("Ping.bru")
        let file = BruFile.newRequest(name: "Ping", url: "\(server.baseURL)/ping", seq: 1)
        try file.text.write(to: url, atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        _ = await workspace.run(file, at: url)
        var other = file
        other.url = "\(server.baseURL)/status/500"
        _ = await workspace.run(other, at: url)
        let kept = workspace.history(for: url)
        XCTAssertEqual(kept.map(\.status), [500, 200], "newest first")
        let model = APIRequestModel(url: url, text: file.text, workspace: workspace)
        XCTAssertEqual(model.history.count, 2)
        XCTAssertNotNil(model.difference(from: kept[1]))
        XCTAssertNil(model.difference(from: kept[0]), "the latest has nothing later")
        let renamed = dir.appendingPathComponent("Pong.bru")
        let resolved = url.resolvingSymlinksInPath().path
        try FileManager.default.moveItem(at: url, to: renamed)
        workspace.moveResults(from: url, resolved: resolved, to: renamed)
        XCTAssertEqual(workspace.history(for: renamed).count, 2)
        XCTAssertTrue(workspace.history(for: url).isEmpty)
    }
}
