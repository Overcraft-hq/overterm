import XCTest

@testable import OvertermCore

/// More of what Overterm reads and says of git, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): a diff cut into hunks and picked
/// lines made a patch, a worktree's distance and age, a git failure said
/// plainly with its next steps, the branch tree's rows, what a git row says
/// to a screen reader, and what the `git_`/`pr_` tools tell an agent. Every
/// path, branch and login here is made up.
final class GitPiecesAnswerTests: XCTestCase {
    static let mixed = """
        diff --git a/f.txt b/f.txt
        index 1111111..2222222 100644
        --- a/f.txt
        +++ b/f.txt
        @@ -1,5 +1,5 @@ top
         a
        -b
        +B
         c
        -d
        +D
         e

        """

    static let created = "diff --git a/n.txt b/n.txt\nnew file mode 100644\nindex 0000000..3333333\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,3 @@\n+one\n+two\n+three\n"
    static let deleted = "diff --git a/o.txt b/o.txt\ndeleted file mode 100644\nindex 3333333..0000000\n--- a/o.txt\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-one\n-two\n"
    static let noNewline = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n+d\n\\ No newline at end of file\n"
    static let crlf = "diff --git a/w.txt b/w.txt\nindex 1..2 100644\n--- a/w.txt\n+++ b/w.txt\n@@ -1,2 +1,2 @@\n a\r\n-b\r\n+c\r\n"
    static let two = "diff --git a/g b/g\nindex 1..2 100644\n--- a/g\n+++ b/g\n@@ -1 +1 @@\n-x\n+y\n@@ -10,2 +10,3 @@ fn\n p\n+q\n r"
    static let quoted = "diff --git \"a/sp ace\" \"b/sp ace\"\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ \"b/sp ace\"\n@@ -0,0 +1 @@\n+x\n"

    func testDiffPatch() {
        let diffs = [
            Self.mixed, Self.created, Self.deleted, Self.noNewline, Self.crlf, Self.two, Self.quoted,
            "diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n",
            "diff --git a/old b/new\nsimilarity index 100%\nrename from old\nrename to new\n", "", "@@ -1 +1 @@\n-a\n+b\n",
        ]
        SharedAnswers.check(
            "git", "diff-patch",
            diffs.map { diff in
                let (header, hunks) = DiffPatch.split(diff)
                return SharedAnswers.Case(["diff": diff], ["header": header, "hunks": hunks, "patches": DiffPatch.patches(diff)])
            })
        let one = { (diff: String) in DiffPatch.patches(diff).first ?? diff }
        let cases: [(String, [Int], String)] = [
            (Self.mixed, [1, 2], "forward"), (Self.mixed, [1, 2], "reverse"), (Self.mixed, [4], "forward"), (Self.mixed, [5], "reverse"),
            (Self.mixed, [0, 3], "forward"), (Self.mixed, [], "forward"), (Self.created, [0], "forward"), (Self.created, [0, 1, 2], "forward"),
            (Self.created, [1], "reverse"), (Self.deleted, [0], "reverse"), (Self.deleted, [1], "forward"), (Self.noNewline, [1], "forward"),
            (Self.noNewline, [3], "forward"), (Self.noNewline, [1, 3, 4], "reverse"), (Self.noNewline, [4], "reverse"), (Self.crlf, [2], "forward"),
            (Self.crlf, [1], "reverse"), (Self.two, [0], "forward"), (one(Self.two), [0], "forward"), (Self.quoted, [0], "reverse"),
            ("--- a/f\n+++ b/f\n@@ broken @@\n-a\n", [0], "forward"),
        ]
        SharedAnswers.check(
            "git", "diff-patch-subset",
            cases.map { patch, selected, direction in
                let answer: Any
                do {
                    answer = ["patch": try DiffPatch.subset(patch: patch, selected: Set(selected), direction: direction == "forward" ? .forward : .reverse)]
                } catch let error as DiffPatch.SubsetError {
                    answer = ["error": error.message]
                } catch {
                    answer = ["error": "\(error)"]
                }
                return SharedAnswers.Case(["patch": patch, "selected": selected, "direction": direction], answer)
            })
    }

    func testWorktreeStatus() {
        SharedAnswers.check(
            "git", "worktree-left-right",
            ["3\t5\n", "0 0", "1", "a\tb", "", "1\t2\t3", "+2\t-1"].map {
                SharedAnswers.Case(["output": $0], WorktreeStatus.parseLeftRight($0).map { [$0.behind, $0.ahead] } ?? NSNull())
            })
        SharedAnswers.check(
            "git", "worktree-shortstat",
            [
                " 3 files changed, 10 insertions(+), 2 deletions(-)\n", " 1 file changed, 1 insertion(+)", " 2 files changed, 5 deletions(-)", "", "garbage, x y",
            ].map { output in
                let stat = WorktreeStatus.parseShortstat(output)
                return SharedAnswers.Case(["output": output], [stat.files, stat.insertions, stat.deletions])
            })
        SharedAnswers.check(
            "git", "worktree-commit-time",
            ["1700000000\n", " 1700000000.9 ", "soon", ""].map {
                SharedAnswers.Case(["output": $0], WorktreeStatus.parseCommitTime($0).map { Int($0.timeIntervalSince1970) } ?? NSNull())
            })
        let now = 1_700_000_000
        let statuses: [(Any, Any, Int, Int, Int, Any, Any)] = [
            (3, 5, 2, 12, 4, now - 7_200, "origin/main"), (0, 0, 0, 0, 0, now - 30, "origin/main"), (0, 0, 0, 0, 0, NSNull(), NSNull()),
            (NSNull(), NSNull(), 1, 1, 0, now - 20 * 86_400, NSNull()), (2, 0, 0, 0, 0, now - 3 * 86_400, "main"), (0, 4, 0, 0, 0, now - 900, "upstream/dev"),
            (1, 1, 0, 0, 0, NSNull(), NSNull()),
        ]
        SharedAnswers.check(
            "git", "worktree-status",
            statuses.map { ahead, behind, files, insertions, deletions, last, base in
                let status = WorktreeStatus(
                    ahead: ahead as? Int, behind: behind as? Int, files: files, insertions: insertions, deletions: deletions,
                    lastCommit: (last as? Int).map { Date(timeIntervalSince1970: TimeInterval($0)) }, base: base as? String)
                let at = Date(timeIntervalSince1970: TimeInterval(now))
                return SharedAnswers.Case(
                    [
                        "ahead": ahead, "behind": behind, "files": files, "insertions": insertions, "deletions": deletions, "lastCommit": last,
                        "base": base,
                    ] as [String: Any],
                    ["summary": status.summary(now: at), "help": status.help(now: at), "isDirty": status.isDirty])
            })
        SharedAnswers.check(
            "git", "worktree-age",
            [0, 59, 60, 3_599, 3_600, 86_399, 86_400, 13 * 86_400, 14 * 86_400, 100 * 86_400, -10].map { seconds in
                SharedAnswers.Case(
                    ["seconds": seconds],
                    WorktreeStatus.age(
                        of: Date(timeIntervalSince1970: TimeInterval(now - seconds)), now: Date(timeIntervalSince1970: TimeInterval(now))))
            })
        let attention: [WorktreeAttention] = [.none, .changesRequested, .agentWaiting, .none, .checksFailed, .agentWaiting]
        SharedAnswers.check(
            "git", "worktree-attention",
            [
                SharedAnswers.Case(
                    ["attention": attention.map(\.rawValue)],
                    [
                        "ordered": WorktreeAttention.ordered(Array(attention.indices)) { attention[$0] },
                        "said": attention.map { $0.said ?? NSNull() as Any },
                    ])
            ])
    }

    func testFailure() {
        let errors = [
            "To github.com:acme/shop.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs\nhint: Updates were rejected because the remote contains work",
            " ! [rejected]        feat -> feat (stale info)\nerror: failed to push some refs",
            "hint: You have divergent branches and need to specify how to reconcile divergent branches.\nfatal: Need to specify how to reconcile divergent branches.",
            "fatal: The current branch feat has no upstream branch.",
            "There is no tracking information for the current branch.",
            "remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/acme/shop.git/'",
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            "Host key verification failed.\nfatal: Could not read from remote repository.",
            "Enter passphrase for key '/home/x/.ssh/id_ed25519':\nfatal: Could not read from remote repository.",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "remote: error: GH013: Repository rule violations\n ! [remote rejected] main -> main (pre-receive hook declined)",
            "husky - pre-commit hook exited with code 1 (error)",
            "error: Your local changes to the following files would be overwritten by merge:\n\tsrc/a.swift\nPlease commit your changes or stash them before you merge.",
            "fatal: something else entirely",
            "",
            "HOOK DECLINED by Update Hook",
        ]
        func name(_ failure: GitFailure) -> String {
            switch failure {
            case .remoteAhead: "remoteAhead"
            case .leaseStale: "leaseStale"
            case .diverged: "diverged"
            case .noUpstream: "noUpstream"
            case .authentication: "authentication"
            case .needsTerminal(let prompt): "needsTerminal.\(prompt)"
            case .hook(let hook): "hook.\(hook)"
            case .localChanges: "localChanges"
            case .other: "other"
            }
        }
        func titles(_ steps: [GitFailure.Next]) -> [String] { steps.map(\.title) }
        SharedAnswers.check(
            "git", "failure",
            errors.map { stderr in
                let failure = GitFailure.read(stderr)
                return SharedAnswers.Case(
                    ["stderr": stderr],
                    [
                        "failure": name(failure), "sentence": failure.sentence(branch: "feat/a"), "sentenceDetached": failure.sentence(branch: nil),
                        "pushing": titles(failure.next(pushing: true, branch: "feat/a", isDefault: false)),
                        "pushingDefault": titles(failure.next(pushing: true, branch: "main", isDefault: true)),
                        "pulling": titles(failure.next(pushing: false, branch: "feat/a", isDefault: false)),
                        "detached": titles(failure.next(pushing: true, branch: nil, isDefault: false)),
                        "network": titles(failure.next(pushing: true, branch: "feat/a", isDefault: false, network: true)),
                        "excerpt": GitFailure.excerpt(stderr),
                    ])
            })
        let long = (1...12).map { "line \($0) " + String(repeating: "x", count: 100) }.joined(separator: "\n")
        SharedAnswers.check(
            "git", "failure-excerpt",
            [(long, 8, 900), (long, 3, 50), ("a\n\n\nb\n", 8, 900), ("çok ünïcode ✓", 8, 5)].map { text, lines, characters in
                SharedAnswers.Case(["text": text, "lines": lines, "characters": characters], GitFailure.excerpt(text, lines: lines, characters: characters))
            })
        SharedAnswers.check(
            "git", "failure-terminal-line",
            [
                ["push", "origin", "feat/a"], ["commit", "-m", "it's done"], ["push", "a b", "çay"], ["x\ty", "a\u{1b}b"], [""],
                ["--force-with-lease=main:refs/remotes/origin/main", "user@host:%x+y,z"],
            ].map { SharedAnswers.Case(["arguments": $0], GitFailure.terminalLine($0)) })
        SharedAnswers.check(
            "git", "failure-default",
            [("main", NSNull()), ("develop", NSNull()), ("feat", NSNull()), ("trunk", "origin/trunk"), ("main", "origin/trunk"), ("origin/trunk", "origin/trunk")]
                .map { (branch: String, defaultBranch: Any) in
                    SharedAnswers.Case(
                        ["branch": branch, "defaultBranch": defaultBranch], GitFailure.isDefault(branch, defaultBranch: defaultBranch as? String))
                } + [SharedAnswers.Case(["branch": NSNull(), "defaultBranch": "main"], GitFailure.isDefault(nil, defaultBranch: "main"))])
        SharedAnswers.check(
            "git", "failure-force-push",
            [("origin", "feat/a", "feat/a"), ("fork", "local", "remote-name")].map {
                SharedAnswers.Case(["remote": $0, "branch": $1, "target": $2], GitFailure.forcePushArguments(remote: $0, branch: $1, target: $2))
            })
    }

    static let branchOutput =
        "refs/heads/main\0aaaa\0refs/remotes/origin/main\0\01700000000\0Main\n"
        + "refs/heads/feat/pay/fix\0bbbb\0\0\01700000000\0Fix\n" + "refs/heads/feat/pay/add\0cccc\0refs/remotes/origin/feat/pay/add\0[gone]\01700000000\0Add\n"
        + "refs/heads/feat/login\0dddd\0refs/remotes/origin/feat/login\0[ahead 2, behind 1]\01700000000\0Login\n"
        + "refs/heads/file10\0eeee\0\0\01700000000\0Ten\n" + "refs/heads/file2\0ffff\0\0\01700000000\0Two\n"
        + "refs/remotes/origin/main\0aaaa\0\0\01700000000\0Main\n" + "refs/remotes/origin/HEAD\0aaaa\0\0\01700000000\0Head\n"
        + "refs/remotes/origin/feat/remote-only\0gggg\0\0\01700000000\0Remote\n"

    func testBranchTree() {
        let branches = Refs.parse(branches: Self.branchOutput)
        let expansions: [[String]] = [[], ["feat"], ["feat", "feat/pay", "origin"], ["origin", "origin/feat"]]
        func node(_ node: BranchNode) -> [String: Any] {
            [
                "id": node.id, "name": node.name, "depth": node.depth, "count": node.count, "branch": node.branch?.name ?? NSNull(),
                "speech": GitRowSpeech.branch(node, isCurrent: node.branch?.name == "main", isOpen: false),
                "speechOpen": GitRowSpeech.branch(node, isCurrent: false, isOpen: true),
            ]
        }
        SharedAnswers.check(
            "git", "branch-tree",
            expansions.map { expanded in
                SharedAnswers.Case(
                    ["output": Self.branchOutput, "expanded": expanded], BranchTree.rows(branches, expanded: Set(expanded)).map(node))
            })
        SharedAnswers.check(
            "git", "branch-tree-matching",
            ["", "pay fix", "FEAT", "origin main", "nothing", "  "].map { query in
                let matching = BranchTree.matching(branches, query: query)
                return SharedAnswers.Case(
                    ["output": Self.branchOutput, "query": query],
                    ["names": matching.map(\.name), "folders": BranchTree.folders(of: matching).sorted()])
            })
        SharedAnswers.check(
            "git", "check-out-rows",
            ["main", "feat/login", NSNull()].map { (current: Any) in
                SharedAnswers.Case(
                    ["output": Self.branchOutput, "current": current],
                    CheckOutRows.branches(branches, current: current as? String).map { ["name": $0.name, "remote": $0.isRemote] as [String: Any] })
            })
    }

    func testRowSpeech() {
        let files = GitStatus.parse(
            porcelainZ: " M src/a.swift\0M  staged.swift\0MM partial.swift\0A  new.swift\0 D gone.swift\0?? scratch.txt\0UU c/conflict.swift\0R  new name.swift\0old name.swift\0 T link\0")
        let counts: [String: (Int?, Int?)] = ["src/a.swift": (3, 1), "new.swift": (1, 0), "staged.swift": (nil, nil), "new name.swift": (0, 0)]
        SharedAnswers.check(
            "github", "row-speech-file",
            files.map { file in
                var file = file
                if let count = counts[file.path] {
                    file.added = count.0
                    file.removed = count.1
                }
                return SharedAnswers.Case(
                    [
                        "path": file.path, "original": file.originalPath ?? NSNull(), "code": file.unmerged ?? NSNull(),
                        "added": file.added ?? NSNull(), "removed": file.removed ?? NSNull(), "isStaged": file.isStaged, "hasUnstaged": file.hasUnstaged,
                    ] as [String: Any],
                    [
                        "file": GitRowSpeech.file(file), "kind": GitRowSpeech.kind(file.kind), "stage": GitRowSpeech.stage(file.stageState),
                        "conflict": GitRowSpeech.conflict(file, detail: "both changed · 2 conflicts"), "conflictBare": GitRowSpeech.conflict(file, detail: ""),
                    ])
            })
        SharedAnswers.check(
            "github", "row-speech-counts",
            [(1, 0), (3, 1), (0, 0), (nil, 2), (2, nil)].map { (added: Int?, removed: Int?) in
                SharedAnswers.Case(
                    ["added": added ?? NSNull(), "removed": removed ?? NSNull()] as [String: Any],
                    GitRowSpeech.counts(added: added, removed: removed) ?? NSNull())
            })
        let list = (try? PullRequestSummary.parseList(Data(GitHubAnswerTests.list.utf8))) ?? []
        SharedAnswers.check(
            "github", "row-speech-pull-request",
            list.enumerated().map { index, pr in
                let marks = index == 0 ? ["Review required", "Merges cleanly"] : index == 1 ? ["Conflicts with main"] : []
                return SharedAnswers.Case(
                    ["output": GitHubAnswerTests.list, "index": index, "marks": marks],
                    [
                        "row": GitRowSpeech.pullRequest(pr, isCurrent: index == 2, marks: marks), "checks": GitRowSpeech.checks(pr.checks.overall) ?? NSNull(),
                        "state": GitRowSpeech.state(pr.state),
                        "checkRows": pr.checks.failing.map(GitRowSpeech.checkRow) + [GitRowSpeech.check(.skipped), GitRowSpeech.check(.pending)],
                    ] as [String: Any])
            })
        let stashOutput =
            "\0stash@{0}\0" + String(repeating: "a", count: 40) + "\02 hours ago\0On main: wip\0stash@{1}\0" + String(repeating: "b", count: 40)
            + "\03 days ago\0WIP on feat: abc Fix"
        SharedAnswers.check(
            "github", "row-speech-stash", [SharedAnswers.Case(["output": stashOutput], Stashes.parse(stashOutput).map(GitRowSpeech.stash))])
    }

    func testAgentText() {
        let list = (try? PullRequestSummary.parseList(Data(GitHubAnswerTests.list.utf8))) ?? []
        let detail = try? PullRequestDetail.parse(Data(GitHubAnswerTests.detail.utf8))
        let threads =
            (try? ReviewThread.parse(
                Data(
                    #"""
                    [{"id":1,"path":"b.go","line":20,"body":"root b\nsecond line","user":{"login":"claude[bot]"},"created_at":"2026-09-20T08:00:00Z","diff_hunk":"@@ -1 +1 @@\n+x\n+y"},
                     {"id":2,"path":"a.go","body":"outdated token=ghp_abcdefghijklmnopqrstuvwxyz0123456789","user":{"login":"rev"},"side":"LEFT"},
                     {"id":3,"in_reply_to_id":1,"path":"b.go","line":20,"body":"> quoted already","user":{"login":"ayla"},"created_at":"2026-09-20T09:00:00Z"}]
                    """#.utf8))) ?? []
        let now = 1_790_000_000
        var cases: [SharedAnswers.Case] = []
        func status(_ name: String, _ build: (inout GitAgentText.Status) -> Void) {
            var status = GitAgentText.Status(folder: "/repo/acme/shop")
            build(&status)
            cases.append(SharedAnswers.Case(["case": name], GitAgentText.status(status, now: Date(timeIntervalSince1970: TimeInterval(now)))))
        }
        status("bare") { _ in }
        status("branch, no upstream") { $0.branch = "feat/a" }
        status("even") {
            $0.branch = "feat/a"
            $0.upstream = "origin/feat/a"
            $0.upstreamAhead = 0
            $0.upstreamBehind = 0
            $0.base = "origin/main"
            $0.ahead = 0
            $0.behind = 0
        }
        status("full") {
            $0.branch = "feat/a"
            $0.upstream = "origin/feat/a"
            $0.upstreamAhead = 1
            $0.upstreamBehind = 2
            $0.base = "origin/main"
            $0.ahead = 3
            $0.behind = 0
            $0.files = 2
            $0.insertions = 10
            $0.deletions = 1
            $0.untracked = 1
            $0.lastCommit = Date(timeIntervalSince1970: TimeInterval(now - 7_200))
            $0.pullRequest = list.first
            $0.detail = detail
            $0.threads = threads
        }
        status("error") {
            $0.branch = "feat/a"
            $0.files = 1
            $0.lastCommit = Date(timeIntervalSince1970: TimeInterval(now - 30))
            $0.pullRequestError = "Not logged in to GitHub — run gh auth login."
        }
        status("draft, no detail") {
            $0.branch = "feat/b"
            $0.untracked = 3
            $0.lastCommit = Date(timeIntervalSince1970: TimeInterval(now - 400_000))
            $0.pullRequest = list.count > 1 ? list[1] : nil
            $0.threads = []
        }
        status("minutes") {
            $0.lastCommit = Date(timeIntervalSince1970: TimeInterval(now - 600))
            $0.pullRequest = list.count > 3 ? list[3] : nil
        }
        SharedAnswers.check("github", "agent-status", cases)
        if let detail {
            SharedAnswers.check(
                "github", "agent-threads",
                [
                    SharedAnswers.Case(["case": "detail"], GitAgentText.threads(detail, threads: threads)),
                    SharedAnswers.Case(["case": "none"], GitAgentText.threads(detail, threads: [])),
                ])
        }
        let check = Check(name: "Lint", state: .failure, url: URL(string: "https://github.com/acme/shop/actions/runs/7/job/71"), workflow: "CI")
        let others = [check, Check(name: "Test", state: .failure, url: nil), Check(name: "Docs", state: .failure, url: nil)]
        SharedAnswers.check(
            "github", "agent-failed-log",
            [
                SharedAnswers.Case(["case": "log"], GitAgentText.failedLog(check: check, log: "── Run ──\nFAIL", others: others)),
                SharedAnswers.Case(["case": "empty"], GitAgentText.failedLog(check: Check(name: "Go", state: .failure, url: nil), log: "", others: [])),
            ])
        let long = String(repeating: "word ", count: 600)
        SharedAnswers.check(
            "github", "agent-quoted",
            [("hello\nworld", ""), ("  padded \n\n", "  "), (long, ""), ("password=hunter2-made-up and https://u:made-up-pw@x.example", ""), ("", "")].map {
                SharedAnswers.Case(["text": $0, "indent": $1], GitAgentText.quoted($0, indent: $1))
            })
        let big = (1...300).map { "line \($0) " + String(repeating: "y", count: 90) }.joined(separator: "\n")
        SharedAnswers.check(
            "github", "agent-capped",
            [(big, 24_000), (big, 2_000), ("short", 24_000)].map { SharedAnswers.Case(["text": $0, "maxBytes": $1], GitAgentText.capped($0, maxBytes: $1)) })
    }
}
