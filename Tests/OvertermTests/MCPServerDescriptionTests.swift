import XCTest

@testable import Overterm
@testable import OvertermCore

/// MCP-U8: the server keeps its name — agents and people's permission
/// rules know its tools by it — and says what it is now: its title, and
/// its instructions naming the groups it carries.
@MainActor
final class MCPServerDescriptionTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-mcp-server-\(UUID().uuidString)")

    override func tearDown() {
        try? FileManager.default.removeItem(at: dir)
    }

    private func settings(_ values: [String: Bool]) throws -> Settings {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        for (key, value) in values { XCTAssertTrue(settings.set(key, .bool(value)), key) }
        return settings
    }

    func testInitializeKeepsTheNameAndGivesATitle() async throws {
        let settings = try settings(["browser.agentControl": true])
        let answer = await BrowserMCP.handle(
            ["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": BrowserMCP.protocolVersion]], browser: { nil },
            settings: settings)
        let result = answer?["result"] as? [String: Any]
        let info = result?["serverInfo"] as? [String: Any]
        XCTAssertEqual(info?["name"] as? String, "overterm-browser", "renamed, every agent's tool names and permission rules would change")
        XCTAssertEqual(info?["title"] as? String, "Overterm")
        XCTAssertTrue((result?["instructions"] as? String)?.hasPrefix("This server is Overterm") == true)
    }

    func testTheIntroductionNamesTheGroupsOn() throws {
        let settings = try settings(["browser.agentControl": true, "docker.agentAccess": true, "activity.agentAccess": false])
        let said = BrowserMCP.serverIntroduction(in: settings)
        XCTAssertTrue(said.contains("Browser") && said.contains("Docker"), said)
        XCTAssertFalse(said.contains("port_"), "Activity off: its prefixes not named")
        settings.set("activity.agentAccess", .bool(true))
        XCTAssertTrue(BrowserMCP.serverIntroduction(in: settings).contains("port_ and proc_"))
    }
}
