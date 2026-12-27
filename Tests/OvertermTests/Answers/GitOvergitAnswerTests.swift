import XCTest

@testable import OvertermCore

/// What Overgit's sections read besides the log and refs, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): one commit opened, a line's
/// blame, the commit search, a branch's own commits, the operation under
/// way, the upstream's counts and the question before a rewrite. Every
/// hash, name and path here is made up.
final class GitOvergitAnswerTests: XCTestCase {
    static let sha = "0123456789abcdef0123456789abcdef01234567"

    func testCommitShow() {
        SharedAnswers.check(
            "git", "commit-show",
            [("abc1234", "src/a.swift", NSNull()), ("abc1234", "new name.swift", "old name.swift"), ("-p", "--", NSNull())].map {
                (sha: String, path: String, original: Any) in
                SharedAnswers.Case(
                    ["sha": sha, "path": path, "original": original],
                    [
                        "header": CommitShow.headerArguments(sha), "files": CommitShow.filesArguments(sha),
                        "numstat": CommitShow.numstatArguments(sha),
                        "diff": CommitShow.diffArguments(sha, path: path, originalPath: original as? String),
                    ])
            })
    }

    func testCommitDetail() {
        let header = "\0\(Self.sha)\00123456\0p1 p2\0Ayla\0ayla@example.com\01700000000\03 days ago\0HEAD -> refs/heads/main\0Merge it\0Body\n\0"
        let cases: [(String, String, String)] = [
            (header, "M\0a.swift\0R100\0old.swift\0new.swift\0A\0logo.png\0", "3\t1\ta.swift\0" + "2\t0\t\0old.swift\0new.swift\0" + "-\t-\tlogo.png\0"),
            (header, "", ""),
            (header, "M\0a.swift\0", ""),
            ("", "M\0a.swift\0", "1\t1\ta.swift\0"),
        ]
        SharedAnswers.check(
            "git", "commit-detail",
            cases.map { header, files, numstat in
                guard let commit = CommitLog.parse(header).first else {
                    return SharedAnswers.Case(["header": header, "files": files, "numstat": numstat], NSNull())
                }
                var changed = GitStatus.parse(nameStatusZ: files)
                let numbers = GitStatus.parse(numstatZ: numstat)
                for index in changed.indices {
                    changed[index].added = numbers[changed[index].path]?.added
                    changed[index].removed = numbers[changed[index].path]?.removed
                }
                let detail = CommitDetail(commit: commit, files: changed)
                return SharedAnswers.Case(
                    ["header": header, "files": files, "numstat": numstat],
                    [
                        "sha": detail.commit.sha, "added": detail.added, "removed": detail.removed,
                        "files": detail.files.map {
                            ["path": $0.path, "added": $0.added ?? NSNull(), "removed": $0.removed ?? NSNull()] as [String: Any]
                        },
                    ])
            })
    }

    func testLineBlame() {
        let outputs = [
            "\(Self.sha) 12 12 1\nauthor Ayla Kaya\nauthor-mail <ayla@example.com>\nauthor-time 1700000000\nauthor-tz +0300\nsummary Fix the login\nfilename a.swift\n\tlet x = 1\n",
            "0000000000000000000000000000000000000000 3 3 1\nauthor Not Committed Yet\nauthor-time 1700000000.5\nsummary Version of a.swift from a.swift\n\tx\n",
            "\(Self.sha) 1 1\nauthor-time soon\n",
            "\(Self.sha.uppercased()) 1 1\nauthor \nsummary \n",
            "0123 1 1\nauthor A\n",
            "\(Self.sha)g 1 1\n",
            "",
            "\(Self.sha)\nauthor A\n\tauthor B\nsummary late\n",
        ]
        SharedAnswers.check(
            "git", "line-blame",
            outputs.map { output in
                let blame = LineBlame.parse(output).map {
                    [
                        "sha": $0.sha, "author": $0.author, "date": $0.date.map { Int($0.timeIntervalSince1970) } ?? NSNull(), "summary": $0.summary,
                        "isUncommitted": $0.isUncommitted,
                    ] as [String: Any]
                }
                return SharedAnswers.Case(["output": output], blame ?? NSNull())
            })
        SharedAnswers.check(
            "git", "blame-arguments",
            [("a.swift", 12), ("-rf", 0), ("dir/b c.swift", -3)].map { file, line in
                SharedAnswers.Case(["file": file, "line": line], LineBlame.arguments(file: file, line: line))
            })
        let now = 1_700_000_000
        let said: [(String, String, Any, String, Int)] = [
            (Self.sha, "Ayla", now - 3 * 86_400, "Fix the login", 60),
            (Self.sha, "", now - 30, "", 60),
            (Self.sha, "Ayla", NSNull(), "Fix", 60),
            (Self.sha, "", NSNull(), "", 60),
            (String(repeating: "0", count: 40), "Ayla", now, "x", 60),
            (Self.sha, "Ayla Kaya", now - 7_200, "A subject that runs on and on, well past what the bar has room for", 40),
            (Self.sha, "Çağrı", now - 400 * 86_400, "Ünïcode ✓ subject", 12),
        ]
        SharedAnswers.check(
            "git", "blame-said",
            said.map { sha, author, date, summary, limit in
                let blame = LineBlame(
                    sha: sha, author: author, date: (date as? Int).map { Date(timeIntervalSince1970: TimeInterval($0)) }, summary: summary)
                return SharedAnswers.Case(
                    ["sha": sha, "author": author, "date": date, "summary": summary, "limit": limit, "now": now],
                    blame.said(now: Date(timeIntervalSince1970: TimeInterval(now)), limit: limit))
            })
        let ago = [0, 59, 60, 3_599, 3_600, 7_200, 86_399, 86_400, 6 * 86_400, 7 * 86_400, 29 * 86_400, 30 * 86_400, 364 * 86_400, 365 * 86_400, 800 * 86_400, -50]
        SharedAnswers.check(
            "git", "ago",
            ago.map { seconds in
                SharedAnswers.Case(
                    ["seconds": seconds],
                    LineBlame.ago(from: Date(timeIntervalSince1970: TimeInterval(now - seconds)), to: Date(timeIntervalSince1970: TimeInterval(now)))
                )
            })
        SharedAnswers.check(
            "git", "history-query",
            ["src/a.swift", "dir/b c.swift", ""].map { SharedAnswers.Case(["path": $0], LineBlame.historyQuery($0)) })
    }

    static let queries = [
        "fix login author:ali path:src/auth since:2.weeks",
        #"author:"Ayla Kaya" code:"let x" on:main"#,
        "by:deniz file:a.swift change:token after:2026-01-01 ref:v1.2",
        "in:docs branch:feat/x",
        "deadbeef",
        "DEADBEEF",
        "abc",
        "0123456789abcdef0123456789abcdef012345678",
        "deadbeef more",
        "author: path: :colon key:value",
        "",
        "   ",
        #""unclosed quote"#,
        "Çağrı ünïcode\tword\nline",
        "AUTHOR:Ali",
    ]

    func testCommitSearch() {
        SharedAnswers.check(
            "git", "commit-search",
            Self.queries.map { query in
                let search = CommitSearch(query)
                return SharedAnswers.Case(
                    ["query": query],
                    [
                        "words": search.words, "author": search.author ?? NSNull(), "path": search.path ?? NSNull(), "code": search.code ?? NSNull(),
                        "since": search.since ?? NSNull(), "ref": search.ref ?? NSNull(), "isEmpty": search.isEmpty,
                        "possibleSHA": search.possibleSHA ?? NSNull(), "arguments": search.arguments(limit: 50, allRefs: true),
                        "head": search.arguments(limit: 0, allRefs: false),
                    ] as [String: Any])
            })
        let commit = Commit(
            sha: "deadbeef00112233445566778899aabbccddeeff", shortSHA: "deadbee", parents: [], author: "Ayla Kaya", authorEmail: "ayla@example.com",
            date: Date(timeIntervalSince1970: 0), relative: "", subject: "Fix the café login", body: "Résumé of the change.\nMore", refs: [])
        let matching = [
            "deadbeef", "DEADBEEF00", "fix login", "FIX", "cafe", "resume", "ayla", "author:kaya", "author:EXAMPLE.COM", "author:deniz fix",
            "path:a.swift", "since:1.day fix", "nothing", "", "fix nothing", "deadbeef0011", "Kaya café", "ayla@example",
        ]
        SharedAnswers.check(
            "git", "commit-search-matches",
            matching.map { SharedAnswers.Case(["query": $0], CommitSearch($0).matches(commit)) })
    }

    func testBranchLog() {
        let outputs = [
            "\0\(Self.sha)\00123456\02 hours ago\0Add login\0The body.\n\n\0\nsrc/a.swift\0src/b.swift\0"
                + "\0fedcba9876543210fedcba9876543210fedcba98\0fedcba9\01 day ago\0Merge\0\0"
                + "\0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\0aaaaaaa\0now\0Touch\0  \0\nsrc/a.swift\0fedcba9876543210fedcba9876543210fedcba98\0",
            "",
            "\0only\0four\0fields\0",
            "junk\0\0a\0b\0c\0d\0e\0",
        ]
        SharedAnswers.check(
            "git", "branch-log",
            outputs.map { output in
                let commits = BranchLog.parse(output)
                let byFile = BranchLog.byFile(commits).mapValues { $0.map(\.sha) }
                return SharedAnswers.Case(
                    ["output": output],
                    [
                        "commits": commits.map {
                            ["sha": $0.sha, "short": $0.shortSHA, "date": $0.date, "subject": $0.subject, "body": $0.body, "files": $0.files]
                                as [String: Any]
                        },
                        "byFile": byFile,
                    ])
            })
        SharedAnswers.check(
            "git", "branch-log-arguments",
            [("abc123", 50), ("main", 1)].map { SharedAnswers.Case(["since": $0, "limit": $1], BranchLog.arguments(since: $0, limit: $1)) })
    }

    func testInProgress() {
        let operations: [GitInProgress] = [.merge, .rebase, .cherryPick, .revert]
        SharedAnswers.check(
            "git", "in-progress",
            operations.map { operation in
                SharedAnswers.Case(
                    ["operation": operation.rawValue],
                    [
                        "title": operation.title, "command": operation.command, "continue": operation.continueArguments,
                        "abort": operation.abortArguments, "sides": [operation.sideTitles(branch: "main").ours, operation.sideTitles(branch: "main").theirs],
                        "sidesDetached": [operation.sideTitles(branch: nil).ours, operation.sideTitles(branch: nil).theirs],
                    ])
            })
        let files = [[String](), ["MERGE_HEAD"], ["rebase-merge", "MERGE_HEAD"], ["rebase-apply"], ["CHERRY_PICK_HEAD"], ["REVERT_HEAD", "CHERRY_PICK_HEAD"], ["ORIG_HEAD"]]
        SharedAnswers.check(
            "git", "in-progress-read",
            files.map { names in
                let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-in-progress-\(UUID().uuidString)")
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                defer { try? FileManager.default.removeItem(at: folder) }
                for name in names { FileManager.default.createFile(atPath: folder.appendingPathComponent(name).path, contents: Data()) }
                return SharedAnswers.Case(["files": names], GitInProgress.read(gitDir: folder)?.rawValue ?? NSNull())
            })
    }

    func testTracking() {
        let cases: [(Any, Any)] = [
            ("origin/main\n", "2\t5\n"), ("origin/main", NSNull()), (NSNull(), "1\t1"), ("  \n", "1\t1"), ("up/x", "x 3"), ("up/x", "7"), ("up/x", "+4\t-2"),
        ]
        SharedAnswers.check(
            "git", "tracking",
            cases.map { upstream, counts in
                let tracking = BranchTracking.parse(upstream: upstream as? String, counts: counts as? String)
                return SharedAnswers.Case(
                    ["upstream": upstream, "counts": counts],
                    ["upstream": tracking.upstream ?? NSNull(), "ahead": tracking.ahead, "behind": tracking.behind] as [String: Any])
            })
        SharedAnswers.check(
            "git", "split-remote-branch",
            [
                ("origin/feature/x", ["origin"]), ("my/fork/main", ["my", "my/fork"]), ("upstream/main", ["origin"]), ("main", ["origin"]),
                ("origin/", ["origin"]), ("/x", []),
            ].map { name, remotes in
                let split = OvergitCommand.split(remoteBranch: name, remotes: remotes).map { ["remote": $0.remote, "branch": $0.branch] }
                return SharedAnswers.Case(["name": name, "remotes": remotes], split ?? NSNull())
            })
    }

    func testRewrite() {
        let commit = Commit(
            sha: Self.sha, shortSHA: "0123456", parents: [], author: "", authorEmail: "", date: Date(timeIntervalSince1970: 0), relative: "",
            subject: "", body: "", refs: [])
        let commands: [(String, OvergitCommand)] = [
            ("rebase", .rebase(onto: "origin/main")), ("soft", .reset(commit, .soft)), ("mixed", .reset(commit, .mixed)), ("hard", .reset(commit, .hard)),
            ("fetch", .fetch),
        ]
        var cases: [SharedAnswers.Case] = []
        for (name, command) in commands {
            for (current, pushed) in [("feat/a", 1), ("feat/a", 3), (nil, 2), ("feat/a", 0)] as [(String?, Int)] {
                let question = OvergitRewrite.question(command, current: current, pushed: pushed).map { ["title": $0.title, "detail": $0.detail] }
                cases.append(SharedAnswers.Case(["command": name, "current": current ?? NSNull(), "pushed": pushed] as [String: Any], question ?? NSNull()))
            }
        }
        SharedAnswers.check("git", "rewrite-question", cases)
        SharedAnswers.check(
            "git", "rewrite-arguments",
            ["origin/main"].map {
                SharedAnswers.Case(
                    ["base": $0],
                    [
                        "count": OvergitRewrite.countArguments(base: $0), "unpushed": OvergitRewrite.unpushedArguments(base: $0),
                        "ancestor": OvergitRewrite.ancestorArguments($0), "tracking": BranchTracking.arguments, "trackingCount": BranchTracking.countArguments,
                    ])
            })
    }
}
