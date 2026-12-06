import XCTest

@testable import Overterm
@testable import OvertermCore

/// The vertical tab list's rows (`TabList`): sections in the strip's
/// order, the branch from the window's worktrees, the pull request only
/// for one of them, ports and the last notice in a line.
@MainActor
final class TabListTests: XCTestCase {
    private let main = Worktree(
        path: URL(fileURLWithPath: "/w/shop"), head: nil, branch: "main", isBare: false, isDetached: false, isLocked: false, isMain: true)
    private let feature = Worktree(
        path: URL(fileURLWithPath: "/w/shop/.worktrees/cart"), head: nil, branch: "feat/cart", isBare: false, isDetached: false, isLocked: false,
        isMain: false)

    private func pull(_ number: Int, _ state: PullRequestSummary.State, failing: Bool = false) -> PullRequestSummary {
        PullRequestSummary(
            number: number, title: "t", branch: "feat/cart", state: state, url: nil,
            checks: CheckSummary(failing ? [Check(name: "CI", state: .failure, url: nil)] : [Check(name: "CI", state: .success, url: nil)]))
    }

    func testSectionsFollowTheStrip() {
        let island = UUID()
        let other = UUID()
        let (a, b, c, d, e) = (UUID(), UUID(), UUID(), UUID(), UUID())
        let sections = TabList.sections([
            .init(tab: a), .init(tab: b),
            .init(tab: c, group: (island, "shop", .blue)), .init(tab: d, group: (island, "shop", .blue)),
            .init(tab: e, group: (other, "infra", .green)),
        ])
        XCTAssertEqual(sections.map(\.title), [nil, "shop", "infra"])
        XCTAssertEqual(sections.map(\.tabs), [[a, b], [c, d], [e]])
        XCTAssertEqual(sections[1].color, .blue)
        XCTAssertEqual(TabList.sections([]), [])
        // Loose tabs either side of an island are two sections, as the strip draws them.
        let split = TabList.sections([.init(tab: a), .init(tab: c, group: (island, "shop", .blue)), .init(tab: b)])
        XCTAssertEqual(split.map(\.tabs), [[a], [c], [b]])
    }

    func testBranchAndPullRequestFromTheWindowsWorktrees() {
        var facts = TabList.Facts(title: "cart")
        facts.checkout = "/w/shop/.worktrees/cart/web"
        let row = TabList.row(facts, worktrees: [main, feature], pullRequests: ["feat/cart": pull(42, .open, failing: true)])
        XCTAssertEqual(row.branch, "feat/cart", "the deepest worktree holding the folder")
        XCTAssertEqual(row.pullRequest, "#42 open · checks failing")
        XCTAssertEqual(row.pullRequestState, .open)

        facts.checkout = "/w/shop"
        XCTAssertEqual(TabList.row(facts, worktrees: [main, feature], pullRequests: [:]).branch, "main")
        XCTAssertNil(TabList.row(facts, worktrees: [main, feature], pullRequests: [:]).pullRequest)

        // Another repository: its HEAD's branch, but never this one's pull request of the same name.
        facts.checkout = "/elsewhere/shop"
        facts.headBranch = "feat/cart"
        let elsewhere = TabList.row(facts, worktrees: [main, feature], pullRequests: ["feat/cart": pull(42, .open)])
        XCTAssertEqual(elsewhere.branch, "feat/cart")
        XCTAssertNil(elsewhere.pullRequest)

        // A sibling folder whose name starts the same is not inside it.
        XCTAssertNil(TabList.worktree(containing: "/w/shopfront", in: [main]))
        XCTAssertNil(TabList.row(TabList.Facts(title: "none"), worktrees: [main], pullRequests: [:]).branch)
    }

    func testPullRequestWords() {
        XCTAssertEqual(TabList.pullRequestLine(pull(7, .draft)), "#7 draft")
        XCTAssertEqual(TabList.pullRequestLine(pull(7, .merged, failing: true)), "#7 merged", "a merged one's checks are history")
        XCTAssertEqual(TabList.pullRequestLine(pull(7, .closed)), "#7 closed")
        var asked = pull(7, .open)
        asked.reviewDecision = .changesRequested
        XCTAssertEqual(TabList.pullRequestLine(asked), "#7 open · changes requested")
    }

    func testPorts() {
        XCTAssertNil(TabList.portsLine([]))
        XCTAssertEqual(TabList.portsLine([5173, 3000, 3000]), ":3000 :5173", "each once, lowest first")
        XCTAssertEqual(TabList.portsLine([9000, 8080, 3000, 5432, 6379]), ":3000 :5432 :6379 +2")
    }

    func testStateAndNotice() {
        var facts = TabList.Facts(title: "api")
        XCTAssertEqual(TabList.state(facts), "Idle")
        facts.agent = .claude
        XCTAssertEqual(TabList.state(facts), "Claude · Idle")
        facts.quiet = true
        XCTAssertEqual(TabList.state(facts), "Claude · Quiet")
        facts.quiet = false

        facts.agentStatus = "Running the migrations"
        XCTAssertEqual(TabList.notice(facts), "Running the migrations", "its agent's own line while nothing is asked")
        facts.activity.handle(.notification(title: "Claude Code", body: "Claude needs your permission\nto use Bash"), visible: false)
        XCTAssertEqual(TabList.state(facts), "Claude · Waiting for you")
        XCTAssertEqual(TabList.notice(facts), "Claude Code — Claude needs your permission to use Bash", "the notification first, on one line")
        let row = TabList.row(facts, worktrees: [], pullRequests: [:])
        XCTAssertEqual(row.mark, .waiting)
        XCTAssertTrue(row.spoken.hasPrefix("api, Claude · Waiting for you"), row.spoken)

        facts.agentStatus = String(repeating: "x", count: 300)
        facts.activity = TabActivity()
        XCTAssertEqual(TabList.notice(facts)?.count, 120, "cut")
        facts.agentStatus = "  \n "
        XCTAssertNil(TabList.notice(facts))
    }
}
