import Foundation

/// The cross-repository pull request inbox: what awaits your review, your
/// own pull requests and where they stand, what mentions or is assigned to
/// you — across every repository, through `gh`. One GraphQL query asks all
/// of it at once (`arguments`): four aliased searches, never a call a row
/// or a repository. Pure: the query, its scope, the answer's rows, and
/// which rows are unread since you last looked (`PullRequestInboxSeen`).
package enum PullRequestInbox {
    /// Why a pull request is in the inbox. A row can be there for several.
    package enum Reason: String, CaseIterable, Sendable, Comparable {
        case reviewRequested, authored, mentioned, assigned

        /// The search's alias in the query.
        package var alias: String {
            switch self {
            case .reviewRequested: "review"
            case .authored: "mine"
            case .mentioned: "mentioned"
            case .assigned: "assigned"
            }
        }

        /// GitHub's qualifier: `review-requested:@me` counts a team of
        /// yours asked, not only you by name.
        package var qualifier: String {
            switch self {
            case .reviewRequested: "review-requested:@me"
            case .authored: "author:@me"
            case .mentioned: "mentions:@me"
            case .assigned: "assignee:@me"
            }
        }

        package var said: String {
            switch self {
            case .reviewRequested: "Review requested"
            case .authored: "Yours"
            case .mentioned: "Mentioned"
            case .assigned: "Assigned"
            }
        }

        package static func < (lhs: Reason, rhs: Reason) -> Bool {
            allCases.firstIndex(of: lhs)! < allCases.firstIndex(of: rhs)!
        }
    }

    /// Where it looks: all of GitHub, the open checkouts' repositories, or
    /// the organisations listed in Settings.
    package enum Scope: Equatable, Sendable {
        case all
        /// `owner/name`s.
        case repositories([String])
        case organizations([String])

        /// From the settings' words (`general.prInboxScope`, `general.prInboxOrgs`)
        /// and the open checkouts' repositories.
        package static func from(setting: String, organizations: [String], checkouts: [String]) -> Scope {
            switch setting {
            case "checkouts": .repositories(checkouts)
            case "orgs": .organizations(organizations)
            default: .all
            }
        }

        /// The search qualifiers it adds, nil when it can't ask anything
        /// (no checkout with a GitHub remote, no organisation listed). A
        /// name that isn't GitHub's shape is left out, never put in a query.
        package var qualifiers: String? {
            switch self {
            case .all: return ""
            case .repositories(let names):
                let valid = Self.unique(names.filter(PullRequestInbox.isRepository))
                return valid.isEmpty ? nil : valid.map { "repo:" + $0 }.joined(separator: " ")
            case .organizations(let names):
                let valid = Self.unique(names.map { $0.trimmingCharacters(in: .whitespaces) }.filter(PullRequestInbox.isOwner))
                return valid.isEmpty ? nil : valid.map { "org:" + $0 }.joined(separator: " ")
            }
        }

        /// Said in the page's header.
        package var said: String {
            switch self {
            case .all: "all of GitHub"
            case .repositories(let names):
                names.isEmpty ? "the open checkouts' repositories (none)" : "the open checkouts' \(names.count) repositor\(names.count == 1 ? "y" : "ies")"
            case .organizations(let names): names.isEmpty ? "the organisations listed (none)" : names.joined(separator: ", ")
            }
        }

        /// Why nothing is asked, when it isn't.
        package var nothingToAsk: String? {
            guard qualifiers == nil else { return nil }
            switch self {
            case .all: return nil
            case .repositories: return "No open checkout has a GitHub remote: open a tab in one, or widen the inbox in Settings ▸ General."
            case .organizations: return "No organisation is listed for the inbox: add one in Settings ▸ General ▸ Pull Requests."
            }
        }

        private static func unique(_ names: [String]) -> [String] {
            var seen = Set<String>()
            return names.filter { seen.insert($0.lowercased()).inserted }
        }
    }

    /// An owner (user or organisation) as GitHub allows it.
    package static func isOwner(_ name: String) -> Bool {
        !name.isEmpty && name.count <= 39 && !name.hasPrefix("-") && name.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
    }

    /// `owner/name`, each part GitHub's shape.
    package static func isRepository(_ name: String) -> Bool {
        let parts = name.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, isOwner(String(parts[0])) else { return false }
        let repo = parts[1]
        return !repo.isEmpty && repo.count <= 100 && repo != "." && repo != ".."
            && repo.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || "-_.".contains($0)) }
    }

    /// Rows each search returns at most; GitHub's own cap is 100.
    package static let perSearch = 50

    /// The one query: the viewer, then a search a reason.
    package static let query: String = {
        let searches = Reason.allCases.map { reason in
            "  \(reason.alias): search(type: ISSUE, query: $\(reason.alias), first: \(perSearch)) { issueCount nodes { ...inboxPullRequest } }"
        }
        let variables = Reason.allCases.map { "$\($0.alias): String!" }.joined(separator: ", ")
        return """
            query PullRequestInbox(\(variables)) {
              viewer { login }
            \(searches.joined(separator: "\n"))
            }
            fragment inboxPullRequest on PullRequest {
              id number title url isDraft updatedAt headRefName isCrossRepository
              repository { nameWithOwner }
              author { login }
              reviewDecision mergeable mergeStateStatus
              commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
            }
            """
    }()

    /// One search's words: open pull requests for the reason, in the scope,
    /// newest change first.
    package static func search(_ reason: Reason, qualifiers: String) -> String {
        (["is:pr", "is:open", "archived:false", reason.qualifier] + (qualifiers.isEmpty ? [] : [qualifiers]) + ["sort:updated-desc"])
            .joined(separator: " ")
    }

    /// `gh`'s arguments for the whole inbox — one call; nil when the scope
    /// asks nothing.
    package static func arguments(scope: Scope) -> [String]? {
        guard let qualifiers = scope.qualifiers else { return nil }
        var arguments = [
            "api", "graphql",
            // mergeStateStatus (blocked, behind) is behind GitHub's preview header.
            "-H", "Accept: application/vnd.github.merge-info-preview+json",
            "-f", "query=" + query,
        ]
        for reason in Reason.allCases { arguments += ["-f", "\(reason.alias)=" + search(reason, qualifiers: qualifiers)] }
        return arguments
    }

    /// What one answer says.
    package struct Answer: Equatable, Sendable {
        package var viewer: String?
        package var rows: [PullRequestInboxRow]
        /// Searches that matched more than they returned, by reason.
        package var truncated: [Reason] = []
    }

    package enum ParseError: LocalizedError, Equatable {
        case graphQL(String)

        package var errorDescription: String? {
            switch self {
            case .graphQL(let message): message
            }
        }
    }

    /// The answer, as rows: each pull request once with every reason it
    /// came for, review first, then yours, then the rest — each newest
    /// change first.
    package static func parse(_ data: Data) throws -> Answer {
        let answer = try JSONDecoder().decode(Wire.Answer.self, from: data)
        guard let body = answer.data else {
            throw ParseError.graphQL(answer.errors?.compactMap(\.message).joined(separator: " ") ?? "GitHub's answer had no data.")
        }
        var byID: [String: PullRequestInboxRow] = [:]
        var order: [String] = []
        var truncated: [Reason] = []
        for reason in Reason.allCases {
            guard let search = body.search(reason) else { continue }
            let nodes = search.nodes ?? []
            if (search.issueCount ?? 0) > nodes.count { truncated.append(reason) }
            for node in nodes {
                guard let node, let row = node.row(reason) else { continue }
                if byID[row.id] == nil {
                    order.append(row.id)
                    byID[row.id] = row
                } else {
                    byID[row.id]?.reasons.insert(reason)
                }
            }
        }
        return Answer(viewer: body.viewer?.login, rows: sorted(order.compactMap { byID[$0] }), truncated: truncated)
    }

    /// Review first, then yours, then mentioned or assigned; each newest change first.
    package static func sorted(_ rows: [PullRequestInboxRow]) -> [PullRequestInboxRow] {
        rows.enumerated()
            .sorted { a, b in
                if a.element.section != b.element.section { return a.element.section < b.element.section }
                if a.element.updated != b.element.updated { return a.element.updated > b.element.updated }
                return a.offset < b.offset
            }
            .map(\.element)
    }

    /// GitHub's JSON, as decoded: only what a row reads.
    enum Wire {
        struct Answer: Decodable {
            let data: Body?
            let errors: [Message]?
        }

        struct Message: Decodable { let message: String? }

        struct Body: Decodable {
            let viewer: Login?
            let review: Search?
            let mine: Search?
            let mentioned: Search?
            let assigned: Search?

            func search(_ reason: Reason) -> Search? {
                switch reason {
                case .reviewRequested: review
                case .authored: mine
                case .mentioned: mentioned
                case .assigned: assigned
                }
            }
        }

        struct Login: Decodable { let login: String? }

        struct Search: Decodable {
            let issueCount: Int?
            let nodes: [Node?]?
        }

        struct Node: Decodable {
            let id: String?
            let number: Int?
            let title: String?
            let url: String?
            let isDraft: Bool?
            let updatedAt: String?
            let headRefName: String?
            let isCrossRepository: Bool?
            let repository: Repository?
            let author: Login?
            let reviewDecision: String?
            let mergeable: String?
            let mergeStateStatus: String?
            let commits: Commits?

            struct Repository: Decodable { let nameWithOwner: String? }
            struct Commits: Decodable { let nodes: [CommitNode?]? }
            struct CommitNode: Decodable { let commit: Commit? }
            struct Commit: Decodable { let statusCheckRollup: Rollup? }
            struct Rollup: Decodable { let state: String? }

            /// Nil for a node that isn't a pull request (an issue's `{}`).
            func row(_ reason: Reason) -> PullRequestInboxRow? {
                guard let id, let number, let repository = repository?.nameWithOwner, let updatedAt else { return nil }
                let rollup = commits?.nodes?.last??.commit?.statusCheckRollup?.state
                return PullRequestInboxRow(
                    id: id, repository: repository, number: number, title: title ?? "", author: author?.login ?? "ghost",
                    url: url.flatMap(URL.init(string:)), isDraft: isDraft ?? false, updatedAt: updatedAt,
                    reviewDecision: reviewDecision.flatMap(PullRequestSummary.ReviewDecision.init(rawValue:)),
                    ci: PullRequestInboxRow.CI(rollup: rollup),
                    mergeable: mergeable.flatMap(PullRequestSummary.Mergeable.init(rawValue:)), mergeState: mergeStateStatus,
                    branch: headRefName ?? "", crossRepository: isCrossRepository ?? true, reasons: [reason])
            }
        }
    }
}

/// One pull request of the inbox.
package struct PullRequestInboxRow: Equatable, Identifiable, Sendable {
    /// Its CI, from the head commit's rollup.
    package enum CI: String, Equatable, Sendable {
        case passing, failing, pending, none

        init(rollup: String?) {
            switch rollup {
            case "SUCCESS": self = .passing
            case "FAILURE", "ERROR": self = .failing
            case "PENDING", "EXPECTED": self = .pending
            default: self = .none
            }
        }

        package var said: String {
            switch self {
            case .passing: "Passing"
            case .failing: "Failing"
            case .pending: "Running"
            case .none: "—"
            }
        }
    }

    /// GitHub's node id: what "last looked" is kept by.
    package var id: String
    /// `owner/name`.
    package var repository: String
    package var number: Int
    package var title: String
    package var author: String
    package var url: URL?
    package var isDraft: Bool
    /// GitHub's `updatedAt`, as it said it (ISO 8601).
    package var updatedAt: String
    package var reviewDecision: PullRequestSummary.ReviewDecision?
    package var ci: CI
    package var mergeable: PullRequestSummary.Mergeable?
    /// `mergeStateStatus`: BLOCKED, BEHIND, CLEAN, DIRTY, UNSTABLE…
    package var mergeState: String?
    /// Its head branch, for Check Out in a New Worktree.
    package var branch: String
    package var crossRepository: Bool
    package var reasons: Set<PullRequestInbox.Reason>

    package init(
        id: String, repository: String, number: Int, title: String, author: String, url: URL?, isDraft: Bool, updatedAt: String,
        reviewDecision: PullRequestSummary.ReviewDecision?, ci: CI, mergeable: PullRequestSummary.Mergeable?, mergeState: String?,
        branch: String, crossRepository: Bool, reasons: Set<PullRequestInbox.Reason>
    ) {
        self.id = id
        self.repository = repository
        self.number = number
        self.title = title
        self.author = author
        self.url = url
        self.isDraft = isDraft
        self.updatedAt = updatedAt
        self.reviewDecision = reviewDecision
        self.ci = ci
        self.mergeable = mergeable
        self.mergeState = mergeState
        self.branch = branch
        self.crossRepository = crossRepository
        self.reasons = reasons
    }

    package var updated: Date { GH.date(updatedAt) ?? .distantPast }

    /// Its first reason: the group it is listed in.
    package var section: PullRequestInbox.Reason { reasons.min() ?? .mentioned }

    /// The reasons, in order, as words.
    package var why: String { reasons.sorted().map(\.said).joined(separator: ", ") }

    package var reviewSaid: String {
        switch reviewDecision {
        case .approved: "Approved"
        case .changesRequested: "Changes requested"
        case .reviewRequired: "Review required"
        case nil: "—"
        }
    }

    package var mergeableSaid: String {
        switch mergeable {
        case .mergeable: "Yes"
        case .conflicting: "Conflicts"
        case .unknown, nil: "—"
        }
    }

    /// Where a pull request stands, one phrase — what "which of mine are
    /// blocked, failing or ready" asks. Pure.
    package var standing: String {
        if isDraft { return "Draft" }
        if mergeable == .conflicting { return "Conflicts" }
        if ci == .failing { return "CI failing" }
        if reviewDecision == .changesRequested { return "Changes requested" }
        if reviewDecision == .approved, mergeable == .mergeable, ci != .pending, mergeState != "BLOCKED", mergeState != "BEHIND" {
            return "Ready to merge"
        }
        if mergeState == "BEHIND" { return "Behind its base" }
        if mergeState == "BLOCKED" { return reviewDecision == .reviewRequired ? "Waiting for review" : "Blocked" }
        if ci == .pending { return "CI running" }
        if reviewDecision == .reviewRequired { return "Waiting for review" }
        return "Open"
    }

    /// Something stands in its way.
    package var isBlocked: Bool { ["Conflicts", "CI failing", "Changes requested", "Blocked", "Behind its base"].contains(standing) }

    /// What VoiceOver and the scenarios read.
    package func said(unread: Bool) -> String {
        var parts = ["\(repository) #\(number)", title, "by \(author)", why, standing]
        if reviewDecision != nil { parts.append("review: " + reviewSaid.lowercased()) }
        if ci != .none { parts.append("CI " + ci.said.lowercased()) }
        if unread { parts.append("unread") }
        return parts.joined(separator: ", ")
    }
}

/// When you last looked at each pull request: its id and the `updatedAt`
/// it had then — nothing of its content. A row is unread when it was
/// never looked at, or changed since. Pure; kept by the model in
/// Overterm's support folder.
package struct PullRequestInboxSeen: Equatable, Sendable, Codable {
    /// By pull request id, the `updatedAt` looked at.
    package var seen: [String: String] = [:]

    /// The most kept: the oldest looked-at go first.
    package static let limit = 2000

    package init(seen: [String: String] = [:]) { self.seen = seen }

    package func isUnread(_ row: PullRequestInboxRow) -> Bool {
        guard let looked = seen[row.id] else { return true }
        if let then = GH.date(looked), let now = GH.date(row.updatedAt) { return now > then }
        return looked != row.updatedAt
    }

    package mutating func look(at rows: [PullRequestInboxRow]) {
        for row in rows { seen[row.id] = row.updatedAt }
        guard seen.count > Self.limit else { return }
        let kept = seen.sorted { (GH.date($0.value) ?? .distantPast) > (GH.date($1.value) ?? .distantPast) }.prefix(Self.limit)
        seen = Dictionary(uniqueKeysWithValues: kept.map { ($0.key, $0.value) })
    }

    /// The file's bytes, and back. A file that doesn't parse is none.
    package func encoded() -> Data? {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return try? encoder.encode(self)
    }

    package static func decoded(_ data: Data?) -> PullRequestInboxSeen {
        data.flatMap { try? JSONDecoder().decode(PullRequestInboxSeen.self, from: $0) } ?? PullRequestInboxSeen()
    }
}
