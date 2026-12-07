import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-N3: what an agent is handed to write requests or tests — where the
/// API is described, Bruno's format, never a secret.
@MainActor
final class APIAgentPromptsTests: XCTestCase {
    func testWritingRequestsNamesTheDescriptionsAndTheFormat() {
        let checkout = URL(fileURLWithPath: "/work/shop")
        let sources: [APIDiscovery.Source] = [
            .file(URL(fileURLWithPath: "/work/shop/openapi.yaml"), kind: .openAPI),
            .server(base: URL(string: "http://localhost:8080")!, spec: URL(string: "http://localhost:8080/v3/api-docs")!, title: "Shop API"),
        ]
        let text = APIAgentPrompts.writeRequests(checkout: checkout, collection: nil, sources: sources)
        XCTAssertTrue(text.contains("/work/shop/bruno"), "where to make a collection: \(text)")
        XCTAssertTrue(text.contains("- OpenAPI: /work/shop/openapi.yaml"), text)
        XCTAssertTrue(text.contains("http://localhost:8080/v3/api-docs"), text)
        XCTAssertTrue(text.contains("vars:secret"), "the format says how secrets are kept")
        XCTAssertTrue(text.contains("Changes"), "the person reviews what was written")
        let none = APIAgentPrompts.writeRequests(checkout: checkout, collection: nil, sources: [])
        XCTAssertTrue(none.contains("read the routes in the code"), none)
    }

    func testWritingTestsHandsTheMaskedResponseNotTheFile() {
        let report = APIMCP.forAgent(
            APIExecution.Result(
                response: APIResponse(
                    status: 200, headers: [.init(name: "Set-Cookie", value: "session=abcdefghijklmnop")], body: Data(#"{"token":"kept-secret-value"}"#.utf8),
                    duration: 3)), secrets: ["kept-secret-value"], limit: 1000)
        let text = APIAgentPrompts.writeTests(name: "Login", file: URL(fileURLWithPath: "/work/shop/bruno/Login.bru"), report: report)
        XCTAssertTrue(text.contains("/work/shop/bruno/Login.bru"), text)
        XCTAssertTrue(text.contains("tests { } block"), text)
        XCTAssertFalse(text.contains("kept-secret-value"), text)
        XCTAssertFalse(text.contains("abcdefghijklmnop"), text)
        XCTAssertTrue(APIAgentPrompts.writeTests(name: "Login", file: URL(fileURLWithPath: "/x.bru"), report: nil).contains("send it with api_send first"))
    }
}
