import XCTest

@testable import Overterm

/// ERA-N9 (Overcraft-hq/issue-tracker#71, #61): Try with… — one task to two
/// or three agents on sibling branches, compared, one kept.
@MainActor
final class AgentComparisonTests: XCTestCase {
    private func record(_ agent: Agent, comparison: String? = "c1", created: Date, kept: Bool = false) -> TaskRecord {
        var record = TaskRecord(
            worktree: "/r/proj-wt-feat-x-\(agent.rawValue)", repo: "/r/proj", branch: "feat/x-\(agent.rawValue)", base: "main", task: "Kupon alanı ekle",
            agent: agent, comparison: comparison, created: created)
        record.kept = kept
        return record
    }

    func testEachAgentGetsASiblingBranchNamedAfterIt() {
        let branches = AgentComparison.branches("feat/x", agents: [.claude, .codex])
        XCTAssertEqual(branches.map(\.branch), ["feat/x-claude", "feat/x-codex"])
        XCTAssertEqual(branches.map(\.agent), [.claude, .codex])
        XCTAssertEqual(AgentComparison.stem("feat/x-codex", agent: .codex), "feat/x")
        XCTAssertEqual(AgentComparison.stem("feat/x", agent: .codex), "feat/x")
    }

    func testTwoOrThreeAgentsEachOnce() {
        XCTAssertNotNil(AgentComparison.problem([.claude]))
        XCTAssertNotNil(AgentComparison.problem([.claude, .claude]))
        XCTAssertNotNil(AgentComparison.problem([.claude, .codex, .gemini, .pi]))
        XCTAssertNil(AgentComparison.problem([.claude, .codex]))
        XCTAssertNil(AgentComparison.problem([.claude, .codex, .opencode]))
    }

    func testEntriesAreTheComparisonsRecordsInOrderWithTheirTabs() {
        let start = Date(timeIntervalSince1970: 1_000_000)
        let records = [
            record(.codex, created: start.addingTimeInterval(1)), record(.claude, created: start),
            TaskRecord(worktree: "/r/other", repo: "/r/proj", branch: "other", agent: .claude, created: start),
            record(.gemini, comparison: "c2", created: start),
        ]
        let tab = UUID()
        let tabs = [TaskBoard.TabFacts(id: tab, directory: "/r/proj-wt-feat-x-claude/src", mark: .waiting)]
        let counts = ["/r/proj-wt-feat-x-claude": AgentComparison.Count(files: 3, added: 40, removed: 12)]
        let entries = AgentComparison.entries(comparison: "c1", records: records, tabs: tabs, counts: counts, uncommitted: ["/r/proj-wt-feat-x-codex": 2])
        XCTAssertEqual(entries.map(\.agent), [.claude, .codex], "the comparison's own, oldest first")
        XCTAssertEqual(entries[0].tab, tab)
        XCTAssertEqual(entries[0].state, .needsYou)
        XCTAssertEqual(AgentComparison.stateText(entries[0]), "Needs you")
        XCTAssertEqual(entries[1].state, .noTab)
        XCTAssertEqual(AgentComparison.countText(entries[0]), "3 files +40 −12")
        XCTAssertEqual(AgentComparison.countText(entries[1]), "changes not read")
        XCTAssertEqual(entries[1].uncommitted, 2)
        XCTAssertEqual(AgentComparison.title(entries), "feat/x")
    }

    func testCostIsSaidOnlyWhereTheLogIsRead() {
        XCTAssertEqual(AgentComparison.costText(.notRead(.gemini)), "cost not read")
        XCTAssertEqual(AgentComparison.costText(.notFound(.claude)), "no log found")
        XCTAssertEqual(
            AgentComparison.costText(.read(dollars: 1.234, tokens: 45_600, model: nil, started: nil, last: nil)), "$1.23 · 45k tokens (estimate)")
        XCTAssertEqual(AgentComparison.costText(.read(dollars: nil, tokens: 900, model: nil, started: nil, last: nil)), "900 tokens")
    }

    func testElapsedStopsAtTheLastLineOnceIdle() {
        let start = Date(timeIntervalSince1970: 1_000_000)
        let now = start.addingTimeInterval(3_600)
        var entry = AgentComparison.entries(comparison: "c1", records: [record(.claude, created: start)], tabs: []).first!
        XCTAssertEqual(AgentComparison.elapsed(entry, now: now), 3_600)
        entry.cost = .read(dollars: nil, tokens: 1, model: nil, started: start, last: start.addingTimeInterval(600))
        XCTAssertEqual(AgentComparison.elapsed(entry, now: now), 600)
        entry.state = .working
        XCTAssertEqual(AgentComparison.elapsed(entry, now: now), 3_600, "still at it: to now")
        XCTAssertEqual(AgentComparison.duration(600), "10 min")
        XCTAssertEqual(AgentComparison.duration(3_900), "1 h 5 min")
    }

    func testComparingHeadsIsTheTwoBranchesCommits() {
        let entries = AgentComparison.entries(
            comparison: "c1", records: [record(.claude, created: Date()), record(.codex, created: Date().addingTimeInterval(1))], tabs: [])
        XCTAssertEqual(AgentComparison.compareSource(entries[0], entries[1]), .paths(base: "feat/x-claude", head: "feat/x-codex", paths: ["."]))
    }

    func testKeepingRemovesNothingAndSaysWhatTheOthersHold() {
        let start = Date()
        var entries = AgentComparison.entries(
            comparison: "c1", records: [record(.claude, created: start), record(.codex, created: start.addingTimeInterval(1))],
            tabs: [TaskBoard.TabFacts(id: UUID(), directory: "/r/proj-wt-feat-x-codex")], uncommitted: ["/r/proj-wt-feat-x-codex": 4])
        let question = AgentComparison.keepQuestion(entries[0], among: entries)
        XCTAssertEqual(question.title, "Keep Claude’s feat/x-claude?")
        XCTAssertTrue(question.detail.contains("Nothing is removed by this answer"))
        XCTAssertTrue(question.detail.contains("Codex: feat/x-codex — 4 files not committed, a tab open"), question.detail)
        XCTAssertEqual(AgentComparison.windDown(entries[1]), .closeTabs(1))
        entries[1].tabs = 0
        XCTAssertEqual(AgentComparison.windDown(entries[1]), .remove(uncommitted: 4))
        XCTAssertTrue(AgentComparison.windDownText(.remove(uncommitted: 4)).contains("4 files not committed go with it"))
    }

    func testKeepMarksOneSiblingOnlyAndSurvivesTheFile() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("comparison-\(UUID().uuidString)/tasks.json")
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        let records = TaskRecords(file: file)
        records.started(record(.claude, created: Date()))
        records.started(record(.codex, created: Date()))
        records.started(record(.gemini, comparison: "c2", created: Date()))
        records.keep("/r/proj-wt-feat-x-codex")
        let again = TaskRecords(file: file)
        XCTAssertEqual(again.records.filter(\.kept).map(\.branch), ["feat/x-codex"])
        XCTAssertEqual(again.records.first { $0.agent == .claude }?.comparison, "c1")
        records.keep("/r/proj-wt-feat-x-claude")
        XCTAssertEqual(records.records.filter(\.kept).map(\.branch), ["feat/x-claude"], "one kept a comparison")
    }

    func testAnOlderRecordHasNoComparison() throws {
        let json = #"[{"worktree":"/r/a","repo":"/r","branch":"a","created":"2026-01-01T00:00:00Z"}]"#
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("comparison-old-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        try json.write(to: file, atomically: true, encoding: .utf8)
        let records = TaskRecordStore.load(file: file)
        XCTAssertEqual(records.first?.comparison, nil)
        XCTAssertEqual(records.first?.kept, false)
    }
}
