import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermUsage

/// AGT-N3: the spend cut by day, worktree, session and model, from the
/// logs' own slices; and the near-limit notice, never from a window that
/// has rolled over.
final class UsageBreakdownTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private var hour: Date { UsageTailScanner.hour(of: now) }

    private func tokens(_ input: Int, _ output: Int = 0) -> UsageTokens { UsageTokens(input: input, output: output) }

    private func entry(
        _ provider: UsageSnapshot.Provider = .claude, session: String, folder: String?, model: String = "claude-opus-5", hoursAgo: Int = 0,
        input: Int = 1_000_000
    ) -> UsageBreakdown.Entry {
        UsageBreakdown.Entry(
            provider: provider, session: session, folder: folder,
            slices: [UsageSlice.Key(hour: hour.addingTimeInterval(Double(-hoursAgo) * 3600), model: model): tokens(input)])
    }

    func testByWorktreeCountsASubfolderUnderItsCheckout() {
        let breakdown = UsageBreakdown(entries: [
            entry(session: "a", folder: "/tmp/fake-acme/api"),
            entry(session: "b", folder: "/tmp/fake-acme/api/Sources"),
            entry(session: "c", folder: "/tmp/fake-acme/web", input: 3_000_000),
            entry(session: "d", folder: nil, input: 10),
        ])
        let rows = breakdown.byWorktree(roots: ["/tmp/fake-acme/api", "/tmp/fake-acme/web"], home: "/tmp/home")
        XCTAssertEqual(rows.map(\.title), ["web", "api", "No folder in its log"])
        // 1 M in of Opus 5 is $5; two sessions in api are $10.
        XCTAssertEqual(rows[1].spend.dollars ?? 0, 10, accuracy: 0.001)
        XCTAssertEqual(rows[1].detail, "/tmp/fake-acme/api")
        XCTAssertEqual(UsageBreakdown.root(of: "/tmp/fake-acme/apiary", in: ["/tmp/fake-acme/api"]), "/tmp/fake-acme/apiary", "a prefix that isn't a folder")
        XCTAssertEqual(UsageBreakdown.root(of: "/tmp/x/", in: []), "/tmp/x")
    }

    func testBySessionFoldsSubagentsAndNamesItsWorktree() {
        let breakdown = UsageBreakdown(entries: [
            entry(session: "4f1c2a90-aaaa", folder: "/tmp/fake-acme/api"),
            entry(session: "4f1c2a90-aaaa", folder: "/tmp/fake-acme/api", model: "claude-sonnet-5"),
            entry(.codex, session: "0199-codex", folder: "/tmp/fake-acme/web", model: "gpt-5.6-sol", input: 10),
        ])
        let rows = breakdown.bySession(roots: ["/tmp/fake-acme/api"])
        XCTAssertEqual(rows.count, 2)
        XCTAssertEqual(rows[0].title, "api · 4f1c2a90")
        XCTAssertEqual(rows[0].provider, .claude)
        XCTAssertEqual(rows[0].spend.models.count, 2)
        XCTAssertEqual(rows[1].provider, .codex)
    }

    func testByModelAndTheTotal() {
        let breakdown = UsageBreakdown(entries: [
            entry(session: "a", folder: nil), entry(session: "b", folder: nil, model: "", input: 50),
        ])
        let rows = breakdown.byModel()
        XCTAssertEqual(rows.first?.detail, "claude-opus-5")
        XCTAssertEqual(rows.last?.title, "No model named")
        XCTAssertEqual(breakdown.spend.tokens.total, 1_000_050)
        XCTAssertEqual(breakdown.spend.unpriced, 50)
    }

    func testByDayHasEveryDayAndMoneyOnlyWhenAllIsPriced() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let breakdown = UsageBreakdown(entries: [
            entry(session: "a", folder: nil, hoursAgo: 0), entry(session: "b", folder: nil, hoursAgo: 49),
        ])
        let days = breakdown.byDay(from: now.addingTimeInterval(-7 * 86_400), to: now, calendar: calendar)
        XCTAssertEqual(days.count, 8, "seven days back and today, each a bar")
        XCTAssertEqual(days.filter { $0.spend.tokens.total > 0 }.count, 2)
        XCTAssertEqual(days.map(\.spend.tokens.total).reduce(0, +), 2_000_000, "nothing counted twice nor before the start")
        XCTAssertTrue(UsageBreakdown.barsInDollars(days))
        let unpriced = UsageBreakdown(entries: [entry(session: "c", folder: nil, model: "nobody-knows-1")])
        XCTAssertFalse(UsageBreakdown.barsInDollars(unpriced.byDay(from: now.addingTimeInterval(-86_400), to: now, calendar: calendar)))
    }

    func testTheCutsOffered() {
        XCTAssertFalse(UsageCut.offered(for: .today).contains(.day))
        XCTAssertEqual(UsageCut.offered(for: .month), UsageCut.allCases)
    }

    func testALogSaysItsFolderAndSession() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("usage-heads-\(UUID().uuidString)")
        let subagents = folder.appendingPathComponent("4f1c2a90/subagents")
        try FileManager.default.createDirectory(at: subagents, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let transcript = folder.appendingPathComponent("4f1c2a90.jsonl")
        try #"{"type":"user","cwd":"\/tmp\/fake-acme\/api","sessionId":"4f1c2a90"}"#.write(to: transcript, atomically: true, encoding: .utf8)
        XCTAssertEqual(UsageLogHeads.folder(of: transcript), "/tmp/fake-acme/api")
        XCTAssertEqual(UsageLogHeads.claudeSession(of: transcript), "4f1c2a90")
        XCTAssertEqual(UsageLogHeads.claudeSession(of: subagents.appendingPathComponent("agent-1.jsonl")), "4f1c2a90")
        let none = folder.appendingPathComponent("none.jsonl")
        try #"{"type":"user","cwd":"relative"}"#.write(to: none, atomically: true, encoding: .utf8)
        XCTAssertNil(UsageLogHeads.folder(of: none), "only an absolute folder")
        XCTAssertEqual(
            UsageLogHeads.codexSession(of: URL(fileURLWithPath: "/x/rollout-2026-11-28T10-00-00-0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b.jsonl")),
            "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b")
    }

    // MARK: The notice

    private func snapshot(_ percent: Double, resets: TimeInterval?, asOf: TimeInterval = -600) -> UsageSnapshot {
        var snapshot = UsageSnapshot(provider: .claude)
        snapshot.meters = [UsageMeter(name: "Session", usedPercent: percent, resetsAt: resets.map { now.addingTimeInterval($0) }, isSession: true)]
        snapshot.metersAsOf = now.addingTimeInterval(asOf)
        return snapshot
    }

    func testANoticeOnceAWindowPastTheThreshold() {
        let due = UsageAlert.notices([snapshot(86, resets: 7200)], threshold: 80, sent: [], now: now)
        XCTAssertEqual(due.count, 1)
        XCTAssertEqual(due[0].title, "Claude: Session at 86%")
        XCTAssertTrue(due[0].body.contains("figures from 10 min ago"), due[0].body)
        XCTAssertTrue(due[0].body.hasPrefix("Resets in 2 h"), due[0].body)
        XCTAssertTrue(UsageAlert.notices([snapshot(86, resets: 7200)], threshold: 80, sent: [due[0].window], now: now).isEmpty, "once a window")
        // The next window is another one.
        XCTAssertEqual(UsageAlert.notices([snapshot(86, resets: 7200 + 5 * 3600)], threshold: 80, sent: [due[0].window], now: now).count, 1)
    }

    /// An agent works out the reset anew each time that it writes it down:
    /// the same window a few seconds off, on either side of a minute.
    func testAWindowToldALittleDifferentlyIsTheSameOne() {
        let due = UsageAlert.notices([snapshot(86, resets: 7200)], threshold: 80, sent: [], now: now)
        for apart in [-600, -61, -1, 1, 59, 61, 600] as [TimeInterval] {
            XCTAssertTrue(
                UsageAlert.notices([snapshot(90, resets: 7200 + apart)], threshold: 80, sent: due.map(\.window), now: now).isEmpty, "\(apart) s")
        }
        XCTAssertEqual(UsageAlert.notices([snapshot(90, resets: 7200 + 601)], threshold: 80, sent: due.map(\.window), now: now).count, 1)
        // Another agent's, and another meter's, that end at the same time.
        var codex = UsageSnapshot(provider: .codex)
        codex.meters = snapshot(90, resets: 7200).meters
        var weekly = snapshot(90, resets: 7200)
        weekly.meters = [UsageMeter(name: "Weekly", usedPercent: 90, resetsAt: now.addingTimeInterval(7200))]
        XCTAssertEqual(UsageAlert.notices([codex, weekly], threshold: 80, sent: due.map(\.window), now: now).count, 2)
    }

    func testNeverOffNorBelowNorRolledOverNorUnknown() {
        XCTAssertTrue(UsageAlert.notices([snapshot(99, resets: 7200)], threshold: nil, sent: [], now: now).isEmpty, "off by default")
        XCTAssertTrue(UsageAlert.notices([snapshot(79, resets: 7200)], threshold: 80, sent: [], now: now).isEmpty)
        XCTAssertTrue(UsageAlert.notices([snapshot(99, resets: -60, asOf: -9 * 3600)], threshold: 80, sent: [], now: now).isEmpty, "rolled over")
        XCTAssertTrue(UsageAlert.notices([snapshot(99, resets: nil)], threshold: 80, sent: [], now: now).isEmpty, "no reset to tell")
    }

    func testTheSettingIsOffByDefault() {
        XCTAssertEqual(SettingsSchema.all.first { $0.key == "general.usageWarnAt" }?.defaultValue, .string("off"))
    }
}
