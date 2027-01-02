import XCTest

@testable import OvertermCore

/// The cross-repository pull request inbox, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): where it looks, the one `gh api
/// graphql` call, the answer's rows and what each says, and which rows are
/// unread. Every repository, login and id here is made up.
final class GitHubInboxAnswerTests: XCTestCase {
    func testScope() {
        let cases: [(String, [String], [String])] = [
            ("all", [], []),
            ("checkouts", [], ["acme/shop", "ACME/Shop", "not a repo", "acme/.", "acme/web.app", "-bad/x", "a/b/c"]),
            ("checkouts", [], ["nope"]),
            ("orgs", [" acme ", "Acme", "bad org", "-x", String(repeating: "a", count: 40), "ok-1"], []),
            ("orgs", [], ["acme/shop"]),
            ("anything", ["acme"], ["acme/shop"]),
        ]
        SharedAnswers.check(
            "github", "inbox-scope",
            cases.map { setting, organizations, checkouts in
                let scope = PullRequestInbox.Scope.from(setting: setting, organizations: organizations, checkouts: checkouts)
                return SharedAnswers.Case(
                    ["setting": setting, "organizations": organizations, "checkouts": checkouts],
                    [
                        "qualifiers": scope.qualifiers ?? NSNull(), "said": scope.said, "nothingToAsk": scope.nothingToAsk ?? NSNull(),
                        "arguments": PullRequestInbox.arguments(scope: scope) ?? NSNull(),
                    ] as [String: Any])
            })
        let names = [
            "acme", "acme/shop", "a-b/c_d.e", "-acme", "ac me", "çay", "acme/..", "acme/", "/shop", String(repeating: "x", count: 39),
            "acme/" + String(repeating: "r", count: 101), "",
        ]
        SharedAnswers.check(
            "github", "inbox-names",
            names.map {
                SharedAnswers.Case(["name": $0], ["isOwner": PullRequestInbox.isOwner($0), "isRepository": PullRequestInbox.isRepository($0)])
            })
    }

    static func json(_ row: PullRequestInboxRow, _ seen: PullRequestInboxSeen) -> [String: Any] {
        [
            "id": row.id, "repository": row.repository, "number": row.number, "title": row.title, "author": row.author,
            "url": row.url?.absoluteString ?? NSNull(), "isDraft": row.isDraft, "updatedAt": row.updatedAt,
            "reviewDecision": row.reviewDecision?.rawValue ?? NSNull(), "ci": row.ci.rawValue, "mergeable": row.mergeable?.rawValue ?? NSNull(),
            "mergeState": row.mergeState ?? NSNull(), "branch": row.branch, "crossRepository": row.crossRepository,
            "reasons": row.reasons.sorted().map(\.rawValue), "section": row.section.rawValue, "why": row.why, "reviewSaid": row.reviewSaid,
            "mergeableSaid": row.mergeableSaid, "standing": row.standing, "isBlocked": row.isBlocked, "said": row.said(unread: true),
            "saidRead": row.said(unread: false), "unread": seen.isUnread(row),
        ]
    }

    static let answer = #"""
        {"data":{"viewer":{"login":"ayla"},
          "review":{"issueCount":3,"nodes":[
            {"id":"PR_1","number":12,"title":"Fix login","url":"https://github.com/acme/shop/pull/12","isDraft":false,"updatedAt":"2026-09-20T10:00:00Z",
             "headRefName":"fix/login","isCrossRepository":false,"repository":{"nameWithOwner":"acme/shop"},"author":{"login":"deniz"},
             "reviewDecision":"REVIEW_REQUIRED","mergeable":"MERGEABLE","mergeStateStatus":"BLOCKED",
             "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}},
            {},
            {"id":"PR_2","number":3,"title":"Old","isDraft":true,"updatedAt":"2026-09-19T10:00:00Z","repository":{"nameWithOwner":"acme/web"},
             "commits":{"nodes":[null]}}]},
          "mine":{"issueCount":2,"nodes":[
            {"id":"PR_3","number":40,"title":"Mine","updatedAt":"2026-09-21T10:00:00Z","repository":{"nameWithOwner":"ayla/tools"},"author":{"login":"ayla"},
             "reviewDecision":"APPROVED","mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}},
            {"id":"PR_4","number":41,"title":"Conflicted","updatedAt":"2026-09-21T09:00:00Z","repository":{"nameWithOwner":"ayla/tools"},"author":null,
             "mergeable":"CONFLICTING","commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}}]},
          "mentioned":{"issueCount":1,"nodes":[
            {"id":"PR_1","number":12,"title":"Fix login","updatedAt":"2026-09-20T10:00:00Z","repository":{"nameWithOwner":"acme/shop"}},
            {"id":"PR_5","number":7,"title":"Behind","updatedAt":"not a date","repository":{"nameWithOwner":"acme/api"},"mergeStateStatus":"BEHIND",
             "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"PENDING"}}}]}},
            {"id":"PR_6","number":8,"title":"Changes","updatedAt":"2026-09-18T10:00:00Z","repository":{"nameWithOwner":"acme/api"},
             "reviewDecision":"CHANGES_REQUESTED","commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"ERROR"}}}]}},
            {"id":"PR_7","number":9,"title":"Running","updatedAt":"2026-09-18T10:00:00Z","repository":{"nameWithOwner":"acme/api"},
             "mergeStateStatus":"BLOCKED","commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"EXPECTED"}}}]}},
            {"id":"PR_8","number":10,"title":"Running too","updatedAt":"2026-09-18T10:00:00Z","repository":{"nameWithOwner":"acme/api"},
             "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"PENDING"}}}]}}]},
          "assigned":null}}
        """#

    func testAnswer() {
        let seen = PullRequestInboxSeen(seen: ["PR_1": "2026-09-20T10:00:00Z", "PR_3": "2026-09-21T09:00:00Z", "PR_5": "not a date", "PR_6": "garbage"])
        let outputs = [
            Self.answer,
            #"{"errors":[{"message":"Bad credentials"},{"message":null},{"message":"Again"}]}"#,
            #"{"data":null}"#,
            #"{"data":{}}"#,
            #"{"data":{"review":{"nodes":null,"issueCount":null}}}"#,
            #"{"data":{"review":{"nodes":[{"id":"x","number":"1","repository":{"nameWithOwner":"a/b"},"updatedAt":"2026-01-01T00:00:00Z"}]}}}"#,
            #"{"data":{"assigned":{"issueCount":0,"nodes":[{"id":"x","number":1,"title":null,"url":"","repository":{"nameWithOwner":"a/b"},"updatedAt":"2026-01-01T00:00:00Z"}]}}}"#,
            "[]",
            "",
        ]
        SharedAnswers.check(
            "github", "inbox",
            outputs.map { output in
                do {
                    let answer = try PullRequestInbox.parse(Data(output.utf8))
                    return SharedAnswers.Case(
                        ["output": output],
                        [
                            "viewer": answer.viewer ?? NSNull(), "truncated": answer.truncated.map(\.rawValue),
                            "rows": answer.rows.map { Self.json($0, seen) },
                        ] as [String: Any])
                } catch PullRequestInbox.ParseError.graphQL(let message) {
                    return SharedAnswers.Case(["output": output], ["error": message])
                } catch {
                    return SharedAnswers.Case(["output": output], NSNull())
                }
            })
    }

    func testSeen() {
        let rows = (try? PullRequestInbox.parse(Data(Self.answer.utf8)))?.rows ?? []
        var seen = PullRequestInboxSeen(seen: ["PR_9": "2026-01-01T00:00:00Z"])
        seen.look(at: Array(rows.prefix(2)))
        let files = [
            #"{"seen":{"PR_1":"2026-09-20T10:00:00Z"}}"#, #"{"seen":{}}"#, "{}", "not json", #"{"seen":{"a":1}}"#, "",
        ]
        SharedAnswers.check(
            "github", "inbox-seen",
            files.map { file in
                let decoded = PullRequestInboxSeen.decoded(file.isEmpty ? nil : Data(file.utf8))
                return SharedAnswers.Case(
                    ["file": file], ["seen": decoded.seen, "unread": rows.map { decoded.isUnread($0) }])
            } + [
                SharedAnswers.Case(
                    ["file": "looked"],
                    ["seen": seen.seen, "unread": rows.map { seen.isUnread($0) }, "encoded": String(decoding: seen.encoded() ?? Data(), as: UTF8.self)])
            ])
    }
}
