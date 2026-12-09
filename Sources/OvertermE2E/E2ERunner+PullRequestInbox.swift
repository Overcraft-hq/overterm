#if E2E
import AppKit

/// GitHub's answer to the inbox's one GraphQL query, as the tests and the
/// `pullRequestInbox` scenario give it: no network, ever.
package enum PullRequestInboxFixture {
    package struct PR {
        package var id: String
        package var repository: String
        package var number: Int
        package var title: String
        package var author = "someone"
        package var updatedAt = "2026-12-01T10:00:00Z"
        package var reviewDecision: String? = "REVIEW_REQUIRED"
        package var mergeable = "MERGEABLE"
        package var mergeState = "BLOCKED"
        package var ci: String? = "SUCCESS"
        package var draft = false
        package var branch = "feature"
        package var cross = false

        package init(id: String, repository: String, number: Int, title: String) {
            self.id = id
            self.repository = repository
            self.number = number
            self.title = title
        }

        var json: [String: Any] {
            var node: [String: Any] = [
                "id": id, "number": number, "title": title, "url": "https://github.com/\(repository)/pull/\(number)", "isDraft": draft,
                "updatedAt": updatedAt, "headRefName": branch, "isCrossRepository": cross, "repository": ["nameWithOwner": repository],
                "author": ["login": author], "mergeable": mergeable, "mergeStateStatus": mergeState,
                "commits": ["nodes": [["commit": ["statusCheckRollup": ci.map { ["state": $0] as Any } ?? NSNull()]]]],
            ]
            node["reviewDecision"] = reviewDecision ?? NSNull()
            return node
        }
    }

    /// The answer: the viewer, then each search's nodes.
    package static func answer(
        viewer: String = "me", review: [PR] = [], mine: [PR] = [], mentioned: [PR] = [], assigned: [PR] = [], counts: [String: Int] = [:]
    ) -> Data {
        func search(_ alias: String, _ prs: [PR]) -> [String: Any] {
            ["issueCount": counts[alias] ?? prs.count, "nodes": prs.map(\.json)]
        }
        let body: [String: Any] = [
            "data": [
                "viewer": ["login": viewer], "review": search("review", review), "mine": search("mine", mine),
                "mentioned": search("mentioned", mentioned), "assigned": search("assigned", assigned),
            ]
        ]
        return (try? JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])) ?? Data()
    }

    /// A stand-in gh: `api graphql` answers the file at `answer`, each call
    /// logged (its argument count and the searches) to `log`; anything
    /// else fails as gh would offline.
    package static func script(answer: String, log: String) -> String {
        #"""
        #!/usr/bin/python3
        import sys
        args = sys.argv[1:]
        if args[:2] == ["api", "graphql"]:
            with open("\#(log)", "a") as f:
                f.write("graphql " + " | ".join(a for a in args if a.startswith(("review=", "mine=", "mentioned=", "assigned="))) + "\n")
            sys.stdout.write(open("\#(answer)").read())
            sys.exit(0)
        with open("\#(log)", "a") as f:
            f.write("other " + " ".join(args) + "\n")
        sys.stderr.write("no such fixture\n")
        sys.exit(1)
        """#
    }
}

/// The cross-repository pull request inbox (issue-tracker#62), against a
/// stand-in gh: rows from the one GraphQL call; nothing asked while the page
/// is hidden; a row whose repository is open here opens in its Pull
/// Request pane, its unread mark clearing; another opens on GitHub
/// (recorded, never the browser).
extension E2ERunner {
    func pullRequestInboxScenario() async {
        let repo = scratch.appendingPathComponent("inboxrepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["remote", "add", "origin", "https://github.com/acme/shop.git"], in: repo)
        try? "a\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)

        var review = PullRequestInboxFixture.PR(id: "PR_1", repository: "acme/shop", number: 41, title: "Faster checkout")
        review.author = "ana"
        var mine = PullRequestInboxFixture.PR(id: "PR_2", repository: "acme/api", number: 7, title: "Rate limits")
        mine.author = "me"
        mine.reviewDecision = "APPROVED"
        mine.mergeState = "CLEAN"
        var failing = PullRequestInboxFixture.PR(id: "PR_3", repository: "other/lib", number: 3, title: "Fix the build")
        failing.author = "me"
        failing.ci = "FAILURE"
        let answer = scratch.appendingPathComponent("inbox-answer.json")
        try? PullRequestInboxFixture.answer(review: [review], mine: [mine, failing], mentioned: [review]).write(to: answer)
        let log = scratch.appendingPathComponent("inbox-gh.log")
        let gh = scratch.appendingPathComponent("gh-inbox")
        try? PullRequestInboxFixture.script(answer: answer.path, log: log.path).write(to: gh, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        var openedOnGitHub: [URL] = []
        TerminalWindowController.inboxOpenedOnGitHub = { openedOnGitHub.append($0) }
        defer {
            GitHub.executableOverride = nil
            TerminalWindowController.inboxOpenedOnGitHub = nil
        }
        func graphQLCalls() -> Int {
            ((try? String(contentsOf: log, encoding: .utf8)) ?? "").split(separator: "\n").filter { $0.hasPrefix("graphql ") }.count
        }

        app.newTab(in: repo)
        await eventually { self.app.diff.branch == "main" }
        let inbox = app.pullRequestInbox
        check("never shown, the inbox asks nothing", inbox.calls == 0 && graphQLCalls() == 0, "\(inbox.calls)")

        app.showPullRequestInbox()
        check("the inbox shows over the body", app.store.showingOverlay == .pullRequests && inbox.visible)
        check(
            "its rows come from the one GraphQL call",
            await eventually(10) { inbox.phase == .loaded && inbox.rows.count == 3 }, "\(inbox.phase) \(inbox.rows.map(\.number))")
        check("one gh call for every row", graphQLCalls() == 1, "\(graphQLCalls())")
        let logged = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
        check(
            "the call asks review requests, yours, mentions and assignments",
            logged.contains("review-requested:@me") && logged.contains("author:@me") && logged.contains("mentions:@me")
                && logged.contains("assignee:@me"), logged)
        check("review first, then yours", inbox.rows.map(\.number) == [41, 7, 3], "\(inbox.rows.map(\.number))")
        check("a review request mentioned too is one row with both reasons", inbox.rows.first?.reasons == [.reviewRequested, .mentioned])
        check(
            "yours say where they stand",
            inbox.rows.first { $0.number == 7 }?.standing == "Ready to merge" && inbox.rows.first { $0.number == 3 }?.standing == "CI failing")
        check("every row unread at first", inbox.unreadCount == 3, "\(inbox.unreadCount)")
        if let view = app.pages.view(.pullRequests) {
            view.layoutSubtreeIfNeeded()
            check(
                "drawn: a row a pull request", await eventually(5) { (WorkspacePages.firstTable(in: view)?.numberOfRows ?? 0) == 3 },
                "\(WorkspacePages.firstTable(in: view)?.numberOfRows ?? -1)")
        } else {
            check("drawn: a row a pull request", false)
        }

        // Hidden: nothing read, whatever asks.
        app.hideOverlay(focus: false)
        check("hidden, it isn't visible", !inbox.visible)
        let before = graphQLCalls()
        inbox.refresh()
        inbox.readIfStale()
        await pause(0.6)
        check("hidden, it reads nothing", graphQLCalls() == before && inbox.phase == .loaded, "\(before) → \(graphQLCalls())")

        // Opening a row whose repository is open here: its Pull Request pane.
        app.showPullRequestInbox()
        check("shown again within a minute, the answer stands", graphQLCalls() == before)
        _ = await eventually(5) { inbox.checkout(of: "acme/shop") != nil }
        check("the open checkout is acme/shop's", inbox.checkout(of: "acme/shop").map { self.realPath($0) } == realPath(repo))
        guard let row = inbox.rows.first(where: { $0.number == 41 }),
            let open = inbox.verbs(for: [row.id]).first(where: { $0.title == "Open in Pull Request Pane" })
        else { return check("a row of an open repository opens in the pane", false, "\(inbox.rows.map(\.id))") }
        open.perform()
        check("opening leaves the page", app.store.showingOverlay == nil && !inbox.visible)
        check(
            "the pull request opens in this window's Pull Request pane",
            await eventually(10) { self.app.rightPane.mode == .pullRequest && self.app.pullRequest.picked == 41 },
            "\(app.rightPane.mode) \(String(describing: app.pullRequest.picked))")
        check("and its unread mark clears", !inbox.isUnread(row) && inbox.unreadCount == 2, "\(inbox.unreadCount)")
        let kept = (try? String(contentsOf: AppEnvironment.pullRequestInboxFile, encoding: .utf8)) ?? ""
        check("last looked is kept by id and updatedAt only", kept.contains("PR_1") && kept.contains(row.updatedAt) && !kept.contains(row.title), kept)

        // A newer change brings it back.
        review.updatedAt = "2026-12-02T09:00:00Z"
        try? PullRequestInboxFixture.answer(review: [review], mine: [mine, failing], mentioned: [review]).write(to: answer)
        app.showPullRequestInbox()
        inbox.refresh()
        check(
            "changed since you looked, it is unread again",
            await eventually(10) { inbox.rows.first { $0.id == "PR_1" }.map(inbox.isUnread) == true }, "\(inbox.unreadCount)")

        // A repository open nowhere: GitHub, in the default browser.
        if let other = inbox.rows.first(where: { $0.number == 3 }), let web = inbox.verbs(for: [other.id]).first(where: { $0.key == "↩" }) {
            check("a repository open nowhere offers GitHub", web.title == "Open on GitHub", web.title)
            web.perform()
            check("and opens it there", openedOnGitHub == [other.url].compactMap { $0 }, "\(openedOnGitHub)")
            check(
                "with no checkout, Check Out in a New Worktree is greyed",
                inbox.verbs(for: [other.id]).first { $0.title.hasPrefix("Check Out") }?.unavailable != nil)
        } else {
            check("a repository open nowhere offers GitHub", false)
        }
        inbox.markAllRead()
        check("Mark All Read clears every mark", inbox.unreadCount == 0)
        app.closeOverlay(.pullRequests)
        check("closed, it isn't visible", !inbox.visible)
    }
}
#endif
