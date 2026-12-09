import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// Stacked branches (issue-tracker#62): how a stack is derived, what needs
/// a restack, the restack's plan, refusals, conflicts and moves, Push
/// Stack's commands and the retarget offer — against throwaway
/// repositories under the test's own temporary folder, never the user's,
/// and a fake gh.
@MainActor
final class BranchStackTests: XCTestCase {
    // MARK: Pure

    private func pr(_ number: Int, _ branch: String, base: String?, state: PullRequestSummary.State = .open) -> PullRequestSummary {
        var pr = PullRequestSummary(number: number, title: branch, branch: branch, state: state, url: nil, checks: CheckSummary())
        pr.base = base
        pr.crossRepository = false
        return pr
    }

    func testConfigReadsGhMergeBaseOverGitTown() {
        let output = """
            branch.feature/a.gh-merge-base main
            branch.feature/b.gh-merge-base feature/a
            git-town-branch.feature/b.parent other
            git-town-branch.c.parent feature/b
            """
        let parsed = StackConfig.parse(output)
        XCTAssertEqual(parsed["feature/a"], StackParent("main", .ghMergeBase))
        XCTAssertEqual(parsed["feature/b"], StackParent("feature/a", .ghMergeBase))
        XCTAssertEqual(parsed["c"], StackParent("feature/b", .gitTown))
    }

    func testAncestryTakesTheFirstOtherBranchBelowTheTip() {
        let log = "c3\0C\nb2\0\nb1\0B, HEAD -> zz\na1\0A\n"
        XCTAssertEqual(StackAncestry.parent(of: "C", log: log, locals: ["A", "B", "C", "zz"]), "B")
        // Its own tip is passed over even when another branch shares it.
        XCTAssertEqual(StackAncestry.parent(of: "B", log: "b1\0B, D\na1\0A\n", locals: ["A", "B", "D"]), "A")
        XCTAssertNil(StackAncestry.parent(of: "A", log: "a1\0A\n", locals: ["A"]))
    }

    func testParentsByPullRequestThenConfigThenAncestry() {
        let parents = BranchStacks.parents(
            locals: ["main", "a", "b", "c", "d"], trunk: "main",
            pullRequests: ["b": pr(2, "b", base: "a"), "d": pr(4, "d", base: "x", state: .closed)],
            config: ["b": StackParent("main", .ghMergeBase), "c": StackParent("b", .gitTown)],
            ancestry: ["a": "main", "d": "c"])
        XCTAssertNil(parents["main"])
        XCTAssertEqual(parents["b"], StackParent("a", .pullRequest))
        XCTAssertEqual(parents["c"], StackParent("b", .gitTown))
        // A closed pull request says nothing: its history does.
        XCTAssertEqual(parents["d"], StackParent("c", .ancestry))
        XCTAssertEqual(parents["a"], StackParent("main", .ancestry))
    }

    func testStacksAreIndentedChainsAndAMergedParentIsSteppedOver() {
        let pullRequests = ["a": pr(1, "a", base: "main", state: .merged), "b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")]
        let parents = BranchStacks.parents(
            locals: ["main", "a", "b", "c", "lone"], trunk: "main", pullRequests: pullRequests, config: [:], ancestry: ["lone": "main"])
        let stacks = BranchStacks.stacks(locals: ["main", "a", "b", "c", "lone"], trunk: "main", parents: parents, pullRequests: pullRequests, restack: ["b"])
        XCTAssertEqual(stacks.count, 1, "a lone branch on main is no stack")
        let stack = stacks[0]
        XCTAssertEqual(stack.rows.map(\.branch), ["b", "c"])
        XCTAssertEqual(stack.rows.map(\.depth), [0, 1])
        XCTAssertEqual(stack.rows[0].onto, "main")
        XCTAssertTrue(stack.rows[0].parentMerged)
        XCTAssertEqual(stack.rows[0].retarget, "main", "b's pull request still goes into a, which merged")
        XCTAssertNil(stack.rows[1].retarget)
        XCTAssertTrue(stack.needsRestack)
        XCTAssertEqual(
            BranchStacks.restackCandidates(stacks).map { "\($0.branch)>\($0.onto)" }, ["b>main", "c>b"],
            "a bottom branch is asked about main only when its parent merged")
        let offers = StackRetarget.offers(stacks)
        XCTAssertEqual(offers, [StackRetarget.Offer(number: 2, branch: "b", from: "a", to: "main")])
        XCTAssertEqual(offers[0].arguments, ["pr", "edit", "2", "--base", "main"])
    }

    func testACycleInConfigEnds() {
        let parents = ["a": StackParent("b", .gitTown), "b": StackParent("a", .gitTown)]
        let stacks = BranchStacks.stacks(locals: ["main", "a", "b"], trunk: "main", parents: parents, pullRequests: [:], restack: [])
        XCTAssertEqual(stacks.flatMap(\.branches).sorted(), ["a", "b"])
    }

    private func chain(restack: Set<String>) -> BranchStack {
        let parents = ["a": StackParent("main", .ancestry), "b": StackParent("a", .ancestry), "c": StackParent("b", .ancestry), "d": StackParent("a", .ancestry)]
        return BranchStacks.stacks(locals: ["main", "a", "b", "c", "d"], trunk: "main", parents: parents, pullRequests: [:], restack: restack)[0]
    }

    func testRestackPlanIsBottomUpAndTakesWhatStandsOnARewrittenBranch() {
        let stack = chain(restack: ["b"])
        XCTAssertEqual(stack.rows.map(\.branch), ["a", "b", "c", "d"])
        XCTAssertEqual(RestackPlan.branches(stack), ["b", "c"], "d stands on a, which isn't rewritten")
        let all = chain(restack: ["b", "d"])
        let steps = RestackPlan.steps(
            all, trunkRef: "refs/remotes/origin/main", tips: ["b": "B", "c": "C", "d": "D"], oldBases: ["b": "oa", "c": "ob", "d": "oa"])
        XCTAssertEqual(steps.map(\.branch), ["b", "c", "d"])
        XCTAssertEqual(steps.map(\.ontoRef), ["refs/heads/a", "refs/heads/b", "refs/heads/a"])
        XCTAssertEqual(steps[1].command, "git rebase --onto b ob c")
        // A branch whose base couldn't be read is left out, and what stands on it.
        XCTAssertEqual(RestackPlan.steps(all, trunkRef: "main", tips: ["b": "B", "c": "C", "d": "D"], oldBases: ["c": "ob", "d": "oa"]).map(\.branch), ["d"])
    }

    func testRefusals() {
        let steps = [RestackStep(branch: "b", onto: "a", ontoRef: "refs/heads/a", oldBase: "o", tip: "t")]
        XCTAssertEqual(RestackRefusal.check([], checkouts: []), [.nothingToDo])
        XCTAssertEqual(RestackRefusal.check(steps, checkouts: [RestackCheckout(branch: "b", path: "/w/b")]), [])
        XCTAssertEqual(RestackRefusal.check(steps, checkouts: [RestackCheckout(branch: "x", path: "/w/x", dirty: true)]), [], "only the rewritten branches' checkouts count")
        let refused = RestackRefusal.check(
            steps, checkouts: [RestackCheckout(branch: "b", path: "/w/b", dirty: true, inProgress: "Rebase", busy: ["Claude Code (tab “b”)"])])
        XCTAssertEqual(
            refused,
            [.inProgress(branch: "b", path: "/w/b", what: "Rebase"), .uncommitted(branch: "b", path: "/w/b"), .busy(branch: "b", path: "/w/b", what: ["Claude Code (tab “b”)"])])
        XCTAssertTrue(refused[1].sentence.contains("never stashes"))
        XCTAssertTrue(refused[2].sentence.contains("Claude Code"))
    }

    func testTheQuestionListsEveryBranchAndAPushedOneIsTyped() {
        let stack = chain(restack: ["b"])
        let steps = [
            RestackStep(branch: "b", onto: "a", ontoRef: "refs/heads/a", oldBase: "o", tip: "t"),
            RestackStep(branch: "c", onto: "b", ontoRef: "refs/heads/b", oldBase: "o", tip: "t"),
        ]
        let plain = RestackQuestion.make(stack: stack, steps: steps, pushed: [])
        XCTAssertNil(plain.typedName)
        XCTAssertTrue(plain.detail.contains("• b onto a") && plain.detail.contains("• c onto b"), plain.detail)
        let pushed = RestackQuestion.make(stack: stack, steps: steps, pushed: ["c"])
        XCTAssertEqual(pushed.typedName, "a")
        XCTAssertTrue(pushed.detail.contains("• c onto b — pushed") && pushed.detail.contains("--force-with-lease"), pushed.detail)
    }

    func testPushStackUsesALeaseForEveryPushedBranch() {
        let stack = chain(restack: [])
        func ref(_ name: String, upstream: String?) -> BranchRef {
            BranchRef(name: name, isRemote: false, sha: "x", upstream: upstream, ahead: 0, behind: 0, isGone: false, date: Date(), subject: "")
        }
        let plan = StackPush.plan(
            stack, branches: [ref("a", upstream: "origin/a"), ref("b", upstream: "origin/b-renamed"), ref("c", upstream: nil), ref("d", upstream: nil)],
            remotes: ["origin"], remote: "origin")
        XCTAssertEqual(plan.pushes.map(\.branch), ["a", "b", "c", "d"])
        XCTAssertEqual(plan.pushes[0].arguments, ["push", "--force-with-lease=a:refs/remotes/origin/a", "origin", "a:a"])
        XCTAssertEqual(plan.pushes[1].arguments, ["push", "--force-with-lease=b-renamed:refs/remotes/origin/b-renamed", "origin", "b:b-renamed"])
        XCTAssertFalse(plan.pushes[2].forced)
        XCTAssertEqual(plan.pushes[2].arguments, PushRemote.pushArguments(remote: "origin", branch: "c", setUpstream: true))
        XCTAssertTrue(plan.pushes.filter(\.forced).allSatisfy { $0.arguments.contains { $0.hasPrefix("--force-with-lease=") } })
        XCTAssertFalse(plan.pushes.flatMap(\.arguments).contains("--force"), "never a bare --force")
        let none = StackPush.plan(stack, branches: [], remotes: [], remote: nil)
        XCTAssertEqual(none.skipped, ["a", "b", "c", "d"])
        XCTAssertTrue(StackPush.detail(plan.pushes, skipped: ["z"]).contains("• a: git push --force-with-lease"))
    }

    func testAgentsTextSaysEachBranch() {
        var pullRequest = pr(7, "b", base: "a")
        pullRequest.reviewDecision = .approved
        let stack = BranchStack(
            trunk: "main",
            rows: [
                StackRow(branch: "a", parent: StackParent("main", .ancestry), onto: "main", depth: 0, pullRequest: nil, needsRestack: false, retarget: nil),
                StackRow(branch: "b", parent: StackParent("a", .pullRequest), onto: "a", depth: 1, pullRequest: pullRequest, needsRestack: true, retarget: nil),
            ])
        let text = StackText.text([stack], current: "b")
        XCTAssertTrue(text.contains("b (your checkout) ← a [its pull request's base] · #7"), text)
        XCTAssertTrue(text.contains("review approved") && text.contains("needs restack") && text.contains("only reads"), text)
        XCTAssertTrue(StackText.text([], current: nil).hasPrefix("No stacked branches"))
    }

    // MARK: Against real git

    private var base: URL!

    override func setUp() async throws {
        base = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-stack-\(UUID().uuidString)").resolvingSymlinksInPath()
        try FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        GitHub.executableOverride = nil
        try? FileManager.default.removeItem(at: base)
    }

    @discardableResult
    private func git(_ arguments: [String], in folder: URL) async throws -> String {
        try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false"] + arguments, in: folder)
    }

    private func write(_ folder: URL, _ name: String, _ text: String) {
        try? text.write(to: folder.appendingPathComponent(name), atomically: true, encoding: .utf8)
    }

    private func commit(_ folder: URL, _ name: String, _ text: String, _ message: String) async throws {
        write(folder, name, text)
        try await git(["add", "-A"], in: folder)
        try await git(["commit", "-q", "-m", message], in: folder)
    }

    private func sha(_ ref: String, in folder: URL) async -> String {
        ((try? await Git.run(["rev-parse", ref], in: folder)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// main ← a ← b ← c, each with a file of its own; a bare origin with main.
    private func makeStack() async throws -> URL {
        let remote = base.appendingPathComponent("origin.git")
        let repo = base.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git(["init", "-q", "--bare", "-b", "main", remote.path], in: base)
        try await git(["init", "-q", "-b", "main"], in: repo)
        // The restack's own rebases need an identity of the repository's.
        for (key, value) in [("user.email", "t@t"), ("user.name", "t"), ("commit.gpgsign", "false")] { try await git(["config", key, value], in: repo) }
        try await commit(repo, "base.txt", "one\ntwo\nthree\n", "base")
        try await git(["remote", "add", "origin", remote.path], in: repo)
        try await git(["push", "-q", "-u", "origin", "main"], in: repo)
        try await git(["remote", "set-head", "origin", "main"], in: repo)
        try await git(["checkout", "-q", "-b", "a"], in: repo)
        try await commit(repo, "a.txt", "a\n", "a1")
        try await git(["checkout", "-q", "-b", "b"], in: repo)
        try await commit(repo, "b.txt", "b\n", "b1")
        try await git(["checkout", "-q", "-b", "c"], in: repo)
        try await commit(repo, "c.txt", "c\n", "c1")
        try await git(["checkout", "-q", "main"], in: repo)
        return repo
    }

    private func branches(_ repo: URL) async -> [BranchRef] {
        Refs.parse(branches: (try? await Git.run(Refs.branchArguments(includeRemotes: false), in: repo)) ?? "")
    }

    private func isAncestor(_ a: String, _ b: String, in repo: URL) async -> Bool {
        await StackReader.isAncestor("refs/heads/\(a)", of: "refs/heads/\(b)", in: repo)
    }

    func testDerivesTheStackFromHistoryAndSeesTheBottomMove() async throws {
        let repo = try await makeStack()
        let reader = StackReader()
        var snapshot = await reader.read(branches: await branches(repo), pullRequests: [:], in: repo)
        XCTAssertEqual(snapshot.trunk, StackTrunk(name: "main", ref: "refs/remotes/origin/main"))
        XCTAssertEqual(snapshot.stacks.map(\.branches), [["a", "b", "c"]])
        XCTAssertEqual(snapshot.stacks.first?.rows.map(\.depth), [0, 1, 2])
        XCTAssertEqual(snapshot.parents["c"], StackParent("b", .ancestry))
        XCTAssertFalse(snapshot.stacks[0].needsRestack)

        // The bottom moves: b, built on its old tip, needs a restack; c doesn't — b didn't move.
        try await git(["checkout", "-q", "a"], in: repo)
        try await commit(repo, "a.txt", "a, amended\n", "a2")
        try await git(["checkout", "-q", "main"], in: repo)
        // Its history no longer finds a under b: a pull request's base places it.
        snapshot = await reader.read(branches: await branches(repo), pullRequests: ["b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")], in: repo)
        XCTAssertEqual(snapshot.stacks.map(\.branches), [["a", "b", "c"]])
        XCTAssertEqual(snapshot.stacks[0].rows.filter(\.needsRestack).map(\.branch), ["b"])
    }

    func testDerivesTheStackFromGitConfig() async throws {
        let repo = try await makeStack()
        // c rebuilt straight on main, its parent said by gh's key: history alone would put it on main.
        try await git(["checkout", "-q", "-B", "c", "main"], in: repo)
        try await commit(repo, "c.txt", "c\n", "c1")
        try await git(["checkout", "-q", "main"], in: repo)
        try await git(["config", "branch.c.gh-merge-base", "b"], in: repo)
        let snapshot = await StackReader().read(branches: await branches(repo), pullRequests: [:], in: repo)
        XCTAssertEqual(snapshot.parents["c"], StackParent("b", .ghMergeBase))
        XCTAssertEqual(snapshot.stacks.map(\.branches), [["a", "b", "c"]])
        XCTAssertEqual(snapshot.stacks[0].rows.filter(\.needsRestack).map(\.branch), ["c"])
    }

    private func plan(_ repo: URL, pullRequests: [String: PullRequestSummary]) async -> (StackSnapshot, [RestackStep]) {
        let snapshot = await StackReader().read(branches: await branches(repo), pullRequests: pullRequests, in: repo)
        guard let stack = snapshot.stacks.first, let trunk = snapshot.trunk else { return (snapshot, []) }
        var tips: [String: String] = [:]
        var oldBases: [String: String] = [:]
        for branch in RestackPlan.branches(stack) {
            tips[branch] = await sha("refs/heads/\(branch)", in: repo)
            let parent = stack.row(branch)!.parent.name
            oldBases[branch] = await StackReader.oldBase(of: branch, parent: parent, parentHead: pullRequests[parent]?.headOid, in: repo)
        }
        return (snapshot, RestackPlan.steps(stack, trunkRef: trunk.ref, tips: tips, oldBases: oldBases))
    }

    func testRestackMovesEveryBranchOntoItsParentIncludingOneCheckedOutInAWorktree() async throws {
        let repo = try await makeStack()
        let worktree = base.appendingPathComponent("wt-c")
        try await git(["worktree", "add", "-q", worktree.path, "c"], in: repo)
        try await git(["checkout", "-q", "a"], in: repo)
        try await git(["commit", "-q", "--amend", "-m", "a1, reworded"], in: repo)
        try await git(["checkout", "-q", "main"], in: repo)
        let pullRequests = ["b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")]
        let (_, steps) = await plan(repo, pullRequests: pullRequests)
        XCTAssertEqual(steps.map(\.branch), ["b", "c"])
        let before = await sha("refs/heads/a", in: repo)
        let outcome = await Restack.run(steps, repo: repo, worktrees: ["c": worktree], scratch: base)
        guard case .done(let moved) = outcome else { return XCTFail("\(outcome)") }
        XCTAssertEqual(Set(moved.keys), ["b", "c"])
        let onA = await isAncestor("a", "b", in: repo)
        let onB = await isAncestor("b", "c", in: repo)
        XCTAssertTrue(onA && onB)
        let after = await sha("refs/heads/a", in: repo)
        XCTAssertEqual(after, before, "the bottom isn't touched")
        // Each branch keeps only its own commit: nothing of the old a came along.
        let log = try await git(["log", "--format=%s", "main..c"], in: repo)
        XCTAssertEqual(log.split(separator: "\n"), ["c1", "b1", "a1, reworded"])
        // The checkout of c moved with it, its files there and clean.
        let head = await sha("HEAD", in: worktree)
        let c = await sha("refs/heads/c", in: repo)
        XCTAssertEqual(head, c)
        let status = try await git(["status", "--porcelain"], in: worktree)
        XCTAssertEqual(status, "")
        // No scratch worktree left behind.
        let listed = try await git(["worktree", "list", "--porcelain"], in: repo)
        XCTAssertEqual(Worktree.parse(porcelain: listed).count, 2, listed)
        // Nothing stashed, ever.
        let stashes = try await git(["stash", "list"], in: repo)
        XCTAssertEqual(stashes, "")
    }

    func testAConflictStopsNamingTheBranchAndMovesNothing() async throws {
        let repo = try await makeStack()
        // b changes base.txt's second line; a is then changed the same place.
        try await git(["checkout", "-q", "b"], in: repo)
        try await commit(repo, "base.txt", "one\nB\nthree\n", "b2")
        try await git(["checkout", "-q", "c"], in: repo)
        try await git(["rebase", "-q", "b"], in: repo)
        try await git(["checkout", "-q", "a"], in: repo)
        try await commit(repo, "base.txt", "one\nA\nthree\n", "a2")
        try await git(["checkout", "-q", "main"], in: repo)
        let pullRequests = ["b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")]
        let (_, steps) = await plan(repo, pullRequests: pullRequests)
        let tips = [await sha("refs/heads/b", in: repo), await sha("refs/heads/c", in: repo)]
        let outcome = await Restack.run(steps, repo: repo, worktrees: [:], scratch: base)
        guard case .conflict(let branch, let onto, let files, _) = outcome else { return XCTFail("\(outcome)") }
        XCTAssertEqual(branch, "b")
        XCTAssertEqual(onto, "a")
        XCTAssertEqual(files, ["base.txt"])
        XCTAssertTrue(outcome.title.contains("b"))
        XCTAssertTrue(outcome.detail.contains("nothing moved") && outcome.detail.contains("git rebase --onto a"), outcome.detail)
        let now = [await sha("refs/heads/b", in: repo), await sha("refs/heads/c", in: repo)]
        XCTAssertEqual(now, tips, "every branch where it was")
        let listed = try await git(["worktree", "list", "--porcelain"], in: repo)
        XCTAssertEqual(Worktree.parse(porcelain: listed).count, 1, listed)
        XCTAssertFalse(FileManager.default.fileExists(atPath: repo.appendingPathComponent(".git/rebase-merge").path))
    }

    func testABranchThatMovedMeanwhileIsNotOverwritten() async throws {
        let repo = try await makeStack()
        try await git(["checkout", "-q", "a"], in: repo)
        try await commit(repo, "a.txt", "a2\n", "a2")
        try await git(["checkout", "-q", "main"], in: repo)
        let (_, steps) = await plan(repo, pullRequests: ["b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")])
        // c moves after the plan was made.
        try await git(["checkout", "-q", "c"], in: repo)
        try await commit(repo, "c.txt", "c2\n", "c2")
        try await git(["checkout", "-q", "main"], in: repo)
        let b = await sha("refs/heads/b", in: repo)
        let c = await sha("refs/heads/c", in: repo)
        let outcome = await Restack.run(steps, repo: repo, worktrees: [:], scratch: base)
        guard case .failed(let branch, let message) = outcome else { return XCTFail("\(outcome)") }
        XCTAssertEqual(branch, "c")
        XCTAssertTrue(message.contains("moved"), message)
        let bNow = await sha("refs/heads/b", in: repo)
        let cNow = await sha("refs/heads/c", in: repo)
        XCTAssertEqual(bNow, b, "b, moved first, is put back")
        XCTAssertEqual(cNow, c)
    }

    func testAMergedParentRestacksOntoTheTrunkAndOffersARetarget() async throws {
        let repo = try await makeStack()
        let aTip = await sha("refs/heads/a", in: repo)
        // a is squash-merged on origin's main.
        try await git(["checkout", "-q", "main"], in: repo)
        try await git(["merge", "-q", "--squash", "a"], in: repo)
        try await git(["commit", "-q", "-m", "a (#1)"], in: repo)
        try await git(["push", "-q", "origin", "main"], in: repo)
        var merged = pr(1, "a", base: "main", state: .merged)
        merged.headOid = aTip
        let pullRequests = ["a": merged, "b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")]
        let (snapshot, steps) = await plan(repo, pullRequests: pullRequests)
        XCTAssertEqual(snapshot.stacks.map(\.branches), [["b", "c"]])
        XCTAssertEqual(snapshot.stacks[0].rows[0].onto, "main")
        XCTAssertTrue(snapshot.stacks[0].rows[0].needsRestack)
        XCTAssertEqual(StackRetarget.offers(snapshot.stacks).map(\.arguments), [["pr", "edit", "2", "--base", "main"]])
        XCTAssertEqual(steps.map(\.branch), ["b", "c"])
        let outcome = await Restack.run(steps, repo: repo, worktrees: [:], scratch: base)
        guard case .done = outcome else { return XCTFail("\(outcome)") }
        let log = try await git(["log", "--format=%s", "origin/main..b"], in: repo)
        XCTAssertEqual(log.split(separator: "\n"), ["b1"], "a's own commit isn't made again on main")
    }

    func testPushedBranchesAreFound() async throws {
        let repo = try await makeStack()
        try await git(["push", "-q", "-u", "origin", "b"], in: repo)
        try await git(["checkout", "-q", "a"], in: repo)
        try await commit(repo, "a.txt", "a2\n", "a2")
        try await git(["checkout", "-q", "main"], in: repo)
        let (_, steps) = await plan(repo, pullRequests: ["b": pr(2, "b", base: "a"), "c": pr(3, "c", base: "b")])
        let pushed = await Restack.pushed(steps, branches: await branches(repo), in: repo)
        XCTAssertEqual(pushed, ["b"])
    }

    func testRetargetRunsGhPrEditWithTheNewBase() async throws {
        let log = base.appendingPathComponent("gh.log")
        let gh = base.appendingPathComponent("gh")
        try "#!/bin/sh\necho \"$@\" >> '\(log.path)'\n".write(to: gh, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        let offer = StackRetarget.Offer(number: 12, branch: "b", from: "a", to: "main")
        XCTAssertTrue(offer.detail.contains("gh pr edit 12 --base main"))
        _ = try await GitHub.run(offer.arguments, in: base)
        XCTAssertEqual(try String(contentsOf: log, encoding: .utf8), "pr edit 12 --base main\n")
    }

    func testCreatePullRequestDefaultsToTheParent() async throws {
        let repo = try await makeStack()
        let trunk = await StackTrunk.read(in: repo)
        XCTAssertEqual(trunk?.name, "main")
        let parent = await StackReader.parent(of: "c", trunk: trunk!, in: repo)
        XCTAssertEqual(parent, StackParent("b", .ancestry))
        let none = await StackReader.parent(of: "a", trunk: trunk!, in: repo)
        XCTAssertNil(none, "a branch on the trunk keeps the default base")
    }

    func testAgentsToolSaysTheStackFromAFakeGhsList() async throws {
        let repo = try await makeStack()
        let gh = base.appendingPathComponent("gh-list")
        let list = #"[{"number": 12, "title": "b", "headRefName": "b", "baseRefName": "a", "state": "OPEN", "isDraft": false, "isCrossRepository": false}]"#
        try "#!/bin/sh\ncase \"$1 $2\" in 'pr list') echo '\(list)' ;; *) exit 1 ;; esac\n".write(to: gh, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        let found = await GitMCP.repository(of: repo)
        let repository = try XCTUnwrap(found)
        let text = await GitMCP.stacks(GitMCP.Scene(checkout: repo, worktrees: WorktreeModel(), pullRequest: nil), repo: repository)
        XCTAssertTrue(text.contains("Stack on main (bottom a)"), text)
        XCTAssertTrue(text.contains("b ← a [its pull request's base] · #12"), text)
        XCTAssertTrue(text.contains("c ← b [the nearest branch below it in its history] · no pull request"), text)
        XCTAssertTrue(GitMCP.handles("git_stack"))
        XCTAssertTrue(MCPToolAnnotations.hints(for: "git_stack").readOnly)
    }
}
