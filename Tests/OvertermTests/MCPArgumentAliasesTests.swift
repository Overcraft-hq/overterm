import XCTest

@testable import Overterm

/// MCP-U7: another group's name for the same thing is read as the tool's
/// own; the tool's own names keep working, and nothing is renamed.
final class MCPArgumentAliasesTests: XCTestCase {
    private func normalized(_ arguments: [String: Any], _ properties: Set<String>) -> [String: Any] {
        MCPArgumentAliases.normalized(arguments, properties: properties)
    }

    func testAnotherGroupsNameIsReadAsTheToolsOwn() {
        // docker_logs: contains, tail.
        let docker = normalized(["container": "web", "grep": "boom", "limit": 50], ["container", "tail", "contains", "level"])
        XCTAssertEqual(docker["contains"] as? String, "boom")
        XCTAssertEqual(docker["tail"] as? Int, 50)
        XCTAssertNil(docker["grep"])
        XCTAssertNil(docker["limit"])
        // k8s_logs: grep, tail; k8s_get: filter.
        XCTAssertEqual(normalized(["contains": "boom"], ["grep", "tail", "since"])["grep"] as? String, "boom")
        XCTAssertEqual(normalized(["contains": "web"], ["kind", "filter", "limit"])["filter"] as? String, "web")
        // api_send: max_body_chars; notes_read: max_chars; storage_read: max_bytes.
        XCTAssertEqual(normalized(["max_chars": 100], ["request", "max_body_chars"])["max_body_chars"] as? Int, 100)
        XCTAssertEqual(normalized(["max_bytes": 100], ["note", "max_chars"])["max_chars"] as? Int, 100)
        XCTAssertEqual(normalized(["max_chars": 100], ["key", "max_bytes"])["max_bytes"] as? Int, 100)
        // db_query: sql, or statement.
        XCTAssertEqual(normalized(["statement": "SELECT 1"], ["connection", "sql"])["sql"] as? String, "SELECT 1")
    }

    func testTheToolsOwnNameWinsAndStillWorks() {
        let both = normalized(["sql": "SELECT 1", "statement": "SELECT 2"], ["sql"])
        XCTAssertEqual(both["sql"] as? String, "SELECT 1")
        XCTAssertNil(both["statement"])
        let own = normalized(["contains": "x", "tail": 3], ["contains", "tail"])
        XCTAssertEqual(own["contains"] as? String, "x")
        XCTAssertEqual(own["tail"] as? Int, 3)
    }

    func testAToolWithoutTheConceptIsLeftAlone() {
        let untouched = normalized(["grep": "x", "statement": "y"], ["url"])
        XCTAssertEqual(untouched["grep"] as? String, "x")
        XCTAssertEqual(untouched["statement"] as? String, "y")
        // Two names of one group its own: neither is guessed.
        let two = normalized(["limit": 5], ["limit", "tail"])
        XCTAssertEqual(two["limit"] as? Int, 5)
        XCTAssertNil(two["tail"])
    }

    /// Every group names at least one argument a tool takes today.
    @MainActor
    func testEveryGroupIsATakenName() {
        _ = BrowserMCP.features
        let taken = Set(
            (BrowserMCP.tools + BrowserMCP.featuresStorage.flatMap { $0.tools }).flatMap { tool -> [String] in
                let properties = (tool["inputSchema"] as? [String: Any])?["properties"] as? [String: Any] ?? [:]
                return Array(properties.keys)
            })
        for group in MCPArgumentAliases.groups { XCTAssertFalse(taken.isDisjoint(with: group), "\(group)") }
    }
}
