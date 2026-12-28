import XCTest

@testable import Overterm
@testable import OvertermCore

/// Stacked branches and what stands beside them, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): each branch's parent, the
/// stacks, a restack's plan, refusals, question and outcome, Push Stack,
/// the retarget offers, what an agent's `git_stack` says; which remote a
/// push goes to, which worktrees are merged, and the options git takes in
/// a container's worktree. Every branch, path and login here is made up.
final class GitStackAnswerTests: XCTestCase {
    static let pullRequests = #"""
        [{"number":10,"title":"Base","headRefName":"feat/base","headRefOid":"b1","state":"MERGED","baseRefName":"main","isCrossRepository":false},
         {"number":11,"title":"Middle","headRefName":"feat/mid","headRefOid":"m1","state":"OPEN","baseRefName":"feat/base","isCrossRepository":false,
          "reviewDecision":"APPROVED","statusCheckRollup":[{"name":"CI","conclusion":"FAILURE"}]},
         {"number":12,"title":"Top","headRefName":"feat/top","headRefOid":"t1","state":"DRAFT","isDraft":true,"baseRefName":"feat/mid","isCrossRepository":false},
         {"number":13,"title":"Fork","headRefName":"fork/x","state":"OPEN","isCrossRepository":true},
         {"number":14,"title":"Closed","headRefName":"old/closed","state":"CLOSED","baseRefName":"feat/top","isCrossRepository":false},
         {"number":15,"title":"Alone","headRefName":"solo","state":"OPEN","baseRefName":"main","isCrossRepository":false,"statusCheckRollup":[{"name":"CI","status":"IN_PROGRESS"}]}]
        """#

    static let config =
        "branch.cfg/child.gh-merge-base cfg/parent\ngit-town-branch.cfg/child.parent other\ngit-town-branch.town/a.parent cfg/parent\n"
        + "branch.self.gh-merge-base self\nbranch..gh-merge-base x\nbad line\ngit-town-branch.empty.parent \n"

    static let locals = ["main", "feat/base", "feat/mid", "feat/top", "fork/x", "old/closed", "solo", "cfg/parent", "cfg/child", "town/a", "self", "hist/a", "hist/b", "loop/a", "loop/b"]

    func prs() -> [String: PullRequestSummary] {
        PullRequestSummary.byBranch((try? PullRequestSummary.parseList(Data(Self.pullRequests.utf8))) ?? [])
    }

    static func json(_ stack: BranchStack) -> [String: Any] {
        [
            "trunk": stack.trunk, "bottom": stack.bottom, "needsRestack": stack.needsRestack,
            "rows": stack.rows.map { row in
                [
                    "branch": row.branch, "parent": row.parent.name, "source": row.parent.source.rawValue, "onto": row.onto, "depth": row.depth,
                    "pullRequest": row.pullRequest?.number ?? NSNull(), "needsRestack": row.needsRestack, "retarget": row.retarget ?? NSNull(),
                    "parentMerged": row.parentMerged,
                ] as [String: Any]
            },
        ]
    }

    func testParents() {
        SharedAnswers.check(
            "github", "stack-config",
            [Self.config, "", "branch.a.gh-merge-base  spaced  \n"].map { output in
                SharedAnswers.Case(
                    ["output": output], StackConfig.parse(output).mapValues { ["name": $0.name, "source": $0.source.rawValue, "said": $0.source.said] })
            })
        let logs: [(String, String, [String])] = [
            ("hist/b", "tipb\0HEAD -> hist/b\nmid\0\nbelow\0hist/a, other, zeta\nlower\0main\n", ["hist/a", "hist/b", "zeta"]),
            ("hist/b", "tipb\0hist/b, hist/a\n", ["hist/a", "hist/b"]),
            ("x", "", ["x"]),
            ("x", "only\0\n2\0HEAD\n3\0HEAD -> y\n", ["x", "y"]),
            ("x", "a\0\nb\0notlocal\n", ["x"]),
        ]
        SharedAnswers.check(
            "github", "stack-ancestry",
            logs.map { branch, log, locals in
                SharedAnswers.Case(
                    ["branch": branch, "log": log, "locals": locals],
                    [
                        "parent": StackAncestry.parent(of: branch, log: log, locals: Set(locals)) ?? NSNull(),
                        "arguments": StackAncestry.arguments(branch: branch, trunkRef: "refs/remotes/origin/main"),
                    ] as [String: Any])
            })
        let ancestry = ["hist/b": "hist/a", "hist/a": "main", "loop/a": "loop/b", "loop/b": "loop/a", "self": "self"]
        let parents = BranchStacks.parents(
            locals: Self.locals, trunk: "main", pullRequests: prs(), config: StackConfig.parse(Self.config), ancestry: ancestry)
        SharedAnswers.check(
            "github", "stack-parents",
            [
                SharedAnswers.Case(
                    ["locals": Self.locals, "pullRequests": Self.pullRequests, "config": Self.config, "ancestry": ancestry],
                    parents.mapValues { ["name": $0.name, "source": $0.source.rawValue] })
            ])
        var cases: [SharedAnswers.Case] = []
        for restack in [[String](), ["feat/top", "hist/b"], ["feat/mid"]] {
            let stacks = BranchStacks.stacks(locals: Self.locals, trunk: "main", parents: parents, pullRequests: prs(), restack: Set(restack))
            cases.append(
                SharedAnswers.Case(
                    ["restack": restack],
                    [
                        "stacks": stacks.map(Self.json),
                        "candidates": BranchStacks.restackCandidates(stacks).map { [$0.branch, $0.onto] },
                        "onto": Self.locals.map { BranchStacks.onto($0, parents: parents, trunk: "main", pullRequests: prs()) },
                        "text": StackText.text(stacks, current: "feat/mid"),
                        "offers": StackRetarget.offers(stacks).map { offer in
                            ["arguments": offer.arguments, "title": offer.title, "detail": offer.detail] as [String: Any]
                        },
                    ]))
        }
        SharedAnswers.check("github", "stacks", cases)
        SharedAnswers.check(
            "github", "stack-text-empty", [SharedAnswers.Case(["current": NSNull()], StackText.text([], current: nil))])
    }

    func testRestack() {
        let parents = BranchStacks.parents(
            locals: Self.locals, trunk: "main", pullRequests: prs(), config: StackConfig.parse(Self.config),
            ancestry: ["hist/b": "hist/a", "hist/a": "main"])
        let stacks = BranchStacks.stacks(locals: Self.locals, trunk: "main", parents: parents, pullRequests: prs(), restack: ["feat/mid", "hist/b"])
        let tips = ["feat/mid": "mmmm", "feat/top": "tttt", "hist/b": "bbbb", "cfg/child": "cccc"]
        let oldBases = ["feat/mid": "0123456789abcdef0123", "feat/top": "mmmm0", "hist/b": "aaaa"]
        var cases: [SharedAnswers.Case] = []
        for stack in stacks {
            let steps = RestackPlan.steps(stack, trunkRef: "refs/remotes/origin/main", tips: tips, oldBases: oldBases)
            let checkouts = [
                RestackCheckout(branch: "feat/top", path: "/repo/acme/top", dirty: true, inProgress: "Rebase", busy: ["Claude Code"]),
                RestackCheckout(branch: "feat/mid", path: "/repo/acme/mid", busy: ["Claude Code", "make test"]), RestackCheckout(branch: "hist/b", path: "/repo/b"),
            ]
            let question = RestackQuestion.make(stack: stack, steps: steps, pushed: steps.prefix(1).map(\.branch), note: "A note.")
            let quiet = RestackQuestion.make(stack: stack, steps: steps, pushed: [])
            cases.append(
                SharedAnswers.Case(
                    ["bottom": stack.bottom],
                    [
                        "branches": RestackPlan.branches(stack),
                        "steps": steps.map { ["branch": $0.branch, "onto": $0.onto, "ontoRef": $0.ontoRef, "oldBase": $0.oldBase, "tip": $0.tip, "command": $0.command] },
                        "refusals": RestackRefusal.check(steps, checkouts: checkouts).map(\.sentence),
                        "question": [question.title, question.detail, question.typedName ?? ""], "quiet": [quiet.title, quiet.detail, quiet.typedName ?? ""],
                    ] as [String: Any]))
        }
        SharedAnswers.check("github", "restack-plan", cases)
        SharedAnswers.check(
            "github", "restack-refusal-none", [SharedAnswers.Case(["steps": [String]()], RestackRefusal.check([], checkouts: []).map(\.sentence))])
        let step = RestackStep(branch: "feat/top", onto: "feat/mid", ontoRef: "refs/heads/feat/mid", oldBase: "abcdef0123456789", tip: "t")
        let outcomes: [(String, RestackOutcome)] = [
            ("one", .done(["feat/top": "x"])), ("two", .done(["feat/top": "x", "feat/mid": "y"])),
            ("conflict", .conflict(branch: "feat/top", onto: "feat/mid", files: (1...14).map { "f\($0).swift" }, steps: [step, step])),
            ("conflict-few", .conflict(branch: "feat/top", onto: "feat/mid", files: ["a.swift"], steps: [step])),
            ("failed", .failed(branch: "feat/top", message: "fatal: bad")), ("failed-unnamed", .failed(branch: nil, message: "No scratch.")),
        ]
        SharedAnswers.check(
            "github", "restack-outcome",
            outcomes.map { name, outcome in SharedAnswers.Case(["case": name], ["title": outcome.title, "detail": outcome.detail]) })
    }

    static let branchOutput =
        "refs/heads/feat/base\0b\0origin/feat/base\0[gone]\01700000000\0B\n" + "refs/heads/feat/mid\0m\0origin/feat/mid\0\01700000000\0M\n"
        + "refs/heads/feat/top\0t\0fork/feat/top-renamed\0[ahead 1]\01700000000\0T\n" + "refs/heads/hist/a\0a\0\0\01700000000\0A\n"
        + "refs/heads/hist/b\0bb\0nowhere/hist/b\0\01700000000\0B\n"

    func testPushStack() {
        let parents = BranchStacks.parents(
            locals: Self.locals, trunk: "main", pullRequests: prs(), config: [:], ancestry: ["hist/b": "hist/a", "hist/a": "main", "feat/base": "main"])
        let stacks = BranchStacks.stacks(locals: Self.locals, trunk: "main", parents: parents, pullRequests: [:], restack: [])
        let branches = Refs.parse(branches: Self.branchOutput)
        var cases: [SharedAnswers.Case] = []
        for stack in stacks {
            for remote in ["origin", nil] as [String?] {
                let plan = StackPush.plan(stack, branches: branches, remotes: ["origin", "fork"], remote: remote)
                cases.append(
                    SharedAnswers.Case(
                        ["bottom": stack.bottom, "remote": remote ?? NSNull()] as [String: Any],
                        [
                            "pushes": plan.pushes.map { ["branch": $0.branch, "arguments": $0.arguments, "forced": $0.forced] as [String: Any] },
                            "skipped": plan.skipped, "detail": StackPush.detail(plan.pushes, skipped: plan.skipped),
                        ]))
            }
        }
        SharedAnswers.check("github", "stack-push", cases)
    }

    func testPushRemote() {
        let outputs = [
            "remote.pushdefault\nfork\0branch.Feat/X.pushRemote\nupstream\0branch.Feat/X.remote\norigin\0Branch.main.Remote\norigin\0",
            "remote.pushDefault\ngone\0", "", "weird\0\nvalue\0novalue\0",
        ]
        SharedAnswers.check(
            "git", "push-remote-config", outputs.map { SharedAnswers.Case(["output": $0], PushRemote.parse(config: $0)) })
        SharedAnswers.check(
            "git", "push-remote-remotes", ["origin\nupstream\n", "  fork \n\n", ""].map { SharedAnswers.Case(["output": $0], PushRemote.parse(remotes: $0)) })
        func said(_ choice: PushRemote.Choice) -> Any {
            switch choice {
            case .remote(let name): ["remote": name]
            case .ask(let names, let suggested): ["ask": names, "suggested": suggested ?? NSNull()] as [String: Any]
            case .none: "none"
            }
        }
        let config = PushRemote.parse(config: outputs[0])
        let cases: [(Any, [String], [String: String])] = [
            ("Feat/X", ["origin", "upstream", "fork"], config), ("main", ["origin", "upstream", "fork"], config), (NSNull(), ["origin", "fork"], config),
            ("other", ["origin", "upstream"], [:]), ("other", ["upstream", "fork"], [:]), ("other", ["solo"], [:]), ("other", [], config),
            (NSNull(), ["origin", "upstream"], ["remote.pushdefault": "gone"]),
        ]
        SharedAnswers.check(
            "git", "push-remote-choose",
            cases.map { branch, remotes, config in
                SharedAnswers.Case(
                    ["branch": branch, "remotes": remotes, "config": config], said(PushRemote.choose(branch: branch as? String, remotes: remotes, config: config)))
            })
        SharedAnswers.check(
            "git", "push-remote-arguments",
            [("origin", "feat/a", true), ("fork", "x", false)].map {
                SharedAnswers.Case(["remote": $0, "branch": $1, "setUpstream": $2], PushRemote.pushArguments(remote: $0, branch: $1, setUpstream: $2))
            } + [SharedAnswers.Case(["remote": "", "branch": "", "setUpstream": "constants"], [PushRemote.remotesArguments, PushRemote.configArguments])])
    }

    func testMergedWorktrees() {
        let refs = "feat/gone\0origin/feat/gone\0[gone]\nfeat/merged\0origin/feat/merged\0\nfeat/local\0\0\nmain\0origin/main\0\nfeat/gone-unpushed\0origin/x\0[gone]\n\0x\0y\n"
        let branches = MergedWorktrees.parse(refs: refs)
        SharedAnswers.check(
            "github", "merged-refs",
            [
                SharedAnswers.Case(
                    ["output": refs],
                    branches.map { ["name": $0.name, "hasUpstream": $0.hasUpstream, "upstreamGone": $0.upstreamGone] as [String: Any] })
            ])
        func said(_ reasons: [String: MergedWorktrees.Reason]) -> [String: String] {
            reasons.mapValues {
                switch $0 {
                case .upstreamGone: "upstreamGone"
                case .mergedInto(let base): "mergedInto \(base)"
                case .pullRequestMerged(let number): "pullRequestMerged \(number)"
                }
            }
        }
        SharedAnswers.check(
            "github", "merged-worktrees",
            [
                SharedAnswers.Case(
                    ["output": refs, "reachable": ["feat/merged", "feat/local", "main"], "pushed": ["feat/gone", "feat/merged"], "protected": ["main"]],
                    said(
                        MergedWorktrees.merged(
                            branches: branches, reachable: ["feat/merged", "feat/local", "main"], pushed: ["feat/gone", "feat/merged"], base: "origin/main",
                            protected: ["main"])))
            ])
        let list = PullRequestSummary.byBranch((try? PullRequestSummary.parseList(Data(Self.pullRequests.utf8))) ?? [])
        SharedAnswers.check(
            "github", "merged-by-pull-request",
            [
                SharedAnswers.Case(
                    ["pullRequests": Self.pullRequests, "branches": ["feat/base", "feat/mid", "reused"], "tips": ["feat/base": "b1", "feat/mid": "m1"]],
                    said(MergedWorktrees.mergedByPullRequest(list, branches: ["feat/base", "feat/mid", "reused"], tips: ["feat/base": "b1", "feat/mid": "m1"]))),
                SharedAnswers.Case(
                    ["pullRequests": Self.pullRequests, "branches": ["feat/base"], "tips": ["feat/base": "new"]],
                    said(MergedWorktrees.mergedByPullRequest(list, branches: ["feat/base"], tips: ["feat/base": "new"]))),
            ])
    }

    func testContainerWorktrees() {
        let worktrees: Set<String> = ["/r/wt-a", "/r/wt-b/", "/"]
        SharedAnswers.check(
            "git", "container-worktrees",
            ["/r/wt-a", "/r/wt-a/", "/r/wt-a/src", "/r/wt-ab", "/r/wt-b", "/r/wt-b/x", "/elsewhere", "", "/r"].map { directory in
                SharedAnswers.Case(
                    ["directory": directory, "worktrees": worktrees.sorted()],
                    [
                        "covers": ContainerWorktrees.covers(directory, worktrees), "options": ContainerWorktrees.options(for: directory, among: worktrees),
                        "coversWithoutRoot": ContainerWorktrees.covers(directory, ["/r/wt-a", "/r/wt-b/"]),
                    ])
            })
    }
}
