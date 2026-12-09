import Foundation

/// A pull request as the worktree list and title bar show it: from one
/// `gh pr list --json …` per repository.
package struct PullRequestSummary: Equatable {
    package enum State: Equatable {
        case open, draft, merged, closed
    }

    package let number: Int
    package let title: String
    package let branch: String
    package let state: State
    package let url: URL?
    package let checks: CheckSummary
    /// The head commit — a merged PR's says which commit was merged.
    package var headOid: String? = nil
    /// Who opened it (a login).
    package var author: String? = nil
    /// GitHub's verdict over its reviews, nil where none is required or read.
    package var reviewDecision: ReviewDecision? = nil
    /// Whether it merges cleanly; GitHub works it out lazily, so `unknown` is common.
    package var mergeable: Mergeable? = nil
    /// The people asked to review it (logins) — a team asked is not a person.
    package var reviewRequested: [String] = []
    /// From a fork (unknown counts as one): checked out detached through
    /// `gh`, never as a branch of this repository (GIT-G12).
    package var crossRepository = true
    /// The branch it goes into (`baseRefName`): a stacked branch's is the
    /// branch below it (`BranchStacks`). Nil where gh didn't say.
    package var base: String? = nil

    package enum ReviewDecision: String, Equatable {
        case approved = "APPROVED", changesRequested = "CHANGES_REQUESTED", reviewRequired = "REVIEW_REQUIRED"
    }

    package enum Mergeable: String, Equatable {
        case mergeable = "MERGEABLE", conflicting = "CONFLICTING", unknown = "UNKNOWN"
    }

    /// `gh pr list` fields this parses. The review and merge fields come in
    /// the same call (GIT-G4): nothing more is asked a row.
    package static let listFields =
        "number,title,headRefName,headRefOid,isCrossRepository,baseRefName,state,isDraft,url,statusCheckRollup,author,reviewDecision,reviewRequests,mergeable"

    /// Somebody asked `login` to review it.
    package func asks(_ login: String?) -> Bool {
        guard let login else { return false }
        return reviewRequested.contains { $0.caseInsensitiveCompare(login) == .orderedSame }
    }

    /// The Pull Requests list's three groups, in this order, each newest
    /// first: those asking you for a review, yours, the rest. Without a
    /// login (gh's user unread), one unnamed group. Pure.
    package static func grouped(_ list: [PullRequestSummary], me: String?) -> [(title: String?, pullRequests: [PullRequestSummary])] {
        let sorted = list.sorted { $0.number > $1.number }
        guard let me else { return sorted.isEmpty ? [] : [(nil, sorted)] }
        let mine = { (pr: PullRequestSummary) in pr.author?.caseInsensitiveCompare(me) == .orderedSame }
        let asked = sorted.filter { $0.asks(me) && !mine($0) }
        let yours = sorted.filter(mine)
        let others = sorted.filter { !mine($0) && !$0.asks(me) }
        return [("Needs your review", asked), ("Yours", yours), ("Others", others)].filter { !$0.1.isEmpty }.map { ($0.0, $0.1) }
    }

    /// Two lists as one, each pull request once (the first list's), newest first.
    package static func merged(_ first: [PullRequestSummary], _ second: [PullRequestSummary]) -> [PullRequestSummary] {
        var seen = Set<Int>()
        return (first + second).filter { seen.insert($0.number).inserted }.sorted { $0.number > $1.number }
    }

    /// The pull request to show per head branch: an open one over a
    /// merged or closed one, then the newest (gh lists newest first).
    package static func byBranch(_ list: [PullRequestSummary]) -> [String: PullRequestSummary] {
        var result: [String: PullRequestSummary] = [:]
        for pr in list {
            guard let existing = result[pr.branch] else {
                result[pr.branch] = pr
                continue
            }
            let isLive = pr.state == .open || pr.state == .draft
            let existingLive = existing.state == .open || existing.state == .draft
            if isLive, !existingLive { result[pr.branch] = pr }
        }
        return result
    }

    package static func parseList(_ data: Data) throws -> [PullRequestSummary] {
        try JSONDecoder().decode([GH.PullRequest].self, from: data).map(\.summary)
    }
}

/// Where CI stands, from a status check rollup.
package struct CheckSummary: Equatable {
    package var passed = 0
    package var failed = 0
    package var pending = 0
    /// The ones that failed, as the rollup listed them: what a tab's CI
    /// mark names, and what Ask an Agent to Fix It reads the logs of.
    package var failing: [Check] = []
    package var total: Int { passed + failed + pending }

    package enum Overall { case none, passing, failing, pending }

    /// Failing as soon as one fails; pending while any runs; else passing.
    package var overall: Overall {
        if failed > 0 { return .failing }
        if pending > 0 { return .pending }
        return passed > 0 ? .passing : .none
    }

    package init(passed: Int = 0, failed: Int = 0, pending: Int = 0) {
        self.passed = passed
        self.failed = failed
        self.pending = pending
    }

    package init(_ checks: [Check]) {
        for check in checks {
            switch check.state {
            case .success: passed += 1
            case .failure:
                failed += 1
                failing.append(check)
            case .pending: pending += 1
            case .skipped: break
            }
        }
    }
}

/// One CI check: a GitHub Actions job (CheckRun) or a commit status
/// (StatusContext) — gh's rollup mixes both.
package struct Check: Equatable, Identifiable {
    package enum State: Equatable { case success, failure, pending, skipped }

    package let name: String
    package let state: State
    package let url: URL?
    /// The workflow a GitHub Actions job is of (`CI`); nil for a status.
    package var workflow: String? = nil
    package var id: String { name }

    package init(name: String, state: State, url: URL?, workflow: String? = nil) {
        self.name = name
        self.state = state
        self.url = url
        self.workflow = workflow
    }

    /// A GitHub Actions job's run and job, from its URL
    /// (`…/actions/runs/<run>/job/<job>`): what its log and a re-run are
    /// asked by. Nil for another CI's status. Pure.
    package var actionsJob: (run: Int, job: Int?)? {
        guard let url else { return nil }
        let parts = url.path.split(separator: "/").map(String.init)
        guard let runs = parts.firstIndex(of: "runs"), runs > 0, parts[runs - 1] == "actions", runs + 1 < parts.count,
            let run = Int(parts[runs + 1])
        else { return nil }
        let job = parts.firstIndex(of: "job").flatMap { $0 + 1 < parts.count ? Int(parts[$0 + 1]) : nil }
        return (run, job)
    }
}

/// Everything the Pull Request pane shows.
package struct PullRequestDetail: Equatable {
    package let summary: PullRequestSummary
    package let body: String
    package let author: String
    package let base: String
    package let additions: Int
    package let deletions: Int
    package let changedFiles: Int
    package let checks: [Check]
    /// Comments and review summaries, oldest first.
    package let conversation: [ConversationItem]
    /// From a fork (unknown counts as one): its branch's name says nothing
    /// of this repository's branches.
    package var crossRepository = true

    package static let viewFields =
        "number,title,headRefName,headRefOid,isCrossRepository,baseRefName,state,isDraft,url,statusCheckRollup,body,author,additions,deletions,changedFiles,comments,reviews"

    package static func parse(_ data: Data) throws -> PullRequestDetail {
        let pr = try JSONDecoder().decode(GH.PullRequest.self, from: data)
        let comments = (pr.comments ?? []).map {
            ConversationItem(id: $0.id, author: $0.author?.login ?? "ghost", body: $0.body, date: GH.date($0.createdAt), kind: .comment, url: $0.url.flatMap(URL.init))
        }
        // A review with neither text nor a verdict (only inline comments)
        // is shown by its threads, not as an empty entry.
        let reviews = (pr.reviews ?? []).compactMap { review -> ConversationItem? in
            let verdict = ConversationItem.Kind.review(review.state ?? "COMMENTED")
            guard !review.body.isEmpty || review.state == "APPROVED" || review.state == "CHANGES_REQUESTED" else { return nil }
            return ConversationItem(
                id: review.id, author: review.author?.login ?? "ghost", body: review.body, date: GH.date(review.submittedAt), kind: verdict,
                url: nil)
        }
        return PullRequestDetail(
            summary: pr.summary, body: pr.body ?? "", author: pr.author?.login ?? "ghost", base: pr.baseRefName ?? "",
            additions: pr.additions ?? 0, deletions: pr.deletions ?? 0, changedFiles: pr.changedFiles ?? 0,
            checks: (pr.statusCheckRollup ?? []).map(\.check),
            conversation: (comments + reviews).sorted { ($0.date ?? .distantPast) < ($1.date ?? .distantPast) },
            crossRepository: pr.isCrossRepository ?? true)
    }
}

package struct ConversationItem: Equatable, Identifiable {
    package enum Kind: Equatable {
        case comment
        /// APPROVED, CHANGES_REQUESTED, COMMENTED, …
        case review(String)
    }

    package let id: String
    package let author: String
    package let body: String
    package let date: Date?
    package let kind: Kind
    package let url: URL?
}

/// Inline review comments on one line of one file: a root and its replies.
package struct ReviewThread: Equatable, Identifiable {
    package struct Comment: Equatable, Identifiable {
        package let id: Int
        package let author: String
        package let body: String
        package let date: Date?
    }

    /// The root comment's id — what a reply goes to.
    package let id: Int
    package let path: String
    /// Nil when the line is no longer in the diff (outdated).
    package let line: Int?
    /// The last lines of the diff hunk the thread is on.
    package let context: [String]
    package let comments: [Comment]
    package let url: URL?
    /// Which side of the diff `line` counts on: the new file's (RIGHT) or
    /// the old one's (LEFT, a removed line's).
    package var side: ReviewSide = .right

    /// `gh api repos/{owner}/{repo}/pulls/N/comments --paginate` → threads,
    /// by file then line. Pages come back as concatenated arrays.
    package static func parse(_ data: Data) throws -> [ReviewThread] {
        let comments = try GH.decodePages([GH.ReviewComment].self, from: data).flatMap { $0 }
        var threads: [Int: [GH.ReviewComment]] = [:]
        var order: [Int] = []
        for comment in comments {
            let root = comment.in_reply_to_id ?? comment.id
            if threads[root] == nil { order.append(root) }
            threads[root, default: []].append(comment)
        }
        return order.compactMap { rootID -> ReviewThread? in
            guard let all = threads[rootID], let root = all.first(where: { $0.id == rootID }) ?? all.first else { return nil }
            let hunk = (root.diff_hunk ?? "").split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
            return ReviewThread(
                id: rootID, path: root.path ?? "", line: root.line, context: Array(hunk.suffix(4)),
                comments: all.map { Comment(id: $0.id, author: $0.user?.login ?? "ghost", body: $0.body, date: GH.date($0.created_at)) },
                url: root.html_url.flatMap(URL.init), side: root.side == "LEFT" ? .left : .right)
        }
        .sorted { ($0.path, $0.line ?? 0) < ($1.path, $1.line ?? 0) }
    }
}

/// gh's JSON, as decoded. Only what Overterm reads.
package enum GH {
    package struct Login: Decodable { package let login: String }

    /// A review request's reviewer: a user (`login`) or a team (`name`, `slug`).
    package struct ReviewRequest: Decodable {
        package let login: String?
    }

    package struct RollupItem: Decodable {
        // CheckRun
        package let name: String?
        package let status: String?
        package let conclusion: String?
        package let detailsUrl: String?
        package let workflowName: String?
        // StatusContext
        package let context: String?
        package let state: String?
        package let targetUrl: String?

        package var check: Check {
            let state: Check.State
            if let conclusion, !conclusion.isEmpty {
                switch conclusion {
                case "SUCCESS": state = .success
                case "SKIPPED", "NEUTRAL": state = .skipped
                default: state = .failure  // FAILURE, CANCELLED, TIMED_OUT, ACTION_REQUIRED, STARTUP_FAILURE, STALE
                }
            } else if let status, status != "COMPLETED" {
                state = .pending  // QUEUED, IN_PROGRESS, WAITING, PENDING
            } else {
                switch self.state {
                case "SUCCESS": state = .success
                case "PENDING", "EXPECTED": state = .pending
                case nil: state = .pending
                default: state = .failure  // FAILURE, ERROR
                }
            }
            return Check(
                name: name ?? context ?? "check", state: state, url: (detailsUrl ?? targetUrl).flatMap(URL.init),
                workflow: workflowName.flatMap { $0.isEmpty ? nil : $0 })
        }
    }

    package struct Comment: Decodable {
        package let id: String
        package let author: Login?
        package let body: String
        package let createdAt: String?
        package let url: String?
    }

    package struct Review: Decodable {
        package let id: String
        package let author: Login?
        package let body: String
        package let state: String?
        package let submittedAt: String?
    }

    package struct PullRequest: Decodable {
        package let number: Int
        package let title: String
        package let headRefName: String
        package let headRefOid: String?
        package let isCrossRepository: Bool?
        package let state: String
        package let isDraft: Bool?
        package let url: String?
        package let statusCheckRollup: [RollupItem]?
        package let baseRefName: String?
        package let body: String?
        package let author: Login?
        package let additions: Int?
        package let deletions: Int?
        package let changedFiles: Int?
        package let comments: [Comment]?
        package let reviews: [Review]?
        package var reviewDecision: String? = nil
        package var reviewRequests: [ReviewRequest]? = nil
        package var mergeable: String? = nil

        package var summary: PullRequestSummary {
            let prState: PullRequestSummary.State =
                switch state {
                case "MERGED": .merged
                case "CLOSED": .closed
                default: isDraft == true ? .draft : .open
                }
            var summary = PullRequestSummary(
                number: number, title: title, branch: headRefName, state: prState, url: url.flatMap(URL.init),
                checks: CheckSummary((statusCheckRollup ?? []).map(\.check)), headOid: headRefOid)
            summary.author = author?.login
            summary.reviewDecision = reviewDecision.flatMap(PullRequestSummary.ReviewDecision.init(rawValue:))
            summary.mergeable = mergeable.flatMap(PullRequestSummary.Mergeable.init(rawValue:))
            summary.reviewRequested = (reviewRequests ?? []).compactMap(\.login)
            summary.crossRepository = isCrossRepository ?? true
            summary.base = baseRefName.flatMap { $0.isEmpty ? nil : $0 }
            return summary
        }
    }

    package struct ReviewComment: Decodable {
        package let id: Int
        package let in_reply_to_id: Int?
        package let path: String?
        package let line: Int?
        package let body: String
        package let user: Login?
        package let created_at: String?
        package let html_url: String?
        package let diff_hunk: String?
        package var side: String? = nil
    }

    /// `--paginate` prints one JSON array per page, back to back.
    package static func decodePages<T: Decodable>(_ type: T.Type, from data: Data) throws -> [T] {
        var pages: [T] = []
        var rest = data[...]
        while let start = rest.firstIndex(where: { !($0 == 0x20 || $0 == 0x0A || $0 == 0x0D || $0 == 0x09) }) {
            rest = rest[start...]
            let end = try endOfValue(in: rest)
            pages.append(try JSONDecoder().decode(T.self, from: Data(rest[rest.startIndex..<end])))
            rest = rest[end...]
        }
        return pages
    }

    /// Where the JSON value starting at `data`'s start ends (strings and
    /// escapes respected).
    private static func endOfValue(in data: Data.SubSequence) throws -> Data.Index {
        var depth = 0
        var inString = false
        var escaped = false
        var index = data.startIndex
        while index < data.endIndex {
            let byte = data[index]
            if inString {
                if escaped {
                    escaped = false
                } else if byte == 0x5C {
                    escaped = true
                } else if byte == 0x22 {
                    inString = false
                }
            } else {
                switch byte {
                case 0x22: inString = true
                case 0x5B, 0x7B: depth += 1
                case 0x5D, 0x7D:
                    depth -= 1
                    if depth == 0 { return data.index(after: index) }
                default: break
                }
            }
            index = data.index(after: index)
        }
        throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "unterminated JSON"))
    }

    package static func date(_ string: String?) -> Date? {
        string.flatMap { ISO8601DateFormatter().date(from: $0) }
    }
}
