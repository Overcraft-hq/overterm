import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermUsage
@testable import OvertermAgents

/// Tab Info's session section for every agent (ACT-G4): which agent it is
/// about, a Codex session's usage off the end of its rollout — in a
/// scratch sessions folder, never ~/.codex —, its quota with its age and
/// never a rolled-over percentage, and a plain sentence for the agents
/// whose usage isn't read.
final class TabInfoAgentSessionTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("tabinfo-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func node(_ pid: pid_t, _ name: String, cwd: String?) -> ProcessNode {
        ProcessNode(
            identity: ActivityProcessID(pid: pid, start: UInt64(pid)), parent: 1, name: name, maskedCommand: name, cpuPercent: 0, memory: 0,
            workingDirectory: cwd)
    }

    private func tokenCount(_ stamp: String, input: Int, cached: Int, output: Int, reasoning: Int, resets: Int) -> String {
        #"{"timestamp":"\#(stamp)","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":\#(input),"cached_input_tokens":\#(cached),"output_tokens":\#(output),"reasoning_output_tokens":\#(reasoning),"total_tokens":\#(input + output)},"last_token_usage":{"input_tokens":7,"cached_input_tokens":1,"output_tokens":3,"total_tokens":10}},"rate_limits":{"primary":{"used_percent":42.0,"window_minutes":300,"resets_at":\#(resets)},"secondary":{"used_percent":9.0,"window_minutes":10080,"resets_at":\#(resets)},"plan_type":"plus"}}}"#
    }

    @discardableResult
    private func rollout(id: String, cwd: String, lines: [String], day: String = "2026/12/05") throws -> URL {
        let folder = root.appendingPathComponent(day)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let meta =
            #"{"timestamp":"2026-12-05T09:00:00.000Z","type":"session_meta","payload":{"id":"\#(id)","cwd":"\#(cwd)","model":"gpt-5.5"}}"#
        let file = folder.appendingPathComponent("rollout-2026-12-05T09-00-00-\(id).jsonl")
        try ([meta] + lines).joined(separator: "\n").appending("\n").write(to: file, atomically: true, encoding: .utf8)
        return file
    }

    func testTheRunningAgentWinsOverTheTabsOwn() {
        let shell = node(10, "zsh", cwd: "/Users/Shared/ot-test/a")
        let codex = node(11, "codex", cwd: "/Users/Shared/ot-test/b")
        let found = TabInfoModel.agentSession(processes: [shell, codex], tabAgent: .claude, tabDirectory: "/Users/Shared/ot-test/a")
        XCTAssertEqual(found?.agent, .codex)
        XCTAssertEqual(found?.directory, "/Users/Shared/ot-test/b")
        // Nothing running: the tab's own agent, in the tab's folder.
        let idle = TabInfoModel.agentSession(processes: [shell], tabAgent: .gemini, tabDirectory: "/Users/Shared/ot-test/a")
        XCTAssertEqual(idle?.agent, .gemini)
        XCTAssertEqual(idle?.directory, "/Users/Shared/ot-test/a")
        // A plain shell tab with no agent: no section.
        XCTAssertNil(TabInfoModel.agentSession(processes: [shell], tabAgent: nil, tabDirectory: "/Users/Shared/ot-test/a"))
    }

    func testCodexSessionIsTheLastTotalsWithCachedTakenOut() throws {
        let resets = Int(Date().addingTimeInterval(3600).timeIntervalSince1970)
        let id = "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b"
        let file = try rollout(
            id: id, cwd: "/Users/Shared/ot-test/codex",
            lines: [
                tokenCount("2026-12-05T09:10:00.000Z", input: 1000, cached: 400, output: 100, reasoning: 20, resets: resets),
                #"{"timestamp":"2026-12-05T09:20:00.000Z","type":"response_item","payload":{"type":"message"}}"#,
                tokenCount("2026-12-05T09:30:00.000Z", input: 5000, cached: 3000, output: 700, reasoning: 200, resets: resets),
                // A limits-only event at the end: no totals, passed over.
                #"{"timestamp":"2026-12-05T09:31:00.000Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{}}}"#,
            ])
        let usage = try XCTUnwrap(CodexSessionUsage.read(file))
        XCTAssertEqual(usage.session, id)
        XCTAssertEqual(usage.tokens.input, 2000)
        XCTAssertEqual(usage.tokens.cacheRead, 3000)
        XCTAssertEqual(usage.tokens.output, 700)
        XCTAssertEqual(usage.reasoning, 200)
        XCTAssertEqual(usage.model, "gpt-5.5")
        XCTAssertEqual(usage.started, UsageBytes.instant("2026-12-05T09:00:00.000Z"))
        XCTAssertEqual(usage.lastActivity, UsageBytes.instant("2026-12-05T09:30:00.000Z"))
        XCTAssertNotNil(usage.dollars, "gpt-5.5 has a list price")
        XCTAssertEqual(usage.meters.first { $0.isSession }?.usedPercent, 42)
    }

    func testTheRolloutIsFoundByItsFolderOrItsId() throws {
        let resets = Int(Date().addingTimeInterval(3600).timeIntervalSince1970)
        let line = tokenCount("2026-12-05T09:10:00.000Z", input: 10, cached: 0, output: 1, reasoning: 0, resets: resets)
        let other = try rollout(id: "11111111-1111-4111-8111-111111111111", cwd: "/Users/Shared/ot-test/other", lines: [line])
        let mine = try rollout(id: "22222222-2222-4222-8222-222222222222", cwd: "/Users/Shared/ot-test/mine", lines: [line])
        XCTAssertEqual(TabInfoModel.codexRollout(session: nil, directory: "/Users/Shared/ot-test/mine", root: root)?.lastPathComponent, mine.lastPathComponent)
        XCTAssertEqual(
            TabInfoModel.codexRollout(session: "11111111-1111-4111-8111-111111111111", directory: "/Users/Shared/ot-test/mine", root: root)?.lastPathComponent,
            other.lastPathComponent)
        XCTAssertNil(TabInfoModel.codexRollout(session: nil, directory: "/Users/Shared/ot-test/nowhere", root: root))
    }

    func testTheQuotaLineCarriesItsAgeAndNeverAStalePercentage() {
        let now = Date(timeIntervalSince1970: 2_000_000_000)
        var usage = CodexSessionUsage(session: "s")
        usage.tokens = UsageTokens(input: 1000, output: 100, cacheRead: 0)
        usage.model = "gpt-5.5"
        usage.dollars = 0.008
        usage.lastActivity = now.addingTimeInterval(-600)
        usage.meters = [UsageMeter(name: "5-hour", usedPercent: 42, resetsAt: now.addingTimeInterval(3600), isSession: true)]
        let lines = TabInfoView.codexLines(usage, now: now)
        XCTAssertTrue(lines[0].contains("an estimate"), lines[0])
        XCTAssertTrue(lines[1].contains("42% used") && lines[1].contains("as of 10m ago"), lines[1])

        usage.meters = [UsageMeter(name: "5-hour", usedPercent: 42, resetsAt: now.addingTimeInterval(-60), isSession: true)]
        let rolled = TabInfoView.codexLines(usage, now: now)[1]
        XCTAssertTrue(rolled.contains("rolled over"), rolled)
        XCTAssertFalse(rolled.contains("42%"), rolled)
    }

    func testOtherAgentsAreSaidNotRead() {
        for agent in [Agent.opencode, .pi, .gemini] {
            let sentence = TabInfoView.unreadSentence(agent)
            XCTAssertTrue(sentence.hasPrefix(agent.productName), sentence)
            XCTAssertTrue(sentence.contains("isn't read"), sentence)
        }
    }
}
