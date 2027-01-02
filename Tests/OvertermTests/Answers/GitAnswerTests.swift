import XCTest

@testable import OvertermCore

/// What Overterm reads of git's output, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): status, numstat, a diff, worktrees, the log, refs,
/// stashes and a remote's address. Every input is what git prints, made up.
final class GitAnswerTests: XCTestCase {
    func testStatus() {
        let outputs = [
            " M src/a.swift\0M  staged.swift\0A  new.swift\0 D gone.swift\0?? scratch.txt\0UU conflict.swift\0",
            "M  full.swift\0MM partial.swift\0 M none.swift\0?? new.txt\0",
            "R  new name.swift\0old name.swift\0 M after.swift\0",
            "AA both.swift\0DU them.swift\0UD us.swift\0AU added-by-us.swift\0 T link\0",
            "?? dir/\0!! ignored.log\0",
            "",
            "M",
            "R  only-new.swift\0",
        ]
        SharedAnswers.check("git", "status-porcelain", outputs.map { SharedAnswers.Case(["output": $0], GitStatus.parse(porcelainZ: $0).map(Self.json)) })
    }

    func testNameStatus() {
        let outputs = [
            "M\0b/mod.swift\0A\0z-new.swift\0D\0gone.swift\0R100\0old name.swift\0renamed.swift\0"
                + "C075\0template.swift\0copy.swift\0T\0link\0U\0x-conflict.swift\0",
            "",
            "M\0",
            "R100\0only-old.swift\0",
            "X\0unknown.swift\0",
        ]
        SharedAnswers.check("git", "name-status", outputs.map { SharedAnswers.Case(["output": $0], GitStatus.parse(nameStatusZ: $0).map(Self.json)) })
    }

    func testNumstat() {
        let outputs = [
            "3\t1\tsrc/a.swift\0-\t-\tlogo.png\0" + "2\t0\t\0old.swift\0new.swift\0",
            "",
            "10\t20\n",
            "x\ty\tweird.swift\0",
        ]
        SharedAnswers.check(
            "git", "numstat",
            outputs.map { output in
                let stats = GitStatus.parse(numstatZ: output).mapValues { ["added": $0.added ?? NSNull(), "removed": $0.removed ?? NSNull()] as [String: Any] }
                return SharedAnswers.Case(["output": output], stats)
            })
    }

    static let diff = """
        diff --git a/a.swift b/a.swift
        index 111..222 100644
        --- a/a.swift
        +++ b/a.swift
        @@ -10,4 +10,5 @@ struct A {
         let x = 1
        -let y = 2
        +let y = 3
        +let z = 4
         }
        \\ No newline at end of file

        """

    func testUnifiedDiff() {
        let cases: [(String, Int)] = [
            (Self.diff, 20_000),
            (Self.diff, 3),
            ("", 20_000),
            ("@@ -0,0 +1,2 @@\n+a\n+b\n", 20_000),
            ("@@ -1 +1 @@\n-a\n+b\n@@ -5,2 +5,2 @@ f\n c\n-d\n+e\n", 20_000),
            ("Binary files a/logo.png and b/logo.png differ\n", 20_000),
            ("@@ broken @@\n x\n", 20_000),
        ]
        SharedAnswers.check(
            "git", "unified-diff",
            cases.map { diff, limit in
                let parsed = UnifiedDiff.parse(diff, limit: limit)
                return SharedAnswers.Case(["diff": diff, "limit": limit], ["lines": parsed.lines.map(Self.json), "truncated": parsed.truncated])
            })
    }

    func testHunkStarts() {
        let headers = ["@@ -1 +1 @@", "@@ -0,0 +1,3 @@", "@@ -120,7 +130,9 @@ x", "@@ @@", "", "@@ -a,b +c,d @@"]
        SharedAnswers.check(
            "git", "hunk-starts",
            headers.map { header in
                let starts = UnifiedDiff.hunkStarts(header)
                return SharedAnswers.Case(["header": header], ["old": starts.0, "new": starts.1])
            })
    }

    func testWorktrees() {
        let outputs = [
            "worktree /repo/acme\nHEAD 1111111111111111111111111111111111111111\nbranch refs/heads/main\n\n"
                + "worktree /repo/acme-feature\nHEAD 2222222222222222222222222222222222222222\nbranch refs/heads/feature/x\nlocked\n\n"
                + "worktree /repo/acme-detached\nHEAD 3333333333333333333333333333333333333333\ndetached\nprunable gitdir file points to non-existent location\n\n",
            "worktree /repo/bare.git\nbare\n\n",
            "worktree /repo/with space\nHEAD 4444444444444444444444444444444444444444\nbranch refs/heads/a b\n",
            "",
            "HEAD 5555555555555555555555555555555555555555\n",
        ]
        SharedAnswers.check(
            "git", "worktrees",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    Worktree.parse(porcelain: output).map { tree in
                        [
                            "path": tree.path.path, "head": tree.head ?? NSNull(), "branch": tree.branch ?? NSNull(), "bare": tree.isBare,
                            "detached": tree.isDetached, "locked": tree.isLocked, "prunable": tree.isPrunable, "main": tree.isMain,
                        ] as [String: Any]
                    })
            })
    }

    func testCommitLog() {
        func commit(_ fields: [String]) -> String { "\0" + fields.joined(separator: "\0") }
        let outputs = [
            commit([
                "1111111111111111111111111111111111111111", "1111111", "2222222222222222222222222222222222222222", "Ada Lovelace", "ada@example.com",
                "1700000000", "2 days ago", "HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1.0", "First line", "Body\nwith lines\n\n",
            ])
                + commit([
                    "2222222222222222222222222222222222222222", "2222222", "3333333333333333333333333333333333333333 4444444444444444444444444444444444444444",
                    "Grace Hopper", "grace@example.com", "1690000000", "5 months ago", "", "Merge branch 'x'", "",
                ]),
            commit(["3333333333333333333333333333333333333333", "3333333", "", "A", "a@example.com", "not a number", "now", "HEAD", "Root", ""]),
            "",
            "\0only\0three\0fields",
        ]
        SharedAnswers.check(
            "git", "commit-log",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    CommitLog.parse(output).map { commit in
                        [
                            "sha": commit.sha, "short": commit.shortSHA, "parents": commit.parents, "author": commit.author, "email": commit.authorEmail,
                            "date": Int(commit.date.timeIntervalSince1970), "relative": commit.relative, "subject": commit.subject, "body": commit.body,
                            "refs": commit.refs.map(Self.json),
                        ] as [String: Any]
                    })
            })
    }

    func testDecorations() {
        let decorations = [
            "HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1",
            "HEAD",
            "refs/remotes/origin/HEAD",
            "refs/stash",
            "",
            " , ,",
            "HEAD -> refs/heads/feature/a,b",
        ]
        SharedAnswers.check("git", "decorations", decorations.map { SharedAnswers.Case(["decoration": $0], CommitLog.refs($0).map(Self.json)) })
    }

    func testBranches() {
        let outputs = [
            "refs/heads/main\0abc1234\0origin/main\0[ahead 2, behind 1]\01700000000\0Subject one\n"
                + "refs/heads/feature/x\0def5678\0\0\01690000000\0Feature\n"
                + "refs/remotes/origin/HEAD\0abc1234\0\0\01700000000\0x\n"
                + "refs/remotes/origin/main\0abc1234\0\0\01700000000\0Subject one\n"
                + "refs/heads/gone\0aaa0000\0origin/gone\0[gone]\01600000000\0Old\n",
            "refs/heads/short\0abc\n",
            "",
        ]
        SharedAnswers.check(
            "git", "branches",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    Refs.parse(branches: output).map { branch in
                        [
                            "name": branch.name, "remote": branch.isRemote, "sha": branch.sha, "upstream": branch.upstream ?? NSNull(), "ahead": branch.ahead,
                            "behind": branch.behind, "gone": branch.isGone, "date": Int(branch.date.timeIntervalSince1970), "subject": branch.subject,
                        ] as [String: Any]
                    })
            })
    }

    func testTrack() {
        let texts = ["", "[ahead 2, behind 1]", "[ahead 12]", "[behind 3]", "[gone]", "[ahead x]"]
        SharedAnswers.check(
            "git", "track",
            texts.map { text in
                let track = Refs.track(text)
                return SharedAnswers.Case(["text": text], ["ahead": track.ahead, "behind": track.behind, "gone": track.gone])
            })
    }

    func testTags() {
        let outputs = ["v1.0\0abc1234\01700000000\0Release 1.0\nv0.9\0def5678\0bad\0\n\0x\01\0y\n", "", "v2\0only"]
        SharedAnswers.check(
            "git", "tags",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    Refs.parse(tags: output).map {
                        ["name": $0.name, "sha": $0.sha, "date": Int($0.date.timeIntervalSince1970), "subject": $0.subject] as [String: Any]
                    })
            })
    }

    func testRemotes() {
        let outputs = [
            "origin\thttps://user:token@github.com/acme/web.git (fetch)\norigin\thttps://user:token@github.com/acme/web.git (push)\n"
                + "upstream\tgit@github.com:acme/web.git (fetch)\nupstream\tgit@github.com:acme/web.git (push)\n"
                + "mirror\tssh://git@mirror.acme.test/web (push)\n",
            "",
            "lonely\n",
        ]
        SharedAnswers.check(
            "git", "remotes",
            outputs.map { output in
                SharedAnswers.Case(["output": output], Refs.parse(remotes: output).map { ["name": $0.name, "url": $0.url, "host": $0.host ?? NSNull()] as [String: Any] })
            })
    }

    func testStashes() {
        let outputs = [
            "\0stash@{0}\0" + String(repeating: "a", count: 40) + "\02 hours ago\0WIP on main: abc fix\0stash@{1}\0" + String(repeating: "b", count: 40)
                + "\0yesterday\0On feature: tabs\tand: colons",
            "",
            "\0stash@{0}\0short",
        ]
        SharedAnswers.check(
            "git", "stashes",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    Stashes.parse(output).map { ["ref": $0.ref, "sha": $0.sha, "relative": $0.relative, "subject": $0.subject, "index": $0.index ?? NSNull()] as [String: Any] })
            })
    }

    func testRemoteAddresses() {
        let urls = [
            "https://github.com/Acme/Web.git", "https://user:token@github.com/acme/web", "git@github.com:acme/web.git", "ssh://git@github.com:22/acme/web.git",
            "git+ssh://git@gitlab.com/group/sub/repo.git", "https://bitbucket.org/acme/web/", "http://git.acme.test/acme/web.git?ref=main#readme",
            "oci://registry.acme.test/charts", "/repo/acme", "", "  https://github.com/acme/web  ", "github.com/acme/web", "https://github.com",
        ]
        SharedAnswers.check(
            "git", "remote-address",
            urls.map { url in
                SharedAnswers.Case(["url": url], GitRemoteURL(url).map { ["host": $0.host, "path": $0.path, "key": $0.key] as [String: Any] } ?? NSNull())
            })
    }

    /// The graph's lanes (`GraphLayout`): commits as listed, newest first, each its parents.
    func testGraphLanes() {
        let histories: [([(String, [String])], Int)] = [
            ([("c", ["b"]), ("b", ["a"]), ("a", [])], 6),
            ([("m", ["c", "f"]), ("f", ["e"]), ("c", ["b"]), ("e", ["b"]), ("b", ["a"]), ("a", [])], 6),
            ([("x", ["a"]), ("y", ["a"]), ("z", ["a"]), ("a", [])], 6),
            ([("o", ["a", "b", "c", "d"]), ("d", ["r"]), ("c", ["r"]), ("b", ["r"]), ("a", ["r"]), ("r", [])], 2),
            ([("p", ["q"]), ("s", ["t"]), ("q", []), ("t", [])], 6),
            ([("h", ["missing"])], 6),
            ([], 6),
            ([("a", ["b"]), ("b", ["a"])], 0),
        ]
        SharedAnswers.check(
            "git", "graph",
            histories.map { history, maxLanes in
                let commits = history.map { sha, parents in
                    Commit(
                        sha: sha, shortSHA: sha, parents: parents, author: "", authorEmail: "", date: Date(timeIntervalSince1970: 0), relative: "",
                        subject: "", body: "", refs: [])
                }
                let rows = GraphLayout.rows(for: commits, maxLanes: maxLanes)
                return SharedAnswers.Case(
                    ["commits": history.map { [$0.0, $0.1] as [Any] }, "maxLanes": maxLanes],
                    [
                        "width": GraphLayout.width(of: rows),
                        "rows": rows.map { row in
                            [
                                "sha": row.sha, "lane": row.lane, "through": row.through.map { [$0.from, $0.to] }, "incoming": row.incoming,
                                "outgoing": row.outgoing, "width": row.width,
                            ] as [String: Any]
                        },
                    ])
            })
    }

    static func json(_ file: ChangedFile) -> [String: Any] {
        [
            "path": file.path, "original": file.originalPath ?? NSNull(), "kind": "\(file.kind)", "staged": file.isStaged, "unstaged": file.hasUnstaged,
            "added": file.added ?? NSNull(), "removed": file.removed ?? NSNull(), "unmerged": file.unmerged ?? NSNull(),
        ]
    }

    static func json(_ line: DiffLine) -> [String: Any] {
        ["id": line.id, "kind": "\(line.kind)", "text": line.text, "old": line.oldNumber ?? NSNull(), "new": line.newNumber ?? NSNull()]
    }

    static func json(_ ref: CommitRef) -> [String: Any] {
        ["kind": "\(ref.kind)", "name": ref.name, "head": ref.isHead]
    }
}
