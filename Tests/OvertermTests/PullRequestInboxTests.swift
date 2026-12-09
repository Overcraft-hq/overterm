import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermE2E

/// The cross-repository pull request inbox (issue-tracker#62): GitHub's
/// answer as rows, the scope's qualifiers, one call for every row, the
/// unread marks and their file, and nothing read while no window shows it.
/// Against fixtures — never github.com.
@MainActor
final class PullRequestInboxTests: XCTestCase {
    private typealias PR = PullRequestInboxFixture.PR

    private func pr(_ id: String, _ repository: String, _ number: Int, updated: String = "2026-12-01T10:00:00Z") -> PR {
        var pr = PR(id: id, repository: repository, number: number, title: "PR \(number)")
        pr.updatedAt = updated
        return pr
    }

    // MARK: Parsing

    func testTheAnswerBecomesRowsEachOnceWithEveryReasonReviewFirst() throws {
        var older = pr("A", "acme/shop", 1, updated: "2026-11-01T00:00:00Z")
        older.author = "ana"
        let newer = pr("B", "acme/shop", 2, updated: "2026-12-05T00:00:00Z")
        var mine = pr("C", "me/tool", 3, updated: "2026-12-07T00:00:00Z")
        mine.author = "me"
        mine.reviewDecision = "APPROVED"
        mine.mergeState = "CLEAN"
        var assigned = pr("D", "acme/api", 4)
        assigned.ci = "FAILURE"
        assigned.mergeable = "CONFLICTING"
        assigned.reviewDecision = nil
        let data = PullRequestInboxFixture.answer(
            viewer: "me", review: [older, newer], mine: [mine], mentioned: [older], assigned: [assigned], counts: ["review": 60])
        let answer = try PullRequestInbox.parse(data)
        XCTAssertEqual(answer.viewer, "me")
        XCTAssertEqual(answer.rows.map(\.number), [2, 1, 3, 4], "review requests newest first, then yours, then the rest")
        XCTAssertEqual(answer.rows.first { $0.id == "A" }?.reasons, [.reviewRequested, .mentioned], "one row, both reasons")
        XCTAssertEqual(answer.truncated, [.reviewRequested], "more matched than came back")
        let row = try XCTUnwrap(answer.rows.first { $0.id == "C" })
        XCTAssertEqual(row.repository, "me/tool")
        XCTAssertEqual(row.reviewDecision, .approved)
        XCTAssertEqual(row.ci, .passing)
        XCTAssertEqual(row.mergeable, .mergeable)
        XCTAssertEqual(row.standing, "Ready to merge")
        XCTAssertEqual(row.url?.absoluteString, "https://github.com/me/tool/pull/3")
        let blocked = try XCTUnwrap(answer.rows.first { $0.id == "D" })
        XCTAssertEqual(blocked.standing, "Conflicts")
        XCTAssertNil(blocked.reviewDecision)
        XCTAssertEqual(blocked.ci, .failing)
        XCTAssertTrue(blocked.isBlocked)
    }

    func testANodeThatIsNoPullRequestIsLeftOut() throws {
        let json = #"{"data":{"viewer":{"login":"me"},"review":{"issueCount":2,"nodes":[{},null]},"mine":{"issueCount":0,"nodes":[]}}}"#
        let answer = try PullRequestInbox.parse(Data(json.utf8))
        XCTAssertTrue(answer.rows.isEmpty)
    }

    func testGitHubsErrorsAreSaid() {
        let json = #"{"errors":[{"message":"API rate limit exceeded"}]}"#
        XCTAssertThrowsError(try PullRequestInbox.parse(Data(json.utf8))) { error in
            XCTAssertEqual(error.localizedDescription, "API rate limit exceeded")
        }
    }

    func testWhereAPullRequestStands() {
        var row = try! XCTUnwrap(PullRequestInbox.parse(PullRequestInboxFixture.answer(mine: [pr("X", "a/b", 1)])).rows.first)
        XCTAssertEqual(row.standing, "Waiting for review")
        row.ci = .failing
        XCTAssertEqual(row.standing, "CI failing")
        row.ci = .pending
        row.reviewDecision = .changesRequested
        XCTAssertEqual(row.standing, "Changes requested")
        row.isDraft = true
        XCTAssertEqual(row.standing, "Draft")
    }

    // MARK: Scope and batching

    func testTheScopesQualifiers() {
        XCTAssertEqual(PullRequestInbox.Scope.all.qualifiers, "")
        XCTAssertEqual(PullRequestInbox.Scope.repositories(["acme/shop", "Acme/Shop", "x/y"]).qualifiers, "repo:acme/shop repo:x/y")
        XCTAssertEqual(PullRequestInbox.Scope.organizations([" acme ", "acme-labs"]).qualifiers, "org:acme org:acme-labs")
        XCTAssertEqual(
            PullRequestInbox.Scope.repositories(["acme/shop repo:evil/x", "../x", "-x/y"]).qualifiers, nil,
            "a name not GitHub's shape never goes into a query")
        XCTAssertNil(PullRequestInbox.Scope.organizations([]).qualifiers)
        XCTAssertNotNil(PullRequestInbox.Scope.repositories([]).nothingToAsk)
        XCTAssertEqual(PullRequestInbox.Scope.from(setting: "orgs", organizations: ["acme"], checkouts: ["a/b"]), .organizations(["acme"]))
        XCTAssertEqual(PullRequestInbox.Scope.from(setting: "checkouts", organizations: [], checkouts: ["a/b"]), .repositories(["a/b"]))
        XCTAssertEqual(PullRequestInbox.Scope.from(setting: "", organizations: [], checkouts: []), .all)
    }

    func testOneCallAsksEverySearch() throws {
        let arguments = try XCTUnwrap(PullRequestInbox.arguments(scope: .organizations(["acme"])))
        XCTAssertEqual(Array(arguments.prefix(2)), ["api", "graphql"])
        let query = try XCTUnwrap(arguments.first { $0.hasPrefix("query=") })
        for alias in ["review", "mine", "mentioned", "assigned"] {
            XCTAssertTrue(query.contains("\(alias): search("), alias)
            let search = try XCTUnwrap(arguments.first { $0.hasPrefix(alias + "=") }, alias)
            XCTAssertTrue(search.contains("is:pr is:open") && search.contains("org:acme"), search)
        }
        XCTAssertTrue(arguments.contains { $0 == "review=is:pr is:open archived:false review-requested:@me org:acme sort:updated-desc" })
        XCTAssertNil(PullRequestInbox.arguments(scope: .repositories([])), "nothing in the scope, nothing asked")
    }

    func testACheckoutsGitHubRepositoriesFromItsRemotes() {
        let output = """
            origin\thttps://bot:ghp_secret@github.com/acme/shop.git (fetch)
            origin\thttps://bot:ghp_secret@github.com/acme/shop.git (push)
            upstream\tgit@github.com:Upstream/Shop.git (fetch)
            gitlab\tgit@gitlab.com:acme/shop.git (fetch)
            """
        XCTAssertEqual(PullRequestInboxModel.repositories(fromRemotes: output), ["acme/shop", "Upstream/Shop"])
    }

    // MARK: Unread

    func testUnreadUntilLookedAtAndAgainOnceItChanges() throws {
        var row = try XCTUnwrap(PullRequestInbox.parse(PullRequestInboxFixture.answer(review: [pr("A", "a/b", 1)])).rows.first)
        var seen = PullRequestInboxSeen()
        XCTAssertTrue(seen.isUnread(row), "never looked at")
        seen.look(at: [row])
        XCTAssertFalse(seen.isUnread(row))
        row.updatedAt = "2026-12-02T10:00:00Z"
        XCTAssertTrue(seen.isUnread(row), "changed since")
        let round = PullRequestInboxSeen.decoded(seen.encoded())
        XCTAssertEqual(round, seen)
        XCTAssertEqual(PullRequestInboxSeen.decoded(Data("not json".utf8)), PullRequestInboxSeen())
    }

    func testTheFileKeepsAtMostTheLimitNewestFirst() {
        var seen = PullRequestInboxSeen()
        seen.seen = Dictionary(uniqueKeysWithValues: (0..<PullRequestInboxSeen.limit).map { ("old\($0)", "2020-01-01T00:00:00Z") })
        var row = try! XCTUnwrap(PullRequestInbox.parse(PullRequestInboxFixture.answer(review: [pr("NEW", "a/b", 1)])).rows.first)
        row.updatedAt = "2026-12-01T00:00:00Z"
        seen.look(at: [row])
        XCTAssertEqual(seen.seen.count, PullRequestInboxSeen.limit)
        XCTAssertEqual(seen.seen["NEW"], row.updatedAt)
    }

    // MARK: The model

    private func scratchFile() -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("inbox-\(UUID().uuidString)").appendingPathComponent("seen.json")
    }

    func testNothingIsReadWhileNoWindowShowsIt() async {
        var calls = 0
        let model = PullRequestInboxModel(
            run: { _ in
                calls += 1
                return PullRequestInboxFixture.answer(review: [PR(id: "A", repository: "a/b", number: 1, title: "t")])
            }, remotes: { _ in [] }, seenFile: scratchFile())
        model.refresh()
        model.readIfStale()
        await model.read()
        XCTAssertEqual(calls, 0, "hidden: never asked")
        XCTAssertEqual(model.phase, .idle)

        let window = ObjectIdentifier(self)
        model.setShown(true, by: window)
        await model.settled()
        XCTAssertEqual(model.phase, .loaded)
        XCTAssertEqual(model.rows.map(\.id), ["A"])
        let shown = calls
        XCTAssertGreaterThanOrEqual(shown, 1)
        model.readIfStale()
        XCTAssertEqual(calls, shown, "an answer under a minute old stands")

        model.setShown(false, by: window)
        model.refresh()
        await model.read()
        await model.settled()
        XCTAssertEqual(calls, shown, "hidden again: nothing more")
    }

    func testOneCallForAllRows() async {
        var seenArguments: [[String]] = []
        let prs = (1...30).map { PR(id: "P\($0)", repository: "org\($0 % 4)/repo\($0)", number: $0, title: "t") }
        let model = PullRequestInboxModel(
            run: { arguments in
                seenArguments.append(arguments)
                return PullRequestInboxFixture.answer(review: Array(prs.prefix(10)), mine: Array(prs.dropFirst(10)))
            }, remotes: { _ in [] }, seenFile: scratchFile())
        model.setShown(true, by: ObjectIdentifier(self))
        await model.settled()
        XCTAssertEqual(model.rows.count, 30)
        XCTAssertEqual(seenArguments.count, 1, "one call for every row, never one a row or a repository")
        XCTAssertEqual(model.calls, 1)
        XCTAssertEqual(Array(seenArguments[0].prefix(2)), ["api", "graphql"])
        model.setShown(false, by: ObjectIdentifier(self))
    }

    func testLookedAtIsKeptByIdAndUpdatedAtOnly() async throws {
        let file = scratchFile()
        var row = PR(id: "PR_kwDO", repository: "a/b", number: 9, title: "A private title")
        row.updatedAt = "2026-12-03T08:00:00Z"
        let model = PullRequestInboxModel(run: { _ in PullRequestInboxFixture.answer(review: [row]) }, remotes: { _ in [] }, seenFile: file)
        model.setShown(true, by: ObjectIdentifier(self))
        await model.settled()
        XCTAssertEqual(model.unreadCount, 1)
        model.markAllRead()
        XCTAssertEqual(model.unreadCount, 0)
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("PR_kwDO") && text.contains("2026-12-03T08:00:00Z"), text)
        XCTAssertFalse(text.contains("A private title") || text.contains("a/b"), "no content stored: \(text)")
        let again = PullRequestInboxModel(run: { _ in Data() }, remotes: { _ in [] }, seenFile: file)
        XCTAssertEqual(again.seen, model.seen, "read back at the next launch")
        model.setShown(false, by: ObjectIdentifier(self))
    }

    func testTheOpenCheckoutsRepositoriesSayWhereARowOpens() async throws {
        let checkout = URL(fileURLWithPath: "/tmp/inbox-checkout-\(UUID().uuidString)")
        let row = PR(id: "A", repository: "acme/shop", number: 41, title: "t")
        let elsewhere = PR(id: "B", repository: "other/lib", number: 3, title: "t")
        let model = PullRequestInboxModel(
            run: { _ in PullRequestInboxFixture.answer(review: [row, elsewhere]) }, remotes: { _ in ["Acme/Shop"] }, seenFile: scratchFile())
        model.openCheckouts = { [checkout] }
        model.setShown(true, by: ObjectIdentifier(self))
        await model.settled()
        XCTAssertEqual(model.checkout(of: "acme/shop"), checkout)
        XCTAssertNil(model.checkout(of: "other/lib"))
        XCTAssertEqual(model.verbs(for: ["A"]).first?.title, "Open in Pull Request Pane")
        XCTAssertEqual(model.verbs(for: ["B"]).first?.title, "Open on GitHub")
        XCTAssertNotNil(model.verbs(for: ["B"]).first { $0.title.hasPrefix("Check Out") }?.unavailable)
        var opened: [Int] = []
        model.actions.openInPane = { row, _ in opened.append(row.number) }
        model.selection = ["A"]
        XCTAssertTrue(model.press("\r"))
        XCTAssertEqual(opened, [41])
        XCTAssertFalse(model.isUnread(model.rows.first { $0.id == "A" }!), "opening is looking")
        model.setShown(false, by: ObjectIdentifier(self))
    }
}
