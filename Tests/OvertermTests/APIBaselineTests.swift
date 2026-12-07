import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-N1: a response kept as a request's baseline, and the later ones
/// compared with it, the fields named left out.
@MainActor
final class APIBaselineTests: XCTestCase {
    private func entry(status: Int = 200, body: String, headers: [APIResponse.Header] = [.init(name: "Content-Type", value: "application/json")])
        -> APIHistoryEntry
    {
        APIHistoryEntry(APIExecution.Result(response: APIResponse(status: status, headers: headers, body: Data(body.utf8), duration: 5)))
    }

    func testIgnoredFieldsAreLeftOutAnywhereOrAtAPathsEnd() {
        let before = entry(body: #"{"id": 1, "name": "Ada", "meta": {"createdAt": "monday", "id": 9}, "items": [{"id": 3, "n": 1}]}"#)
        let after = entry(body: #"{"name": "Ada", "id": 2, "meta": {"id": 10, "createdAt": "tuesday"}, "items": [{"n": 1, "id": 4}]}"#)
        XCTAssertFalse(APIBaseline(before).matches(after), "the ids and the time differ")
        XCTAssertTrue(APIBaseline(before, ignored: ["id", "createdAt"]).matches(after), "keys in any order, ids anywhere, times left out")
        XCTAssertFalse(APIBaseline(before, ignored: ["meta.id", "createdAt"]).matches(after), "only meta's id")
        XCTAssertTrue(APIBaseline(before, ignored: ["meta.*", "items.id", "id"]).matches(after))
    }

    func testAChangedFieldIsShownAsADiff() {
        let baseline = APIBaseline(entry(body: #"{"name": "Ada", "role": "admin"}"#))
        let difference = baseline.difference(to: entry(body: #"{"name": "Ada", "role": "member"}"#))
        XCTAssertTrue(difference.text.contains("-  \"role\" : \"admin\""), difference.text)
        XCTAssertTrue(difference.text.contains("+  \"role\" : \"member\""), difference.text)
        XCTAssertEqual(difference.added, 1)
        XCTAssertTrue(baseline.difference(to: entry(status: 500, body: #"{"name": "Ada", "role": "admin"}"#)).text.contains("+500"))
    }

    func testOnlyTheHeadersAskedForAreComparedAndCredentialsMasked() {
        let one = entry(body: "x", headers: [.init(name: "Date", value: "Mon"), .init(name: "Set-Cookie", value: "session=abcdefghijkl")])
        let two = entry(body: "x", headers: [.init(name: "Date", value: "Tue"), .init(name: "Set-Cookie", value: "session=zyxwvutsrqpo")])
        XCTAssertTrue(APIBaseline(one).matches(two), "Date isn't compared unless asked")
        XCTAssertFalse(APIBaseline(one, headers: ["date"]).matches(two))
        let shown = APIBaseline.comparable(one, ignored: [], headers: ["Set-Cookie"])
        XCTAssertFalse(shown.contains("abcdefghijkl"), shown)
    }

    func testAFieldListReadsCommasAndSpaces() {
        XCTAssertEqual(APIBaseline.fields("id, createdAt  items.id,id\n"), ["id", "createdAt", "items.id"])
    }

    func testARunIsComparedWithItsBaselines() {
        let url = URL(fileURLWithPath: "/tmp/a.bru")
        let other = URL(fileURLWithPath: "/tmp/b.bru")
        let same = APIExecution.Result(response: APIResponse(status: 200, headers: [], body: Data("ok".utf8), duration: 1))
        let entries = [
            APIRunner.Entry(url: url, name: "A", method: "get", folder: "", state: .done, result: same),
            APIRunner.Entry(url: other, name: "B", method: "post", folder: "", state: .done, result: same),
        ]
        let lines = APIRunComparison.compare(entries, baselines: [APIWorkspace.key(url): APIBaseline(APIHistoryEntry(same))])
        XCTAssertEqual(lines.map(\.verdict), [.same, .noBaseline])
        let text = APIRunComparison.text(lines, title: "Users")
        XCTAssertTrue(text.hasPrefix("Users against its baselines: 1 the same, 0 different, 1 without a baseline."), text)
        XCTAssertTrue(text.contains("= the same — GET A"), text)
    }

    /// An agent's api_compare: the first keeps a baseline, the next is
    /// compared with it.
    func testAnAgentComparesWithTheBaseline() async throws {
        let server = E2EEchoServer()
        try server.start()
        defer { server.stop() }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-baseline-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try #"{"version":"1","name":"Baseline","type":"collection"}"#.write(to: dir.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        let url = dir.appendingPathComponent("Ping.bru")
        try BruFile.newRequest(name: "Ping", url: "\(server.baseURL)/ping", seq: 1).text.write(to: url, atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        APIMCP.askOverride = { _ in "" }
        defer { APIMCP.askOverride = nil }
        func text(_ result: [String: Any]) -> String { ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }
        let first = text(try await APIMCP.call("api_compare", ["request": "Ping"], api: workspace))
        XCTAssertTrue(first.contains("is now the request's baseline"), first)
        XCTAssertNotNil(workspace.baseline(for: url))
        let second = text(try await APIMCP.call("api_compare", ["request": "Ping", "ignore": ["date", "time"]], api: workspace))
        XCTAssertTrue(second.contains("compared with the baseline kept at"), second)
        XCTAssertEqual(workspace.baseline(for: url)?.ignored, ["date", "time"], "the fields given are the baseline's now")
        let kept = workspace.baseline(for: url)?.entry.id
        let third = text(try await APIMCP.call("api_compare", ["request": "Ping", "keep_as_baseline": true], api: workspace))
        XCTAssertTrue(third.contains("The baseline kept is left as it is"), third)
        XCTAssertEqual(workspace.baseline(for: url)?.entry.id, kept, "an agent never replaces a kept baseline")
    }
}
