import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-N10: the MCP inspector's tool calls kept by name for a server, a
/// secret argument's value in the keychain and never in the file.
@MainActor
final class MCPSavedCallsTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("mcp-calls-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    func testASecretArgumentIsSplitOutAndPutBack() {
        let arguments = JSONValue.object(["query": .string("users"), "api_key": .string("sk-live-123456"), "limit": .int(5)])
        let (kept, secrets) = MCPSavedCall.split(arguments)
        XCTAssertEqual(kept["api_key"], .string(MCPSavedCall.placeholder))
        XCTAssertEqual(kept["query"], .string("users"))
        XCTAssertEqual(secrets.keys.sorted(), ["/api_key"])
        XCTAssertEqual(MCPSavedCall.restore(kept, secrets: secrets), arguments)
    }

    func testANestedSecretIsSplitOutByItsPathAtAnyDepth() {
        let arguments = JSONValue.object([
            "query": .string("users"),
            "login": .object(["client_secret": .string("cs-123456"), "user": .string("ada")]),
            "headers": .array([.object(["name": .string("x"), "token": .object(["value": .string("t-9876")])])]),
            "a/b": .object(["password": .string("pw")]),
        ])
        let (kept, secrets) = MCPSavedCall.split(arguments)
        XCTAssertEqual(secrets.keys.sorted(), ["/a~1b/password", "/headers/0/token", "/login/client_secret"])
        XCTAssertEqual(kept["login"]["client_secret"], .string(MCPSavedCall.placeholder))
        XCTAssertEqual(kept["login"]["user"], .string("ada"))
        XCTAssertEqual(kept["headers"].array?.first?["token"], .string(MCPSavedCall.placeholder), "the whole value under a secret key")
        XCTAssertFalse(kept.pretty.contains("cs-123456") || kept.pretty.contains("t-9876") || kept.pretty.contains("\"pw\""), kept.pretty)
        XCTAssertEqual(MCPSavedCall.restore(kept, secrets: secrets), arguments)
        // One the keychain no longer has stays the placeholder.
        var partial = secrets
        partial["/login/client_secret"] = nil
        XCTAssertEqual(MCPSavedCall.restore(kept, secrets: partial)["login"]["client_secret"], .string(MCPSavedCall.placeholder))
    }

    func testACallSavedByAnEarlierVersionKeepsItsTopLevelSecret() {
        let kept = JSONValue.object(["api_key": .string(MCPSavedCall.placeholder)])
        XCTAssertEqual(MCPSavedCall.restore(kept, secrets: ["api_key": "\"sk-1\""]), .object(["api_key": .string("sk-1")]))
    }

    func testCallsAreKeptByServerAndTheFileHoldsNoSecret() throws {
        let file = dir.appendingPathComponent("calls.json")
        let secrets = MemoryMCPSecrets()
        let store = MCPSavedCalls(file: file, secrets: secrets)
        let arguments = JSONValue.object([
            "path": .string("/tmp"), "token": .string("ghp_abcdefghijklmnop"), "auth": .object(["password": .string("hunter2-pass")]),
        ])
        store.save(name: "List tmp", tool: "list_files", arguments: arguments, server: "user:files")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertFalse(text.contains("ghp_abcdefghijklmnop") || text.contains("hunter2-pass"), text)
        XCTAssertTrue(text.contains("list_files"), text)

        let again = MCPSavedCalls(file: file, secrets: secrets)
        let call = try XCTUnwrap(again.calls(server: "user:files").first)
        XCTAssertEqual(call.name, "List tmp")
        XCTAssertEqual(again.arguments(of: call, server: "user:files"), arguments, "the secret back from the keychain")
        XCTAssertTrue(again.calls(server: "user:other").isEmpty)

        // Saved again by the same name: replaced, not doubled.
        again.save(name: "List tmp", tool: "list_files", arguments: .object(["path": .string("/var")]), server: "user:files")
        XCTAssertEqual(again.calls(server: "user:files").count, 1)
        XCTAssertNil(secrets.value(server: "calls|user:files|\(call.id.uuidString)", name: "/token"), "the old secret is gone")
        XCTAssertNil(secrets.value(server: "calls|user:files|\(call.id.uuidString)", name: "/auth"), "an object under a secret key went whole")

        again.remove(try XCTUnwrap(again.calls(server: "user:files").first), server: "user:files")
        XCTAssertTrue(MCPSavedCalls(file: file, secrets: secrets).calls(server: "user:files").isEmpty)
    }

    func testAnErrorResultFailsTheSmokeCheck() {
        let ok = JSONValue.object(["content": .array([.object(["type": .string("text"), "text": .string("3 files\nmore")])])])
        XCTAssertEqual(MCPSmokeResult.judged(ok).passed, true)
        XCTAssertEqual(MCPSmokeResult.judged(ok).detail, "3 files")
        let failed = JSONValue.object(["isError": .bool(true), "content": .array([.object(["type": .string("text"), "text": .string("no such path")])])])
        XCTAssertEqual(MCPSmokeResult.judged(failed).passed, false)
        XCTAssertEqual(MCPSmokeResult.judged(failed).detail, "no such path")
    }
}
