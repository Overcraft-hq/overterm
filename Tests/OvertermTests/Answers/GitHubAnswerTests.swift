import XCTest

@testable import Overterm
@testable import OvertermCore

/// What Overterm reads of `gh`, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a pull request list, one pull request, its review
/// threads, a check rollup's items, the Pull Requests list's groups, CI gone
/// red against the last poll, a failed job's log and gh's errors said
/// plainly. Every repository, login and address here is made up.
final class GitHubAnswerTests: XCTestCase {
    static let list = #"""
        [{"headRefName":"feat/a","headRefOid":"aaa","isDraft":false,"number":12,"state":"OPEN","title":"Feature A","url":"https://github.com/acme/shop/pull/12",
          "author":{"login":"ayla"},"reviewDecision":"REVIEW_REQUIRED","mergeable":"MERGEABLE","isCrossRepository":false,"baseRefName":"main",
          "reviewRequests":[{"login":"Deniz"},{"name":"Core","slug":"core"}],
          "statusCheckRollup":[
            {"__typename":"CheckRun","name":"Go","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/acme/shop/actions/runs/7/job/70","workflowName":"CI"},
            {"__typename":"CheckRun","name":"Lint","status":"IN_PROGRESS","conclusion":"","detailsUrl":"https://ci.example/2","workflowName":""},
            {"__typename":"CheckRun","name":"Web","status":"COMPLETED","conclusion":"SKIPPED","detailsUrl":"https://ci.example/3"}]},
         {"headRefName":"feat/b","headRefOid":"bbb","isDraft":true,"number":11,"state":"OPEN","title":"B","url":null,"author":{"login":"deniz"},
          "reviewDecision":"","mergeable":"CONFLICTING","baseRefName":"",
          "statusCheckRollup":[{"__typename":"StatusContext","context":"deploy","state":"FAILURE","targetUrl":"https://ci.example/4"},
            {"__typename":"StatusContext","context":"docs","state":"EXPECTED"},{"__typename":"StatusContext","state":null}]},
         {"headRefName":"feat/a","headRefOid":"old","isDraft":false,"number":9,"state":"MERGED","title":"Old A","url":null,"statusCheckRollup":[],
          "reviewRequests":[{"login":"ayla"}]},
         {"headRefName":"feat/c","headRefOid":"ccc","isDraft":false,"number":8,"state":"MERGED","title":"C","url":null,"statusCheckRollup":[
            {"name":"Build","status":"COMPLETED","conclusion":"TIMED_OUT"},{"name":"Test","status":"QUEUED","conclusion":null},
            {"name":"Neutral","conclusion":"NEUTRAL"},{"name":"Gone","status":"COMPLETED"}]},
         {"headRefName":"feat/d","isDraft":false,"number":7,"state":"CLOSED","title":"D"}]
        """#

    static let lists = [
        list,
        "[]",
        "",
        "{}",
        #"[{"number":1,"title":"No branch","state":"OPEN"}]"#,
        #"[{"number":"1","title":"T","headRefName":"x","state":"OPEN"}]"#,
        #"[{"number":2.0,"title":"Whole","headRefName":"x","state":"WEIRD","isDraft":true}]"#,
        #"[{"number":2.5,"title":"Half","headRefName":"x","state":"OPEN"}]"#,
        #"[{"number":3,"title":"Null draft","headRefName":"x","state":"OPEN","isDraft":null,"author":null,"statusCheckRollup":null}]"#,
        #"[{"number":4,"title":"Bad draft","headRefName":"x","state":"OPEN","isDraft":1}]"#,
        #"[{"number":5,"title":"No login","headRefName":"x","state":"OPEN","author":{}}]"#,
        #"[{"number":6,"title":"Ünïcode ✓","headRefName":"fix/ç","state":"OPEN","url":""}] "#,
        #"[{"number":1,"title":"T","headRefName":"x","state":"OPEN"},]"#,
    ]

    static func json(_ check: Check) -> [String: Any] {
        [
            "name": check.name, "url": check.url?.absoluteString ?? NSNull(), "workflow": check.workflow ?? NSNull(),
            "state": "\(check.state)",
        ]
    }

    static func json(_ checks: CheckSummary) -> [String: Any] {
        [
            "passed": checks.passed, "failed": checks.failed, "pending": checks.pending, "total": checks.total,
            "failing": checks.failing.map(json), "overall": "\(checks.overall)",
        ]
    }

    static func json(_ pr: PullRequestSummary) -> [String: Any] {
        [
            "number": pr.number, "title": pr.title, "branch": pr.branch, "state": "\(pr.state)", "url": pr.url?.absoluteString ?? NSNull(),
            "checks": json(pr.checks), "headOid": pr.headOid ?? NSNull(), "author": pr.author ?? NSNull(),
            "reviewDecision": pr.reviewDecision?.rawValue ?? NSNull(), "mergeable": pr.mergeable?.rawValue ?? NSNull(),
            "reviewRequested": pr.reviewRequested, "crossRepository": pr.crossRepository, "base": pr.base ?? NSNull(),
        ]
    }

    static func seconds(_ date: Date?) -> Any {
        date.map { Int($0.timeIntervalSince1970) } ?? NSNull()
    }

    func testList() {
        SharedAnswers.check(
            "github", "pull-request-list",
            Self.lists.map { output in
                SharedAnswers.Case(["output": output], (try? PullRequestSummary.parseList(Data(output.utf8)).map(Self.json)) ?? NSNull())
            })
    }

    func testByBranchAndGroups() {
        let parsed = (try? PullRequestSummary.parseList(Data(Self.list.utf8))) ?? []
        SharedAnswers.check(
            "github", "by-branch",
            [Self.list, "[]"].map { output in
                let list = (try? PullRequestSummary.parseList(Data(output.utf8))) ?? []
                return SharedAnswers.Case(["output": output], PullRequestSummary.byBranch(list).mapValues(\.number))
            })
        SharedAnswers.check(
            "github", "grouped",
            ["deniz", "AYLA", "nobody", NSNull()].map { (me: Any) in
                let groups = PullRequestSummary.grouped(parsed, me: me as? String)
                let answer = groups.map { ["title": $0.title ?? NSNull(), "numbers": $0.pullRequests.map(\.number)] as [String: Any] }
                return SharedAnswers.Case(["output": Self.list, "me": me], answer)
            } + [SharedAnswers.Case(["output": "[]", "me": NSNull()], [Any]())])
        let open = #"[{"number":574,"title":"","headRefName":"feat/masking","state":"OPEN"},{"number":496,"title":"","headRefName":"feat/old","state":"OPEN"}]"#
        let recent = #"[{"number":580,"title":"","headRefName":"fix/x","state":"MERGED"},{"number":574,"title":"Again","headRefName":"feat/masking","state":"OPEN"}]"#
        SharedAnswers.check(
            "github", "merged",
            [(open, recent), (recent, open), ("[]", open)].map { first, second in
                let a = (try? PullRequestSummary.parseList(Data(first.utf8))) ?? []
                let b = (try? PullRequestSummary.parseList(Data(second.utf8))) ?? []
                let merged = PullRequestSummary.merged(a, b).map { ["number": $0.number, "title": $0.title] as [String: Any] }
                return SharedAnswers.Case(["first": first, "second": second], merged)
            })
        SharedAnswers.check(
            "github", "asks",
            ["deniz", "DENIZ", "core", "ayla", NSNull()].map { (login: Any) in
                let pr = parsed.first
                return SharedAnswers.Case(["login": login], pr?.asks(login as? String) ?? false)
            })
    }

    func testRollupItems() {
        let items = [
            #"{"name":"Go","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://ci.example/1"}"#,
            #"{"name":"Go","status":"COMPLETED","conclusion":"CANCELLED"}"#,
            #"{"name":"Go","status":"COMPLETED","conclusion":"ACTION_REQUIRED"}"#,
            #"{"name":"Go","status":"WAITING","conclusion":""}"#,
            #"{"name":"Go","status":"COMPLETED","conclusion":""}"#,
            #"{"name":"Go","status":"COMPLETED","conclusion":"","state":"SUCCESS"}"#,
            #"{"context":"deploy","state":"PENDING","targetUrl":"https://ci.example/9"}"#,
            #"{"context":"deploy","state":"ERROR"}"#,
            #"{"context":"deploy","state":"success"}"#,
            #"{}"#,
            #"{"name":"A","context":"B","detailsUrl":"https://d.example","targetUrl":"https://t.example","workflowName":"Build"}"#,
            #"{"name":5}"#,
            "[]",
        ]
        SharedAnswers.check(
            "github", "rollup-item",
            items.map { item in
                SharedAnswers.Case(["output": item], (try? JSONDecoder().decode(GH.RollupItem.self, from: Data(item.utf8))).map { Self.json($0.check) } ?? NSNull())
            })
    }

    func testActionsJob() {
        let urls = [
            "https://github.com/acme/shop/actions/runs/123/job/456",
            "https://github.com/acme/shop/actions/runs/123",
            "https://github.com/acme/shop/actions/runs/123/job/",
            "https://github.com/acme/shop/actions/runs/x/job/4",
            "https://github.com/acme/shop/runs/123/job/4",
            "https://github.com/acme/shop/actions/runs/123/job/45x",
            "https://github.com/acme/shop/actions/runs/123/attempts/2/job/9?pr=4#step:3:1",
            "https://ci.example/build/7",
            "",
        ]
        SharedAnswers.check(
            "github", "actions-job",
            urls.map { url in
                let check = Check(name: "c", state: .failure, url: URL(string: url))
                let job = check.actionsJob.map { ["run": $0.run, "job": $0.job ?? NSNull()] as [String: Any] }
                return SharedAnswers.Case(["url": url], job ?? NSNull())
            })
    }

    static let detail = #"""
        {"number":12,"title":"Feature A","headRefName":"feat/a","headRefOid":"aaa","isCrossRepository":false,"baseRefName":"main","state":"OPEN","isDraft":false,"url":"https://github.com/acme/shop/pull/12",
         "statusCheckRollup":[{"name":"Lint","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/acme/shop/actions/runs/7/job/71"}],
         "body":"Does **A**.","author":{"login":"ayla"},"additions":10,"deletions":2,"changedFiles":3,
         "comments":[{"id":"IC_2","author":{"login":"claude"},"body":"Second","createdAt":"2026-09-20T10:00:00Z","url":"https://c.example/2"},
                     {"id":"IC_1","author":{"login":"ayla"},"body":"First","createdAt":"2026-09-20T09:00:00Z","url":"https://c.example/1"},
                     {"id":"IC_0","author":null,"body":"Undated","createdAt":null}],
         "reviews":[{"id":"R_1","author":{"login":"rev"},"body":"","state":"APPROVED","submittedAt":"2026-09-20T09:30:00Z"},
                    {"id":"R_2","author":{"login":"claude"},"body":"","state":"COMMENTED","submittedAt":"2026-09-20T09:40:00Z"},
                    {"id":"R_3","author":{"login":"deniz"},"body":"","state":"CHANGES_REQUESTED","submittedAt":"2026-09-20T12:00:00+03:00"},
                    {"id":"R_4","author":{"login":"deniz"},"body":"Looks fine","submittedAt":"2026-09-20T09:45:00.500Z"},
                    {"id":"R_5","body":"Dismissed","state":"DISMISSED","submittedAt":"2026-09-20T09:50:00+0000"}]}
        """#

    func testDetail() {
        let outputs = [
            Self.detail,
            #"{"number":1,"title":"Bare","headRefName":"x","state":"CLOSED"}"#,
            #"{"number":1,"title":"Bad comment","headRefName":"x","state":"OPEN","comments":[{"id":"1","body":null}]}"#,
            #"{"number":1,"title":"Dates","headRefName":"x","state":"OPEN","comments":[{"id":"a","body":"1","createdAt":"2026-01-02"},{"id":"b","body":"2","createdAt":"2026-01-02T03:04:05z"},{"id":"c","body":"3","createdAt":"2026-01-02 03:04:05Z"},{"id":"d","body":"4","createdAt":"1969-12-31T23:59:59Z"},{"id":"e","body":"5","createdAt":"2024-02-29T23:59:60Z"},{"id":"f","body":"6","createdAt":"2026-13-01T00:00:00Z"},{"id":"g","body":"7","createdAt":"2026-01-02T03:04:05-01:30"}]}"#,
            "[]",
            "",
        ]
        SharedAnswers.check(
            "github", "detail",
            outputs.map { output in
                guard let detail = try? PullRequestDetail.parse(Data(output.utf8)) else { return SharedAnswers.Case(["output": output], NSNull()) }
                let conversation = detail.conversation.map { item -> [String: Any] in
                    let review: Any
                    if case .review(let state) = item.kind { review = state } else { review = NSNull() }
                    return [
                        "id": item.id, "author": item.author, "body": item.body, "date": Self.seconds(item.date), "review": review,
                        "url": item.url?.absoluteString ?? NSNull(),
                    ]
                }
                let answer: [String: Any] = [
                    "summary": Self.json(detail.summary), "body": detail.body, "author": detail.author, "base": detail.base,
                    "additions": detail.additions, "deletions": detail.deletions, "changedFiles": detail.changedFiles,
                    "checks": detail.checks.map(Self.json), "conversation": conversation, "crossRepository": detail.crossRepository,
                ]
                return SharedAnswers.Case(["output": output], answer)
            })
    }

    func testReviewThreads() {
        let outputs = [
            #"""
            [{"id":1,"path":"b.go","line":20,"body":"root b","user":{"login":"claude[bot]"},"created_at":"2026-09-20T08:00:00Z","html_url":"https://r.example/1","diff_hunk":"@@ -1 +1 @@\n+x\n+y"},
             {"id":2,"path":"a.go","line":5,"body":"root a","user":{"login":"rev"},"created_at":"2026-09-20T08:01:00Z","html_url":"https://r.example/2","diff_hunk":"@@\n+a\n+b\n+c\n+d\n","side":"LEFT"}]
            [{"id":3,"in_reply_to_id":1,"path":"b.go","line":20,"body":"a reply \"quoted\" ]","user":{"login":"ayla"},"created_at":"2026-09-20T09:00:00Z"}]
            """#,
            #"[{"id":5,"in_reply_to_id":4,"path":"c.go","line":null,"body":"orphan reply"},{"id":6,"path":"a.go","body":"outdated","side":"RIGHT"}]"#,
            #"[{"id":7,"path":"a.go","line":3,"body":"{[\\"}]"}]  "#,
            "  \n\t",
            "[]\n[]",
            #"[{"id":1,"body":"x"}"#,
            #"{"id":1,"body":"x"}"#,
            "5",
            #"[{"id":"1","body":"x"}]"#,
            #"[] x"#,
        ]
        SharedAnswers.check(
            "github", "review-threads",
            outputs.map { output in
                guard let threads = try? ReviewThread.parse(Data(output.utf8)) else { return SharedAnswers.Case(["output": output], NSNull()) }
                return SharedAnswers.Case(
                    ["output": output],
                    threads.map { thread -> [String: Any] in
                        [
                            "id": thread.id, "path": thread.path, "line": thread.line ?? NSNull(), "context": thread.context,
                            "url": thread.url?.absoluteString ?? NSNull(), "side": thread.side == .left ? "left" : "right",
                            "comments": thread.comments.map {
                                ["id": $0.id, "author": $0.author, "body": $0.body, "date": Self.seconds($0.date)] as [String: Any]
                            },
                        ]
                    })
            })
    }

    func testCIChange() {
        func pr(_ json: String?) -> PullRequestSummary? {
            json.flatMap { try? PullRequestSummary.parseList(Data("[\($0)]".utf8)).first }
        }
        let red =
            #"{"number":4,"title":"Fix","headRefName":"fix/a","headRefOid":"h1","state":"OPEN","#
            + #""statusCheckRollup":[{"name":"Lint","conclusion":"FAILURE"},{"name":"Test","conclusion":"SUCCESS"}]}"#
        let redder =
            #"{"number":4,"title":"Fix","headRefName":"fix/a","headRefOid":"h1","state":"OPEN","#
            + #""statusCheckRollup":[{"name":"Lint","conclusion":"FAILURE"},{"name":"Test","conclusion":"FAILURE"},{"name":"Docs","conclusion":"FAILURE"}]}"#
        let pushedRed = #"{"number":4,"title":"Fix","headRefName":"fix/a","headRefOid":"h2","state":"OPEN","statusCheckRollup":[{"name":"Lint","conclusion":"FAILURE"}]}"#
        let running = #"{"number":4,"title":"Fix","headRefName":"fix/a","headRefOid":"h2","state":"OPEN","statusCheckRollup":[{"name":"Lint","status":"IN_PROGRESS"}]}"#
        let green = #"{"number":4,"title":"Fix","headRefName":"fix/a","headRefOid":"h2","state":"OPEN","statusCheckRollup":[{"name":"Lint","conclusion":"SUCCESS"}]}"#
        let merged = #"{"number":4,"title":"Fix","headRefName":"fix/a","headRefOid":"h2","state":"MERGED","statusCheckRollup":[{"name":"Lint","conclusion":"FAILURE"}]}"#
        let draftRed = #"{"number":4,"title":"Fix","headRefName":"fix/a","state":"OPEN","isDraft":true,"statusCheckRollup":[{"name":"Lint","conclusion":"FAILURE"}]}"#
        let standing: [String: Any] = ["number": 4, "title": "Fix", "branch": "fix/a", "head": "h1", "failing": ["Lint"], "rerunning": false]
        let standingRerun: [String: Any] = ["number": 4, "title": "Fix", "branch": "fix/a", "head": NSNull(), "failing": [String](), "rerunning": true]
        let cases: [(Any, Any, Any)] = [
            (NSNull(), red, NSNull()),
            (red, red, standing),
            (red, redder, standing),
            (red, pushedRed, standing),
            (pushedRed, pushedRed, standingRerun),
            (pushedRed, running, standing),
            (running, running, standingRerun),
            (running, green, standingRerun),
            (green, green, NSNull()),
            (red, merged, standing),
            (red, merged, NSNull()),
            (NSNull(), NSNull(), standing),
            (NSNull(), draftRed, NSNull()),
            (red, running, NSNull()),
        ]
        func failure(_ value: Any) -> CIFailure? {
            guard let it = value as? [String: Any] else { return nil }
            return CIFailure(
                number: it["number"] as! Int, title: it["title"] as! String, branch: it["branch"] as! String, head: it["head"] as? String,
                failing: (it["failing"] as! [String]).map { Check(name: $0, state: .failure, url: nil) }, rerunning: it["rerunning"] as! Bool)
        }
        func json(_ failure: CIFailure) -> [String: Any] {
            [
                "number": failure.number, "title": failure.title, "branch": failure.branch, "head": failure.head ?? NSNull(),
                "failing": failure.failing.map(\.name), "rerunning": failure.rerunning, "note": failure.note,
            ]
        }
        SharedAnswers.check(
            "github", "ci-change",
            cases.map { previous, now, standingValue in
                let change = CIFailure.change(previous: pr(previous as? String), now: pr(now as? String), standing: failure(standingValue))
                let answer: Any =
                    switch change {
                    case .none: "none"
                    case .recovered: "recovered"
                    case .failed(let it): ["failed": json(it)]
                    case .rerunning(let it): ["rerunning": json(it)]
                    }
                return SharedAnswers.Case(["previous": previous, "now": now, "standing": standingValue], answer)
            })
    }

    func testCILog() {
        let raw = [
            "build\tSet up job\t2026-11-27T10:00:00.1234567Z Starting\nbuild\tSet up job\t2026-11-27T10:00:01.0000000Z Ready\n"
                + "build\tRun tests\t2026-11-27T10:00:02.0000000Z \u{1b}[31mFAIL\u{1b}[0m TestA\nbuild\tRun tests\tpostgres://u:made-up-pw@db.example/x\n\n  \n",
            "plain line\nanother\twith one tab\n2026-11-27T10:00:00Z short stamp\n2026-11-27X10:00:00Z not a stamp\n",
            "\u{1b}]0;title\u{07}text\u{1b}[1;2Hmore\u{1b}",
            "",
            "\n\n",
            "a\tb\tc\td",
            "token=ghp_abcdefghijklmnopqrstuvwxyz0123456789 ok",
            "ünïcode ✓ \u{1b}[38;5;196mred\u{1b}[m",
        ]
        let many = (1...12).map { "line \($0)" }.joined(separator: "\n")
        var cases: [SharedAnswers.Case] = raw.map {
            SharedAnswers.Case(["raw": $0, "maxLines": CILog.maxLines, "maxBytes": CILog.maxBytes], CILog.tail($0))
        }
        for (lines, bytes) in [(5, 24_000), (12, 24_000), (5, 10), (200, 3), (0, 100)] {
            cases.append(SharedAnswers.Case(["raw": many, "maxLines": lines, "maxBytes": bytes], CILog.tail(many, maxLines: lines, maxBytes: bytes)))
        }
        cases.append(SharedAnswers.Case(["raw": "ççççç", "maxLines": 200, "maxBytes": 3], CILog.tail("ççççç", maxLines: 200, maxBytes: 3)))
        SharedAnswers.check("github", "ci-log", cases)
        SharedAnswers.check(
            "github", "ci-log-arguments",
            [(7, 70), (7, NSNull())].map { (run: Int, job: Any) in
                SharedAnswers.Case(
                    ["run": run, "job": job],
                    ["log": CILog.arguments(run: run, job: job as? Int), "workflowPath": CILog.workflowPathArguments(run: run)])
            })
    }

    func testGhMessage() {
        let errors = [
            "To get started with GitHub CLI, please run:  gh auth login",
            "You are not logged into any GitHub hosts.",
            "failed to run git: fatal: no git remotes found",
            "none of the git remotes configured for this repository point to a known GitHub host.",
            "no pull requests found for branch \"x\"",
            "  \n",
            "",
            "  HTTP 502: Bad Gateway \n",
        ]
        SharedAnswers.check("github", "gh-message", errors.map { SharedAnswers.Case(["stderr": $0], GitHub.message(for: $0)) })
    }
}
