import Foundation
import XCTest

@testable import Overterm

/// BROW-G6: the page's requests, masked, kept bounded, and what agents read.
@MainActor
final class BrowserNetworkTests: XCTestCase {
    func testAddressesLoseCredentialsFragmentsAndSecretValues() {
        XCTAssertEqual(
            BrowserNetwork.masked("http://user:pw@localhost:3000/api/items?page=2&api_key=abc123&token=xyz#frag"),
            "http://localhost:3000/api/items?page=2&api_key=••••••&token=••••••")
        XCTAssertEqual(BrowserNetwork.masked("https://shop.test/cb?code=4/0Ab&sort=asc"), "https://shop.test/cb?code=••••••&sort=asc")
        XCTAssertEqual(BrowserNetwork.masked("http://localhost/a?flag&q="), "http://localhost/a?flag&q=")
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
        XCTAssertFalse(BrowserNetwork.masked("http://localhost/a?q=\(jwt)").contains(jwt), "a token's shape is masked whatever its name")
    }

    func testWhatFailed() {
        XCTAssertTrue(BrowserRequest(id: 1, method: "GET", url: "u", status: 500, milliseconds: 3).failed)
        XCTAssertTrue(BrowserRequest(id: 1, method: "GET", url: "u", status: 404, milliseconds: 3).failed)
        XCTAssertTrue(BrowserRequest(id: 1, method: "GET", url: "u", status: 0, milliseconds: 3, error: "Load failed").failed)
        XCTAssertFalse(BrowserRequest(id: 1, method: "GET", url: "u", status: 200, milliseconds: 3).failed)
        XCTAssertFalse(BrowserRequest(id: 1, method: "GET", url: "u", status: 0, milliseconds: 3, opaque: true).failed, "no-cors hides its status")
        XCTAssertFalse(BrowserRequest(id: 1, method: "GET", url: "u", status: 0, milliseconds: 3, aborted: true).failed, "the page stopped it")
        XCTAssertEqual(
            BrowserRequest(id: 1, method: "POST", url: "http://localhost/api", status: 0, milliseconds: 7, error: "Load failed").line,
            "POST http://localhost/api → failed: Load failed (7 ms)")
    }

    func testTheScriptsMessage() {
        let request = BrowserNetwork.request(
            from: ["kind": "network", "method": "post", "url": "http://localhost/x?password=hunter2", "status": 502, "ms": 12], id: 4)
        XCTAssertEqual(request?.method, "POST")
        XCTAssertEqual(request?.status, 502)
        XCTAssertEqual(request?.url, "http://localhost/x?password=••••••")
        XCTAssertNil(BrowserNetwork.request(from: ["level": "log", "message": "hi"], id: 5), "a console line isn't a request")
    }

    func testTextIsTheNewestFailuresByDefault() {
        let requests = (1...5).map { BrowserRequest(id: $0, method: "GET", url: "/r\($0)", status: $0 % 2 == 0 ? 200 : 500, milliseconds: 1) }
        XCTAssertEqual(BrowserNetwork.text(requests, errorsOnly: true, limit: 2), "GET /r3 → 500 (1 ms)\nGET /r5 → 500 (1 ms)")
        XCTAssertEqual(BrowserNetwork.text(requests, errorsOnly: false, limit: 50).components(separatedBy: "\n").count, 5)
    }

    func testTheSessionKeepsABoundedListAndSaysFailuresInItsConsole() {
        let session = BrowserWorkspace().newPage()
        for id in 0..<(BrowserNetwork.limit + 10) {
            session.record(BrowserRequest(id: id, method: "GET", url: "/ok", status: 200, milliseconds: 1))
        }
        XCTAssertEqual(session.network.count, BrowserNetwork.limit)
        XCTAssertEqual(session.failedRequests, 0)
        session.record(BrowserRequest(id: 999, method: "GET", url: "http://localhost/api", status: 500, milliseconds: 9))
        XCTAssertEqual(session.failedRequests, 1)
        XCTAssertTrue(session.console.contains { $0.level == "error" && $0.message == "GET http://localhost/api → 500 (9 ms)" })
    }

    func testTheAgentsTool() async {
        let workspace = BrowserWorkspace()
        let session = workspace.newPage()
        session.record(BrowserRequest(id: 1, method: "GET", url: "http://localhost/ok", status: 200, milliseconds: 1))
        session.record(BrowserRequest(id: 2, method: "GET", url: "http://localhost/broken", status: 500, milliseconds: 2))
        func call(_ arguments: [String: Any]) async -> String {
            let answer = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "browser_network", "arguments": arguments]]
            ) { workspace }
            return (((answer?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        }
        guard Settings.shared.browserAgentControl else { return }
        let failures = await call([:])
        XCTAssertEqual(failures, "GET http://localhost/broken → 500 (2 ms)", "only failures by default")
        let all = await call(["errors_only": false])
        XCTAssertTrue(all.contains("/ok") && all.contains("/broken"), all)
    }
}
