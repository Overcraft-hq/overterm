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
        XCTAssertEqual(secrets.keys.sorted(), ["api_key"])
        XCTAssertEqual(MCPSavedCall.restore(kept, secrets: secrets), arguments)
    }

    func testCallsAreKeptByServerAndTheFileHoldsNoSecret() throws {
        let file = dir.appendingPathComponent("calls.json")
        let secrets = MemoryMCPSecrets()
        let store = MCPSavedCalls(file: file, secrets: secrets)
        let arguments = JSONValue.object(["path": .string("/tmp"), "token": .string("ghp_abcdefghijklmnop")])
        store.save(name: "List tmp", tool: "list_files", arguments: arguments, server: "user:files")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertFalse(text.contains("ghp_abcdefghijklmnop"), text)
        XCTAssertTrue(text.contains("list_files"), text)

        let again = MCPSavedCalls(file: file, secrets: secrets)
        let call = try XCTUnwrap(again.calls(server: "user:files").first)
        XCTAssertEqual(call.name, "List tmp")
        XCTAssertEqual(again.arguments(of: call, server: "user:files"), arguments, "the secret back from the keychain")
        XCTAssertTrue(again.calls(server: "user:other").isEmpty)

        // Saved again by the same name: replaced, not doubled.
        again.save(name: "List tmp", tool: "list_files", arguments: .object(["path": .string("/var")]), server: "user:files")
        XCTAssertEqual(again.calls(server: "user:files").count, 1)
        XCTAssertNil(secrets.value(server: "calls|user:files|\(call.id.uuidString)", name: "token"), "the old secret is gone")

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
