import XCTest

@testable import Overterm
@testable import OvertermCore

/// MCP-U4: an agent reads its tools once, when it connects; a setting
/// changed after that says, beside itself, that the agent doesn't see it
/// until it connects again.
@MainActor
final class MCPToolListingsTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_000_000)

    func testAChangeAfterAPaneReadItsListIsBehind() {
        let listings = MCPToolListings(settings: nil)
        listings.changed(["docker.agentAccess"], at: start)
        XCTAssertTrue(listings.behind.isEmpty, "no agent has read its tools: nothing to say")
        listings.listed(pane: "a", at: start.addingTimeInterval(1))
        XCTAssertTrue(listings.behind.isEmpty, "changed before the pane read its list: it has it")
        listings.changed(["docker.agentAccess", "appearance.theme"], at: start.addingTimeInterval(2))
        XCTAssertEqual(listings.behind, ["docker.agentAccess"], "only agent tool settings")
        XCTAssertTrue(listings.isBehind("docker.agentAccess"))
    }

    func testEveryPaneReadingAgainOrClosingClearsIt() {
        let listings = MCPToolListings(settings: nil)
        listings.listed(pane: "a", at: start)
        listings.listed(pane: "b", at: start)
        listings.changed(["browser.agentControl"], at: start.addingTimeInterval(1))
        listings.listed(pane: "a", at: start.addingTimeInterval(2))
        XCTAssertEqual(listings.behind, ["browser.agentControl"], "b still has the old list")
        listings.forget(pane: "b")
        XCTAssertTrue(listings.behind.isEmpty, "every open pane has the new list")
    }

    func testItFollowsTheSettingsChanges() {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-listings-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let listings = MCPToolListings(settings: settings)
        listings.listed(pane: "a", at: Date().addingTimeInterval(-60))
        settings.set("activity.agentAccess", .bool(!settings.bool("activity.agentAccess")))
        XCTAssertEqual(listings.behind, ["activity.agentAccess"])
    }

    /// The keys are every setting the summary reads.
    func testTheKeysAreTheSummarys() {
        var read: Set<String> = []
        _ = AgentToolsSummary.rows { key in
            read.insert(key)
            return .bool(true)  // every switch on: each one behind it is read too
        }
        XCTAssertEqual(read, AgentToolsSummary.keys)
        for key in AgentToolsSummary.keys { XCTAssertNotNil(SettingsSchema.byKey[key], key) }
    }
}
