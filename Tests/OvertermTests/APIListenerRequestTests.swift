import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-N4: "New API Request to :8080" — a draft whose address is the
/// listener's, as the environment's variable when that is where it points.
@MainActor
final class APIListenerRequestTests: XCTestCase {
    func testABaseIsTheSchemeHostAndPort() {
        XCTAssertEqual(APIWorkspace.requestBase(URL(string: "http://localhost:8080")!), "http://localhost:8080/")
        XCTAssertEqual(APIWorkspace.requestBase(URL(string: "https://127.0.0.1:8443/docs?x=1")!), "https://127.0.0.1:8443/")
        XCTAssertEqual(APIWorkspace.requestBase(URL(string: "http://[::1]:3000")!), "http://[::1]:3000/")
        XCTAssertNil(APIWorkspace.requestBase(URL(string: "postgres://localhost:5432")!))
    }

    func testADraftTakesTheEnvironmentsVariableWhenItPointsThere() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-listener-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let drafts = dir.appendingPathComponent("drafts", isDirectory: true)
        APIWorkspace.draftsOverride = drafts
        defer { APIWorkspace.draftsOverride = nil }
        let root = dir.appendingPathComponent("checkout/api", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try #"{"version":"1","name":"Shop","type":"collection"}"#.write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try "vars {\n  baseUrl: http://localhost:3000\n}\n".write(
            to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir.appendingPathComponent("checkout"))
        workspace.loadNow()
        workspace.environmentName = "Local"

        let same = try await workspace.newDraft(toListener: URL(string: "http://localhost:3000")!)
        XCTAssertEqual(BruFile(parsing: try String(contentsOf: same, encoding: .utf8)).url, "{{baseUrl}}/")
        XCTAssertTrue(workspace.isDraft(same), "a draft: nothing in the checkout until it is saved")

        let other = try await workspace.newDraft(toListener: URL(string: "http://localhost:3001")!)
        XCTAssertEqual(BruFile(parsing: try String(contentsOf: other, encoding: .utf8)).url, "http://localhost:3001/", "another worktree's server")

        do {
            _ = try await workspace.newDraft(toListener: URL(string: "redis://localhost:6379")!)
            XCTFail("not HTTP")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("isn't an HTTP address"), error.localizedDescription)
        }
    }
}
