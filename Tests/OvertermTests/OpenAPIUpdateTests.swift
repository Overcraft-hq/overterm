import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-G13: Update from OpenAPI adds what is new and changes nothing.
@MainActor
final class OpenAPIUpdateTests: XCTestCase {
    func testRequestsAndOperationsAreMatchedByMethodAndPath() {
        XCTAssertEqual(OpenAPIUpdate.key(method: "get", url: "{{baseUrl}}/users/:id?page=1"), "GET /users/{}")
        XCTAssertEqual(OpenAPIUpdate.key(method: "GET", url: "https://api.example.test/users/{id}/"), "GET /users/{}")
        XCTAssertEqual(OpenAPIUpdate.key(method: "POST", url: "{{host}}/users"), "POST /users")
        XCTAssertNotEqual(OpenAPIUpdate.key(method: "POST", url: "{{baseUrl}}/users"), OpenAPIUpdate.key(method: "GET", url: "{{baseUrl}}/users"))
    }

    private static let document = """
        {
          "openapi": "3.0.3",
          "info": {"title": "Shop", "version": "2"},
          "servers": [{"url": "http://localhost:8080"}],
          "paths": {
            "/users": {
              "get": {"summary": "List users", "tags": ["Users"], "parameters": [{"name": "page", "in": "query", "schema": {"type": "integer"}}]},
              "post": {"summary": "Create user", "tags": ["Users"]}
            },
            "/users/{id}": {"delete": {"summary": "Delete user", "tags": ["Users"], "parameters": [{"name": "id", "in": "path", "required": true}]}}
          }
        }
        """

    func testOnlyNewOperationsAreWrittenAndTheRestSaid() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("openapi-update-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let collection = dir.appendingPathComponent("api", isDirectory: true)
        try FileManager.default.createDirectory(at: collection.appendingPathComponent("Shop/Users"), withIntermediateDirectories: true)
        try #"{"version":"1","name":"Shop","type":"collection"}"#.write(to: collection.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        // As an earlier import left it: List users (without its page parameter now), and one the document dropped.
        let list = BruFile.newRequest(name: "List users", url: "{{baseUrl}}/users", seq: 1).text
        let listURL = collection.appendingPathComponent("Shop/Users/List users.bru")
        try list.write(to: listURL, atomically: true, encoding: .utf8)
        try BruFile.newRequest(name: "Old report", url: "{{baseUrl}}/reports", seq: 2).text.write(
            to: collection.appendingPathComponent("Shop/Users/Old report.bru"), atomically: true, encoding: .utf8)
        let spec = dir.appendingPathComponent("openapi.json")
        try Self.document.write(to: spec, atomically: true, encoding: .utf8)

        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let updated = try workspace.updateFromOpenAPI(spec)
        let users = collection.appendingPathComponent("Shop/Users")
        let names = try FileManager.default.contentsOfDirectory(atPath: users.path).sorted()
        XCTAssertEqual(names, ["Create user.bru", "Delete user.bru", "List users.bru", "Old report.bru"])
        XCTAssertEqual(try String(contentsOf: listURL, encoding: .utf8), list, "a request already there is never written over")
        let created = BruFile(parsing: try String(contentsOf: users.appendingPathComponent("Create user.bru"), encoding: .utf8))
        XCTAssertEqual(created.method, "POST")
        XCTAssertEqual(created.seq, 3, "after what the folder has")
        XCTAssertNotNil(updated.firstRequest)
        let said = updated.summary
        XCTAssertTrue(said.contains("2 new requests added to “Shop”; the 1 already there left as they are."), said)
        XCTAssertTrue(said.contains("Differs from the document, left as it is: GET /users (List users) — query parameters"), said)
        XCTAssertTrue(said.contains("In the collection, not in the document: GET Old report"), said)
        XCTAssertEqual(workspace.importNotice?.name, "Shop (an update)")

        // Again: nothing new, nothing written.
        workspace.loadNow()
        let again = try workspace.updateFromOpenAPI(spec)
        XCTAssertNil(again.firstRequest)
        XCTAssertTrue(again.summary.contains("Nothing new in the document: its 3 operations are in the collection."), again.summary)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: users.path).count, 4)
    }
}
