import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes

/// MCP-U9: every tool Overterm offers says whether it only reads, may
/// destroy, or reaches outside — from one table, laid on as `tools/list`
/// hands the tools out.
@MainActor
final class MCPToolAnnotationsTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-mcp-annotations-\(UUID().uuidString)")

    override func tearDown() {
        try? FileManager.default.removeItem(at: dir)
    }

    /// Every tool any group can offer: the browser's, each feature's, and
    /// Kubernetes' writes (listed only while a context allows them).
    private var everyTool: [String] {
        _ = BrowserMCP.features
        let listed = (BrowserMCP.tools + BrowserMCP.featuresStorage.flatMap { $0.tools }).compactMap { $0["name"] as? String }
        return listed + KubeMCP.writes
    }

    func testEveryToolIsClassed() {
        let tools = everyTool
        XCTAssertGreaterThan(tools.count, 60, "every group's tools: \(tools.count)")
        for name in tools { XCTAssertNotNil(MCPToolAnnotations.table[name], "\(name) isn't classed in MCPToolAnnotations") }
    }

    func testTheHintsSayWhatTheToolsDo() {
        func hints(_ name: String) -> MCPToolAnnotations.Hints { MCPToolAnnotations.hints(for: name) }
        for name in ["docker_logs", "k8s_get", "db_schema", "notes_read", "port_holder", "tf_roots", "git_worktrees", "browser_snapshot"] {
            XCTAssertTrue(hints(name).readOnly, "\(name) reads")
        }
        for name in ["docker_action", "docker_compose", "k8s_delete_pod", "k8s_apply"] {
            XCTAssertFalse(hints(name).readOnly, name)
            XCTAssertTrue(hints(name).destructive, "\(name) may destroy")
        }
        for name in ["browser_navigate", "api_request"] { XCTAssertTrue(hints(name).openWorld, "\(name) reaches outside") }
        // Every write a group asks about is never said to be read only.
        for name in Array(DockerMCP.writes) + KubeMCP.writes + ["db_query", "notes_add", "notes_draw", "tf_test"] {
            XCTAssertFalse(hints(name).readOnly, "\(name) writes")
        }
        XCTAssertEqual(hints("no_such_tool"), .unknown, "MCP's defaults for a tool not classed")
    }

    func testToolsListCarriesThem() async throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        for key in ["browser.agentControl", "docker.agentAccess", "activity.agentAccess", "notes.agentAccess"] { settings.set(key, .bool(true)) }
        let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil }, settings: settings)
        let tools = try XCTUnwrap((answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]])
        XCTAssertFalse(tools.isEmpty)
        for tool in tools {
            let annotations = tool["annotations"] as? [String: Any]
            XCTAssertNotNil(annotations?["readOnlyHint"] as? Bool, "\(tool["name"] ?? "?")")
            XCTAssertNotNil(annotations?["destructiveHint"] as? Bool, "\(tool["name"] ?? "?")")
            XCTAssertNotNil(annotations?["openWorldHint"] as? Bool, "\(tool["name"] ?? "?")")
        }
        let navigate = tools.first { $0["name"] as? String == "browser_navigate" }?["annotations"] as? [String: Any]
        XCTAssertEqual(navigate?["openWorldHint"] as? Bool, true)
    }
}
