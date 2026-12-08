import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermSimulator
@testable import OvertermAPI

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
    /// what `tools/list` adds only at times — Kubernetes' writes while a
    /// context allows them, the simulator's taps while it takes them.
    private var everyTool: [String] {
        _ = BrowserMCP.features
        let listed = (BrowserMCP.tools + BrowserMCP.featuresStorage.flatMap { $0.tools } + SimulatorMCP.inputTools).compactMap { $0["name"] as? String }
        return listed + KubeMCP.writes
    }

    func testEveryToolIsClassed() {
        let tools = everyTool
        XCTAssertGreaterThan(tools.count, 60, "every group's tools: \(tools.count)")
        // Every group is in the list, so none is left out of the check.
        for prefix in ["browser_", "sim_", "api_", "notes_", "db_", "storage_", "docker_", "k8s_", "tf_", "port_", "proc_", "git_", "pr_", "ui_", "set_status", "ask_user"] {
            XCTAssertTrue(tools.contains { $0.hasPrefix(prefix) }, "no \(prefix) tool enumerated")
        }
        for name in tools { XCTAssertNotNil(MCPToolAnnotations.table[name], "\(name) isn't classed in MCPToolAnnotations") }
    }

    /// MCP-N10: a tool said to destroy is asked where it writes, or says
    /// what guards it instead (`MCPToolAnnotations.unasked`) — never
    /// neither, and never both.
    func testEveryDestructiveToolIsAskedOrSaysWhyNot() {
        var asked = Set(DockerMCP.writes).union(KubeMCP.writes)
        // Each asks in its own code: db_query's writes (DatabaseMCP), proc_stop (ActivityMCP+Stop),
        // tf_test with real providers (TerraformMCP+Test), a storage write every time (BrowserStorageGate).
        asked.formUnion(["db_query", "proc_stop", "tf_test", "browser_storage_set"])
        // The browser's and the simulator's acting tools, before each call unless granted (AgentToolGate).
        asked.formUnion(AgentToolGate.tools)
        // The API client's: anything but a read is asked (API-G1).
        for name in everyTool where name.hasPrefix("api_") && MCPToolAnnotations.hints(for: name).destructive {
            XCTAssertEqual(APIAgentGate.decide(tool: name, method: "DELETE", production: false, productionAllowed: false), .ask, name)
            asked.insert(name)
        }
        let destructive = everyTool.filter { MCPToolAnnotations.hints(for: $0).destructive }
        XCTAssertFalse(destructive.isEmpty)
        for name in destructive {
            let unasked = MCPToolAnnotations.unasked[name] != nil
            XCTAssertTrue(asked.contains(name) || unasked, "\(name) is destructive, asks nothing and says no reason")
            XCTAssertFalse(asked.contains(name) && unasked, "\(name) is asked and said not to be")
        }
        for name in MCPToolAnnotations.unasked.keys {
            XCTAssertTrue(MCPToolAnnotations.hints(for: name).destructive, "\(name) needs no reason: it isn't destructive")
        }
        for name in asked where everyTool.contains(name) {
            XCTAssertFalse(MCPToolAnnotations.hints(for: name).readOnly, "\(name) asks before a write, so it isn't read only")
        }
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
