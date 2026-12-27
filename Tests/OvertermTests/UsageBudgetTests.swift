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

    /// `millions` of input tokens of gpt-5.1 ($1.25 a million) `hoursAgo`.
    private func entry(
        _ session: String, provider: UsageSnapshot.Provider = .codex, folder: String? = "/w/web", millions: Double, hoursAgo: Double = 0,
        model: String = "gpt-5.1"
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
        XCTAssertEqual(day.by, [UsageBudget.Spender(provider: .codex, session: "a", folder: "/w/web")], "only who spent today")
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

    /// What was said is as old as the app's run: a week of sessions that
    /// had ended was said again at each start.
    func testASessionThatEndedBeforeTodayIsNoNews() {
        let ended = entry("s1", millions: 10, hoursAgo: 30)
        XCTAssertTrue(UsageBudget(perTask: 2).breaches(UsageBreakdown(entries: [ended]), now: now, calendar: calendar).isEmpty)
        // Another in the same folder goes on, and it isn't.
        let other = entry("s2", millions: 1)
        XCTAssertTrue(UsageBudget(perTask: 2).breaches(UsageBreakdown(entries: [ended, other]), now: now, calendar: calendar).isEmpty)
        let goesOn = entry("s1", millions: 0.001)
        let found = UsageBudget(perTask: 2).breaches(UsageBreakdown(entries: [ended, goesOn]), now: now, calendar: calendar)
        XCTAssertEqual(found.map(\.by), [[UsageBudget.Spender(provider: .codex, session: "s1", folder: "/w/web")]])
        XCTAssertEqual(found.first?.spent ?? 0, 12.501_25, accuracy: 1e-6, "all that it cost")
    }

    /// On the day the clocks go forward in London midnight is UTC's, and the
    /// next one is an hour before UTC's: in the same day of it.
    func testTheDayAfterTheClocksChangeIsAnotherDay() throws {
        var london = Calendar(identifier: .gregorian)
        london.timeZone = try XCTUnwrap(TimeZone(identifier: "Europe/London"))
        var sent: Set<String> = []
        for noon in ["2033-03-26T12:00:00Z", "2033-03-27T12:00:00Z", "2033-03-28T12:00:00Z"] {
            let now = try XCTUnwrap(UsageBytes.instant(noon))
            let spent = UsageBreakdown.Entry(
                provider: .codex, session: "a", folder: nil, slices: [UsageSlice.Key(hour: now, model: "gpt-5.1"): UsageTokens(input: 4_000_000)])
            let found = UsageBudget(daily: 4).breaches(UsageBreakdown(entries: [spent]), sent: sent, now: now, calendar: london)
            XCTAssertEqual(found.count, 1, noon)
            sent.formUnion(found.map(\.key))
        }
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
            by: [UsageBudget.Spender(provider: .claude, session: "s1", folder: "/w/web/sub")], title: "t", body: "b")
        XCTAssertTrue(UsageBudget.concerns(task, agent: .claude, session: "s1", folder: "/elsewhere"), "its own session, wherever")
        XCTAssertFalse(UsageBudget.concerns(task, agent: .claude, session: "s2", folder: "/w/web/sub"), "another session in its folder")
        XCTAssertTrue(UsageBudget.concerns(task, agent: .claude, session: nil, folder: "/w/web"), "the folder above the log's")
        XCTAssertFalse(UsageBudget.concerns(task, agent: .codex, session: nil, folder: "/w/web"), "another agent in that folder")
        XCTAssertFalse(UsageBudget.concerns(task, agent: .claude, session: nil, folder: "/w/webapp"), "a sibling folder")
        XCTAssertFalse(UsageBudget.concerns(task, agent: .claude, session: nil, folder: nil))
        let day = UsageBudget.Breach(
            kind: .day, key: "d", spent: 9, limit: 5, unpriced: 0,
            by: [
                UsageBudget.Spender(provider: .codex, session: "s3", folder: "/w/api"), UsageBudget.Spender(provider: .claude, session: "s4", folder: nil),
            ], title: "t", body: "b")
        XCTAssertTrue(UsageBudget.concerns(day, agent: .codex, session: nil, folder: "/w/api"))
        XCTAssertFalse(UsageBudget.concerns(day, agent: .claude, session: nil, folder: "/w/api"), "that agent spent nothing there")
        XCTAssertTrue(UsageBudget.concerns(day, agent: .claude, session: "s4", folder: "/w/api"))
        XCTAssertFalse(UsageBudget.concerns(day, agent: .codex, session: nil, folder: "/w/web"))
    }

    /// Two Claudes at work in one checkout, each in its own tab: only the
    /// one that spent it is marked.
    @MainActor func testOnlyTheSessionsOwnTabIsMarked() {
        let breach = UsageBudget.Breach(
            kind: .task(provider: .claude, session: "s1", folder: "/w/web"), key: "k", spent: 3, limit: 2, unpriced: 0,
            by: [UsageBudget.Spender(provider: .claude, session: "s1", folder: "/w/web")], title: "t", body: "b")
        func tab(_ agent: Agent?, seen: AgentResume? = nil) -> Tab {
            let tab = Tab(terminal: TerminalView(workingDirectory: "/w/web"), agent: agent)
            if let seen { tab.paneResumes[ObjectIdentifier(tab.terminal)] = seen }
            return tab
        }
        XCTAssertTrue(UsageBudgetWatch.isAbout(breach, tab(.claude, seen: AgentResume(agent: .claude, session: "s1"))))
        XCTAssertFalse(UsageBudgetWatch.isAbout(breach, tab(.claude, seen: AgentResume(agent: .claude, session: "s2"))))
        XCTAssertTrue(UsageBudgetWatch.isAbout(breach, tab(nil, seen: AgentResume(agent: .claude, session: "s1"))), "typed into a shell")
        XCTAssertTrue(UsageBudgetWatch.isAbout(breach, tab(.claude)), "opened for one, and its session not seen yet")
        XCTAssertFalse(UsageBudgetWatch.isAbout(breach, tab(.codex)))
        XCTAssertFalse(UsageBudgetWatch.isAbout(breach, tab(nil)), "a shell in that folder")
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
            kind: .task(provider: .codex, session: "s", folder: nil), key: "k", spent: 3, limit: 2, unpriced: 0, by: [],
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
