import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermUsage

/// Spend budgets (ERA-N5): what is past a cap a day or a task, from the
/// logs' breakdown — said once, an estimate in every sentence, unpriced
/// tokens named and never counted —, which tabs a breach is about, and
/// the stop question's words. Pure: no log is read here.
final class UsageBudgetTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 2_000_000_000)
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }

    /// `millions` of input tokens of gpt-5.5 ($1.25 a million) `hoursAgo`.
    private func entry(
        _ session: String, provider: UsageSnapshot.Provider = .codex, folder: String? = "/w/web", millions: Double, hoursAgo: Double = 0,
        model: String = "gpt-5.5"
    ) -> UsageBreakdown.Entry {
        let hour = UsageTailScanner.hour(of: now.addingTimeInterval(-hoursAgo * 3600))
        return UsageBreakdown.Entry(
            provider: provider, session: session, folder: folder,
            slices: [UsageSlice.Key(hour: hour, model: model): UsageTokens(input: Int(millions * 1_000_000))])
    }

    func testNoCapSaysNothing() {
        let breakdown = UsageBreakdown(entries: [entry("a", millions: 100)])
        XCTAssertFalse(UsageBudget().isSet)
        XCTAssertTrue(UsageBudget(daily: 0, perTask: 0).breaches(breakdown, now: now, calendar: calendar).isEmpty)
    }

    func testTheDayCapCountsTodayAloneAndSaysItOnce() throws {
        let midnight = calendar.startOfDay(for: now)
        let sinceMidnight = now.timeIntervalSince(midnight) / 3600
        let breakdown = UsageBreakdown(entries: [
            entry("a", millions: 4),  // $5 today
            entry("b", folder: "/w/api", millions: 40, hoursAgo: sinceMidnight + 2),  // yesterday: not today's
        ])
        let budget = UsageBudget(daily: 4)
        let found = budget.breaches(breakdown, now: now, calendar: calendar)
        let day = try XCTUnwrap(found.first)
        XCTAssertEqual(found.count, 1)
        XCTAssertEqual(day.kind, .day)
        XCTAssertEqual(day.spent, 5, accuracy: 0.001)
        XCTAssertTrue(day.title.contains("$5.00") && day.title.contains("$4.00 a day"), day.title)
        XCTAssertTrue(day.body.contains("estimate"), day.body)
        XCTAssertEqual(day.folders, ["/w/web"], "only the folders that spent today")
        // Said: not again the same day.
        XCTAssertTrue(budget.breaches(breakdown, sent: [day.key], now: now, calendar: calendar).isEmpty)
        // Under the cap: nothing.
        XCTAssertTrue(UsageBudget(daily: 6).breaches(breakdown, now: now, calendar: calendar).isEmpty)
    }

    func testTheTaskCapCountsASessionAcrossItsLogsAndDays() throws {
        let breakdown = UsageBreakdown(entries: [
            entry("s1", millions: 1, hoursAgo: 30),
            entry("s1", millions: 1),  // the same session: $2.50 in all
            entry("s2", folder: "/w/api", millions: 1),  // $1.25
        ])
        let found = UsageBudget(perTask: 2).breaches(breakdown, now: now, calendar: calendar)
        let task = try XCTUnwrap(found.first)
        XCTAssertEqual(found.count, 1)
        XCTAssertEqual(task.kind, .task(provider: .codex, session: "s1", folder: "/w/web"))
        XCTAssertEqual(task.spent, 2.5, accuracy: 0.001)
        XCTAssertTrue(task.title.hasPrefix("Codex session in web"), task.title)
        XCTAssertTrue(UsageBudget(perTask: 2).breaches(breakdown, sent: [task.key], now: now, calendar: calendar).isEmpty)
    }

    func testUnpricedTokensAreNamedNeverCounted() throws {
        let breakdown = UsageBreakdown(entries: [entry("a", millions: 4), entry("b", millions: 3, model: "some-unknown-model")])
        let day = try XCTUnwrap(UsageBudget(daily: 1).breaches(breakdown, now: now, calendar: calendar).first)
        XCTAssertEqual(day.spent, 5, accuracy: 0.001)
        XCTAssertEqual(day.unpriced, 3_000_000)
        XCTAssertTrue(day.body.contains("no price"), day.body)
        // Only unpriced spend: no money, so no cap is said passed.
        let unknown = UsageBreakdown(entries: [entry("b", millions: 30, model: "some-unknown-model")])
        XCTAssertTrue(UsageBudget(daily: 1, perTask: 1).breaches(unknown, now: now, calendar: calendar).isEmpty)
    }

    func testWhichTabsABreachIsAbout() throws {
        let task = UsageBudget.Breach(
            kind: .task(provider: .claude, session: "s1", folder: "/w/web/sub"), key: "k", spent: 3, limit: 2, unpriced: 0,
            folders: ["/w/web/sub"], title: "t", body: "b")
        XCTAssertTrue(UsageBudget.concerns(task, folder: "/elsewhere", agent: .codex, sessions: ["s1"]), "its own session, wherever")
        XCTAssertTrue(UsageBudget.concerns(task, folder: "/w/web", agent: .claude, sessions: []), "the folder above the log's")
        XCTAssertFalse(UsageBudget.concerns(task, folder: "/w/web", agent: .codex, sessions: []), "another agent in that folder")
        XCTAssertFalse(UsageBudget.concerns(task, folder: "/w/webapp", agent: .claude, sessions: []), "a sibling folder")
        let day = UsageBudget.Breach(kind: .day, key: "d", spent: 9, limit: 5, unpriced: 0, folders: ["/w/api"], title: "t", body: "b")
        XCTAssertTrue(UsageBudget.concerns(day, folder: "/w/api", agent: .codex, sessions: []))
        XCTAssertFalse(UsageBudget.concerns(day, folder: "/w/web", agent: .codex, sessions: []))
    }

    func testTabInfoSaysTheTaskBudget() {
        XCTAssertNil(UsageBudget.ofTask(3, cap: nil))
        XCTAssertEqual(UsageBudget.ofTask(3.1, cap: 10), "≈ $3.10 of your $10.00 a task")
        XCTAssertEqual(UsageBudget.ofTask(12, cap: 10), "≈ $12.00 of your $10.00 a task — past it")
        let usage = ClaudeUsage(input: 1_000_000, output: 0, cacheRead: 0, cacheWrite: 0, replies: 3, model: "claude-sonnet-4-5")
        let lines = TabInfoView.claudeLines(usage, taskBudget: 1)
        XCTAssertTrue(lines[0].contains("an estimate"), lines[0])
        XCTAssertEqual(lines.count, 2)
    }

    func testTheStopQuestionSaysItAsksAgain() {
        let breach = UsageBudget.Breach(
            kind: .task(provider: .codex, session: "s", folder: nil), key: "k", spent: 3, limit: 2, unpriced: 0, folders: [],
            title: "Codex session: ≈ $3.00, past your $2.00 a task", body: UsageBudget.estimate(unpriced: 0))
        XCTAssertEqual(UsageBudgetQuestion.title(tab: "web", agent: .codex), "Stop Codex in “web”?")
        let detail = UsageBudgetQuestion.detail(breach)
        XCTAssertTrue(detail.contains("asks once more") && detail.contains("Keep Going"), detail)
    }

    func testTheBudgetMarksTheTab() {
        var activity = TabActivity()
        XCTAssertTrue(activity.budgetPassed("over"))
        XCTAssertEqual(activity.mark, .failed)
        XCTAssertFalse(activity.budgetPassed("over"), "the same words again: nothing new")
    }

    func testBudgetSettingsAreHeldWhenEditedOutside() {
        for key in ["general.usageDayBudget", "general.usageTaskBudget", "general.usageBudgetStop", "general.usageWarnAt"] {
            XCTAssertTrue(SettingsSchema.heldKeys.contains(key), key)
        }
    }
}
