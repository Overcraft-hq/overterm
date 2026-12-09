#if E2E
import AppKit

/// Stacked branches (issue-tracker#62): a three-branch stack in Overgit's
/// Branches, indented, each with its pull request (a fake gh's); the
/// bottom moved, "needs restack"; Restack asked, then done, each branch on
/// its parent; a conflicting restack stopped with the branch named and
/// nothing moved; a dirty checkout refused; a lower pull request merged,
/// the next one's retarget asked and sent.
extension E2ERunner {
    package func stackScenario() async {
        let remote = scratch.appendingPathComponent("stack-remote.git")
        let repo = scratch.appendingPathComponent("stackrepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "--bare", "-b", "main", remote.path], in: scratch)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for (key, value) in [("user.email", "ada@example.com"), ("user.name", "Ada"), ("commit.gpgsign", "false")] {
            try? await git(["config", key, value], in: repo)
        }
        func write(_ name: String, _ text: String) { try? text.write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        func commit(_ name: String, _ text: String, _ message: String) async {
            write(name, text)
            try? await git(["add", "-A"], in: repo)
            try? await git(["commit", "-q", "-m", message], in: repo)
        }
        func sha(_ ref: String) async -> String {
            ((try? await Git.run(["rev-parse", ref], in: repo)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        func onParent(_ parent: String, _ branch: String) async -> Bool {
            (try? await Git.run(["merge-base", "--is-ancestor", parent, branch], in: repo)) != nil
        }
        await commit("base.txt", "one\ntwo\nthree\n", "Start")
        try? await git(["remote", "add", "origin", remote.path], in: repo)
        try? await git(["push", "-q", "-u", "origin", "main"], in: repo)
        try? await git(["remote", "set-head", "origin", "main"], in: repo)
        for branch in ["stack/api", "stack/ui", "stack/docs"] {
            try? await git(["checkout", "-q", "-b", branch], in: repo)
            await commit("\(branch.split(separator: "/").last!).txt", "\(branch)\n", "Add \(branch)")
        }
        try? await git(["checkout", "-q", "main"], in: repo)

        // gh: a pull request a branch, each based on the one below; #11 merged once the file says so.
        let ghLog = scratch.appendingPathComponent("stack-gh.log")
        let merged = scratch.appendingPathComponent("stack-gh.merged")
        let apiTip = await sha("stack/api")
        let gh = scratch.appendingPathComponent("stack-gh")
        try? Self.stackGh(log: ghLog.path, merged: merged.path, apiTip: apiTip).write(to: gh, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        defer { GitHub.executableOverride = nil }

        var asked: [WriteConfirmation] = []
        var said: [(String, String)] = []
        var answer: String? = ""
        app.stackQuestionRecorder = { question in
            asked.append(question)
            return answer
        }
        app.stackOutcomeRecorder = { said.append(($0, $1)) }
        defer {
            app.stackQuestionRecorder = nil
            app.stackOutcomeRecorder = nil
        }

        app.newTab(in: repo)
        await eventually { self.app.diff.branch == "main" }
        await app.worktrees.refresh()
        check("gh's list says each pull request's base", app.worktrees.pullRequests["stack/ui"]?.base == "stack/api", "\(app.worktrees.pullRequests)")
        check("a panel not on screen reads no stack", app.overgit.stacks.stacks.isEmpty)
        app.showOvergit(nil)
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        if !app.overgit.isExpanded(.branches) { app.overgit.toggle(.branches) }
        let overgit = app.overgit
        let shown = await eventually(10) { overgit.stacks.stacks.first?.branches == ["stack/api", "stack/ui", "stack/docs"] }
        check("the three branches are one stack, bottom first", shown, "\(overgit.stacks.stacks.map(\.branches))")
        guard let first = overgit.stacks.stacks.first else { return }
        check("indented: each a level deeper than the one below", first.rows.map(\.depth) == [0, 1, 2], "\(first.rows.map(\.depth))")
        check("each row has its pull request", first.rows.compactMap(\.pullRequest?.number) == [11, 12, 13])
        check("placed by the pull requests' bases", first.rows.dropFirst().allSatisfy { $0.parent.source == .pullRequest })
        check("nothing needs a restack yet", !first.needsRestack)
        let rows = await eventually(5) { self.stackRow("stack/docs") != nil }
        check("the rows are drawn in Branches", rows && stackRow("stack/api") != nil)
        check("a row says its pull request", stackRow("stack/ui")?.text.contains("#12") == true, stackRow("stack/ui")?.text ?? "none")

        // The bottom moves.
        try? await git(["checkout", "-q", "stack/api"], in: repo)
        await commit("api.txt", "stack/api, v2\n", "Rework the API")
        try? await git(["checkout", "-q", "main"], in: repo)
        await overgit.refresh([.branches])
        func flagged() -> [String] { overgit.stacks.stacks.first?.rows.filter(\.needsRestack).map(\.branch) ?? [] }
        check("moving the bottom says the next one needs a restack", await eventually(10) { flagged() == ["stack/ui"] }, "\(flagged())")
        check(
            "and the row says so", await eventually(5) { self.stackRow("stack/ui")?.text.contains("Needs restack") == true },
            stackRow("stack/ui")?.text ?? "none")

        // Restack, cancelled: nothing moves.
        let uiBefore = await sha("stack/ui")
        answer = nil
        _ = await app.restackStack(overgit.stacks.stacks[0])
        check("Restack asks first", asked.count == 1 && asked.last?.title == "Restack stack/api's stack?", "\(asked.map(\.title))")
        check(
            "listing every branch it rewrites", asked.last?.detail.contains("• stack/ui onto stack/api") == true && asked.last?.detail.contains("• stack/docs onto stack/ui") == true,
            asked.last?.detail ?? "")
        check("cancelled, nothing moved", await sha("stack/ui") == uiBefore)
        // …then done.
        answer = ""
        let done = await app.restackStack(overgit.stacks.stacks[0])
        if case .done(let moved)? = done {
            check("Restack rewrote the two above the bottom", Set(moved.keys) == ["stack/ui", "stack/docs"], "\(moved.keys)")
        } else {
            check("Restack is done", false, "\(String(describing: done))")
        }
        let uiOnApi = await onParent("stack/api", "stack/ui")
        let docsOnUi = await onParent("stack/ui", "stack/docs")
        check("each branch is on its parent (merge-base --is-ancestor)", uiOnApi && docsOnUi)
        check("it says what moved", said.last?.0 == "Restacked 2 branches", "\(said.last.map { "\($0.0): \($0.1)" } ?? "")")
        check("no stack needs a restack now", await eventually(10) { overgit.stacks.stacks.first?.needsRestack == false })
        let scratchLeft = ((try? await Git.run(["worktree", "list", "--porcelain"], in: repo)) ?? "").components(separatedBy: "worktree ").count - 1
        check("no scratch checkout is left", scratchLeft == 1, "\(scratchLeft)")

        // A conflict: ui changes base.txt's second line, then api does too.
        try? await git(["checkout", "-q", "stack/ui"], in: repo)
        await commit("base.txt", "one\nUI\nthree\n", "UI's line")
        try? await git(["checkout", "-q", "stack/api"], in: repo)
        await commit("base.txt", "one\nAPI\nthree\n", "API's line")
        try? await git(["checkout", "-q", "main"], in: repo)
        await overgit.refresh([.branches])
        _ = await eventually(10) { flagged() == ["stack/ui"] }
        let tips = [await sha("stack/ui"), await sha("stack/docs")]
        let stopped = await app.restackStack(overgit.stacks.stacks[0])
        if case .conflict(let branch, _, let files, _)? = stopped {
            check("a conflicting restack stops at the branch", branch == "stack/ui" && files == ["base.txt"], "\(branch) \(files)")
        } else {
            check("a conflicting restack stops", false, "\(String(describing: stopped))")
        }
        check("and says which branch", said.last?.0 == "Restack stopped at stack/ui: conflicts with stack/api", said.last?.0 ?? "")
        check("naming the file and that nothing moved", said.last?.1.contains("base.txt") == true && said.last?.1.contains("nothing moved") == true)
        check("every branch is where it was", [await sha("stack/ui"), await sha("stack/docs")] == tips)
        check("no rebase is left half done", !FileManager.default.fileExists(atPath: repo.appendingPathComponent(".git/rebase-merge").path))

        // A dirty checkout of a branch it would rewrite: refused, never stashed.
        try? await git(["checkout", "-q", "stack/ui"], in: repo)
        write("ui.txt", "uncommitted\n")
        await overgit.refresh([.branches])
        asked = []
        _ = await app.restackStack(overgit.stacks.stacks[0])
        check("a dirty checkout is refused before asking", asked.isEmpty && said.last?.0 == "Restack refused", said.last?.0 ?? "")
        check("saying why", said.last?.1.contains("uncommitted changes") == true, said.last?.1 ?? "")
        let stashes = (try? await Git.run(["stash", "list"], in: repo)) ?? "?"
        check("nothing stashed", stashes.isEmpty, stashes)
        try? await git(["checkout", "-q", "--", "ui.txt"], in: repo)
        try? await git(["checkout", "-q", "main"], in: repo)

        // The bottom's pull request merges: the next one's base is offered back to main.
        try? "merged".write(to: merged, atomically: true, encoding: .utf8)
        await app.worktrees.refreshPullRequests()
        await overgit.refresh([.branches])
        _ = await eventually(10) { !StackRetarget.offers(overgit.stacks.stacks).isEmpty }
        let offers = StackRetarget.offers(overgit.stacks.stacks)
        check("after a merge, the next pull request's retarget is offered", offers.map(\.number) == [12] && offers.first?.to == "main", "\(offers)")
        asked = []
        if let offer = offers.first {
            let sent = await app.retargetStack(offer)
            check("asked first", asked.first?.title == "Retarget #12 onto main?", asked.first?.title ?? "")
            let log = (try? String(contentsOf: ghLog, encoding: .utf8)) ?? ""
            check("then gh pr edit --base", sent && log.contains("pr edit 12 --base main"), log)
        }
    }

    /// A row of Branches ▸ Stacks as accessibility has it (SwiftUI's identifiers).
    private func stackRow(_ branch: String) -> (frame: CGRect, text: String)? {
        guard let sidebar = app.sidebarItem?.viewController.view else { return nil }
        return Self.accessibilityElement("overgit.stack.branch.\(branch)", in: sidebar)
    }

    private static func stackGh(log: String, merged: String, apiTip: String) -> String {
        #"""
        #!/usr/bin/python3
        import json, os, sys
        args = sys.argv[1:]
        merged = os.path.exists("\#(merged)")
        def pr(number, branch, base, state="OPEN", oid="x"):
            return {"number": number, "title": branch, "headRefName": branch, "headRefOid": oid, "isCrossRepository": False,
                    "baseRefName": base, "state": state, "isDraft": False, "url": "https://github.com/o/r/pull/%d" % number,
                    "statusCheckRollup": [], "author": {"login": "me"}, "reviewDecision": "REVIEW_REQUIRED", "mergeable": "MERGEABLE", "reviewRequests": []}
        if args[:2] == ["api", "user"]:
            print("me")
        elif args[:2] == ["pr", "list"]:
            print(json.dumps([pr(11, "stack/api", "main", "MERGED" if merged else "OPEN", "\#(apiTip)"), pr(12, "stack/ui", "stack/api"), pr(13, "stack/docs", "stack/ui")]))
        elif args[:2] == ["pr", "edit"]:
            open("\#(log)", "a").write(" ".join(args) + "\n")
        else:
            sys.stderr.write("fake gh: unexpected %s\n" % args)
            sys.exit(2)
        """#
    }
}
#endif
