import XCTest

@testable import Overterm
@testable import OvertermCore

/// MCP-U6: one rule for how a call that gets no answer ends. A malformed
/// call — a missing argument, an unknown tool — is a protocol error; what
/// the tool itself decided — the user declined, a setting refused it,
/// nothing by that name — is a result marked `isError`, its sentence read
/// by the agent.
@MainActor
final class MCPToolErrorTests: XCTestCase {
    private func call(_ name: String, _ arguments: [String: Any] = [:]) async -> [String: Any]? {
        await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]], browser: { nil })
    }

    /// A feature's tool for the length of `body`, as `OvertermFeatures` installs one.
    private func withTool(_ name: String, _ call: @escaping @MainActor @Sendable ([String: Any]) async throws -> Any, _ body: () async -> Void) async {
        _ = BrowserMCP.features
        let saved = BrowserMCP.featuresStorage
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { $0 == name }, enabled: { _ in true }, unavailable: "", tools: { [] }, instructions: { _ in "" },
                call: { _, arguments, _ in try await call(arguments) }))
        defer { BrowserMCP.featuresStorage = saved }
        await body()
    }

    func testTheToolsOwnAnswerIsAnErrorResult() async {
        await withTool("u6_declined", { _ in throw BrowserMCP.ToolError.result(message: "The user declined.") }) {
            let answer = await call("u6_declined")
            XCTAssertNil(answer?["error"], "not a protocol error")
            let result = answer?["result"] as? [String: Any]
            XCTAssertEqual(result?["isError"] as? Bool, true)
            XCTAssertEqual((result?["content"] as? [[String: Any]])?.first?["text"] as? String, "The user declined.")
        }
    }

    func testAMalformedCallIsAProtocolError() async {
        await withTool("u6_needs", { _ in throw BrowserMCP.ToolError(message: "u6_needs needs “name”.") }) {
            let answer = await call("u6_needs")
            XCTAssertNil(answer?["result"])
            XCTAssertEqual((answer?["error"] as? [String: Any])?["code"] as? Int, -32602)
        }
    }

    func testAnUnknownToolIsAProtocolErrorEvenWithoutABrowser() async {
        let answer = await call("no_such_tool")
        XCTAssertEqual((answer?["error"] as? [String: Any])?["code"] as? Int, -32602)
        XCTAssertTrue(((answer?["error"] as? [String: Any])?["message"] as? String)?.contains("no_such_tool") == true)
    }

    func testTheDefaultKindIsAMalformedCall() {
        XCTAssertEqual(BrowserMCP.ToolError(message: "x").kind, .arguments)
        XCTAssertEqual(BrowserMCP.ToolError.result(message: "x").kind, .result)
    }
}
