import XCTest

@testable import Overterm
@testable import OvertermDatabase

/// Who ran a statement, and what agents tried and were refused (DB-N9).
final class DatabaseAgentHistoryTests: XCTestCase {
    private let connection = UUID()

    private func item(_ sql: String, agent: String? = nil, error: String? = nil, refused: Bool? = nil) -> DatabaseModel.HistoryItem {
        DatabaseModel.HistoryItem(connection: connection, sql: sql, date: Date(), rows: nil, error: error, agent: agent, refused: refused)
    }

    func testTheHistoryIsFilteredByWhoRanIt() {
        let mine = item("SELECT 1")
        let agents = item("SELECT 2", agent: "Asked through MCP by Claude Code in the tab “shop”")
        XCTAssertTrue(DatabaseModel.HistoryWho.you.includes(mine))
        XCTAssertFalse(DatabaseModel.HistoryWho.you.includes(agents))
        XCTAssertTrue(DatabaseModel.HistoryWho.agents.includes(agents))
        XCTAssertTrue(DatabaseModel.HistoryWho.all.includes(mine) && DatabaseModel.HistoryWho.all.includes(agents))
    }

    func testARefusalIsKeptAndSaidAsNotRun() {
        let refused = item("DELETE FROM t", agent: "An agent", error: "Agents only read here: DELETE writes.", refused: true)
        XCTAssertEqual(DatabaseHistoryText.outcome(refused), "Not run: Agents only read here: DELETE writes.")
        XCTAssertEqual(DatabaseHistoryText.outcome(item("SELECT x", error: "no column x")), "Failed: no column x")
        XCTAssertEqual(
            DatabaseHistoryText.agentSummary([refused, item("SELECT 1", agent: "An agent"), item("SELECT 2", agent: "An agent")]),
            "Agents: 2 run, 1 refused or declined")
        XCTAssertNil(DatabaseHistoryText.agentSummary([]))
    }

    func testAnOlderHistoryFileStillReads() throws {
        let old = #"[{"id":"\#(UUID().uuidString)","connection":"\#(connection.uuidString)","sql":"SELECT 1","date":0}]"#
        let items = try JSONDecoder().decode([DatabaseModel.HistoryItem].self, from: Data(old.utf8))
        XCTAssertEqual(items.first?.refused, nil)
    }
}
