#if E2E
import AppKit

/// Overgit's git commands, each against a real repository and a remote:
/// pull and push, a branch made, published, renamed, merged and deleted, a
/// merge stopped on a conflict and aborted, tags, a stash, a cherry-pick, a
/// revert and a reset. The sheets that ask are answered by the call.
extension E2ERunner {
    package func overgitGitScenario() async {
        let remote = scratch.appendingPathComponent("ops-remote.git")
        let repo = scratch.appendingPathComponent("opsrepo")
        let other = scratch.appendingPathComponent("opsother")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "--bare", "-b", "main", remote.path], in: scratch)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for dir in [repo] {
            try? await git(["config", "user.email", "ada@example.com"], in: dir)
            try? await git(["config", "user.name", "Ada"], in: dir)
        }
        func write(_ name: String, _ text: String, in dir: URL? = nil) {
            try? text.write(to: (dir ?? repo).appendingPathComponent(name), atomically: true, encoding: .utf8)
        }
        func exists(_ name: String) -> Bool { FileManager.default.fileExists(atPath: repo.appendingPathComponent(name).path) }
        func out(_ arguments: [String], in dir: URL? = nil) async -> String {
            ((try? await Git.run(arguments, in: dir ?? repo)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        func commit(_ message: String, in dir: URL? = nil) async {
            try? await git(["add", "-A"], in: dir ?? repo)
            try? await git(["commit", "-q", "-m", message], in: dir ?? repo)
        }
        func head(_ ref: String = "HEAD") async -> Commit? {
            CommitLog.parse((try? await Git.run(CommitShow.headerArguments(ref), in: repo)) ?? "").first
        }
        /// A failure's alert is a sheet: put it away.
        func dismissSheet() {
            if let window = app.window, let sheet = window.attachedSheet { window.endSheet(sheet) }
        }
        write("app.swift", "let a = 1\n")
        await commit("Start")
        try? await git(["remote", "add", "origin", remote.path], in: repo)
        try? await git(["push", "-q", "-u", "origin", "main"], in: repo)
        try? await git(["clone", "-q", remote.path, other.path], in: scratch)
        try? await git(["config", "user.email", "grace@example.com"], in: other)
        try? await git(["config", "user.name", "Grace"], in: other)

        app.newTab(in: repo)
        await eventually { self.app.diff.branch == "main" }
        app.showOvergit(nil)
        let model = app.overgit
        check("the overview knows the upstream", await eventually(5) { model.tracking.upstream == "origin/main" }, "\(model.tracking)")

        // Someone else pushed: Fetch says behind, Pull brings it.
        write("theirs.swift", "let theirs = 1\n", in: other)
        await commit("Theirs", in: other)
        try? await git(["push", "-q"], in: other)
        await app.overgit(.fetch)
        check("fetch: one behind", model.tracking.behind == 1, "\(model.tracking)")
        check("pull brings it", await app.overgit(.pull(rebase: false)) && exists("theirs.swift") && model.tracking.behind == 0)

        // Ours, pushed.
        write("ours.swift", "let ours = 1\n")
        await commit("Ours")
        await model.refresh()
        check("a commit: one ahead", model.tracking.ahead == 1, "\(model.tracking)")
        let pushed = await app.overgit(.push)
        let remoteMain = await out(["rev-parse", "main"], in: remote)
        let localHead = await out(["rev-parse", "HEAD"])
        check("push sends it", pushed && model.tracking.ahead == 0 && remoteMain == localHead, "\(remoteMain) vs \(localHead)")

        // A branch: made, published, renamed.
        check("New Branch makes and checks it out", await app.overgit(.newBranch(from: nil), answer: "feature/x"))
        check("it is the checkout's branch", await eventually(3) { self.app.diff.branch == "feature/x" }, app.diff.branch ?? "none")
        check("Publish pushes it, tracking", await app.overgit(.push) && model.tracking.upstream == "origin/feature/x", "\(model.tracking)")
        write("feature.swift", "let feature = 1\n")
        await commit("Feature")
        await model.refresh()
        guard let featureRef = model.branches.first(where: { $0.name == "feature/x" && !$0.isRemote }) else {
            return check("the branch is listed", false, model.branches.map(\.name).joined(separator: ","))
        }
        let renamed = await app.overgit(.renameBranch(featureRef), answer: "feature/y")
        let nowOn = await out(["branch", "--show-current"])
        check("Rename", renamed && nowOn == "feature/y", nowOn)

        // Merged into main.
        try? await git(["checkout", "-q", "main"], in: repo)
        await app.diff.refresh()
        check("Merge brings the branch in", await app.overgit(.merge("feature/y")) && exists("feature.swift"))

        // A merge that stops on a conflict, and the way out.
        try? await git(["checkout", "-q", "-b", "clash"], in: repo)
        write("app.swift", "let a = 2\n")
        await commit("Clash")
        try? await git(["checkout", "-q", "main"], in: repo)
        write("app.swift", "let a = 3\n")
        await commit("Main's own")
        await app.diff.refresh()
        let merged = await app.overgit(.merge("clash"))
        dismissSheet()
        check("a conflicting merge stops", !merged && model.inProgress == .merge, "\(String(describing: model.inProgress))")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(0.6)
            app.captureWindow(to: png)
        }
        check("Abort undoes it", await app.overgit(.abortOperation, confirmed: true) && model.inProgress == nil)
        check("and the file is main's again", (try? String(contentsOf: repo.appendingPathComponent("app.swift"), encoding: .utf8)) == "let a = 3\n")

        // A branch never merged: deleted only when asked twice.
        await model.refresh()
        guard let clash = model.branches.first(where: { $0.name == "clash" && !$0.isRemote }) else {
            return check("clash is listed", false)
        }
        check("an unmerged branch is deleted when confirmed", await app.overgit(.deleteBranch(clash), confirmed: true))
        check("it is gone", (await out(["branch", "--list", "clash"])).isEmpty)

        // Tags.
        let sha = await out(["rev-parse", "HEAD"])
        let tagged = await app.overgit(.tag(at: sha), answer: "v1")
        let tagSHA = await out(["rev-parse", "v1^{commit}"])
        check("a tag", tagged && tagSHA == sha, tagSHA)
        // GIT-U3: a tag's row opens its commit — an annotated one peeled — and
        // a branch's compares with the checked-out one.
        try? await git(["tag", "-a", "v1-notes", "-m", "an annotated tag", sha], in: repo)
        app.overgitActions.showRef(OvergitRowTap.tagRef("v1-notes"))
        check(
            "a tag's row: its commit in the right-hand pane",
            await eventually(5) { self.app.rightPane.mode == .commit && self.app.commitDetail.detail?.commit.sha == sha },
            "\(app.rightPane.mode) \(app.commitDetail.detail?.commit.sha ?? String(describing: app.commitDetail.phase))")
        try? await git(["tag", "-d", "v1-notes"], in: repo)
        if let current = app.diff.branch {
            try? await git(["branch", "u3-other", sha], in: repo)
            if case .compare(let base, let head) = OvergitRowTap.branch(isFolder: false, branch: "u3-other", current: current) {
                app.overgitActions.compare(base, head)
            }
            check("a branch's row: compared with \(current)", await eventually(5) { self.app.rightPane.mode == .compare }, "\(app.rightPane.mode)")
            try? await git(["branch", "-D", "u3-other"], in: repo)
        }
        await model.refresh()
        do {
            let tag = model.tags.first { $0.name == "v1" } ?? TagRef(name: "v1", sha: sha, date: Date(), subject: "")
            let tagPushed = await app.overgit(.pushTag(tag))
            let onRemote = await out(["tag", "--list", "v1"], in: remote)
            check("pushed", tagPushed && onRemote == "v1", onRemote)
            let tagDeleted = await app.overgit(.deleteTag(tag), confirmed: true)
            let left = await out(["tag", "--list", "v1"])
            check("deleted here", tagDeleted && left.isEmpty, left)
        }

        // A stash, and back.
        write("ours.swift", "let ours = 2\n")
        write("new.txt", "untracked\n")
        await app.diff.refresh()
        check("Stash puts changes aside, untracked too", await app.overgit(.stash, answer: "wip") && !exists("new.txt"))
        await model.refresh()
        let stashes = Stashes.parse(await out(Stashes.arguments))
        check("as one stash, named", stashes.count == 1 && stashes.first?.subject.contains("wip") == true, "\(stashes.map(\.subject))")
        if let stash = stashes.first {
            // GIT-G9: looked into before it is applied — the commit pane shows it.
            app.showStash(stash)
            check("a stash opens in the right-hand pane", app.rightPane.mode == .commit && app.commitDetail.sha == stash.sha)
            check(
                "with the files it holds", await eventually(10) { self.app.commitDetail.detail?.files.map(\.path) == ["ours.swift"] },
                "\(app.commitDetail.detail?.files.map(\.path) ?? []) \(app.commitDetail.phase)")
            // CON-U2: Drop takes a click; Return is Cancel's.
            app.dropStash(stash)
            await destroyingSheetChecks("dropping a stash", action: "Drop")
            check("…and the stash is still there", Stashes.parse(await out(Stashes.arguments)).count == 1)
            check("Pop brings them back", await app.overgit(.popStash(stash)) && exists("new.txt"))
        }
        try? await git(["checkout", "-q", "--", "."], in: repo)
        try? FileManager.default.removeItem(at: repo.appendingPathComponent("new.txt"))

        // GIT-G9: only what is staged put aside.
        write("ours.swift", "let ours = 3\n")
        write("app.swift", "let a = 4\n")
        try? await git(["add", "ours.swift"], in: repo)
        await app.diff.refresh()
        check("Stash Staged Only stashes", await app.overgit(.stashStaged, answer: "staged only"))
        let stagedLeft = await out(["diff", "--cached", "--name-only"])
        let unstagedLeft = await out(["diff", "--name-only"])
        check("the staged file is put aside", stagedLeft.isEmpty && unstagedLeft == "app.swift", "staged \(stagedLeft) · unstaged \(unstagedLeft)")
        let stagedStash = Stashes.parse(await out(Stashes.arguments)).first
        check("as a stash of its own", stagedStash?.subject.contains("staged only") == true, stagedStash?.subject ?? "none")
        try? await git(["checkout", "-q", "--", "."], in: repo)
        if let stagedStash {
            let popped = await app.overgit(.popStash(stagedStash))
            let back = await out(["diff", "--name-only"])
            check("and it comes back", popped && back == "ours.swift", back)
        }
        try? await git(["checkout", "-q", "--", "."], in: repo)

        // Cherry-pick, revert, reset.
        try? await git(["checkout", "-q", "-b", "pick"], in: repo)
        write("picked.swift", "let picked = 1\n")
        await commit("To pick")
        guard let picked = await head() else { return check("the commit to pick", false) }
        try? await git(["checkout", "-q", "main"], in: repo)
        await app.diff.refresh()
        check("Cherry-pick brings one commit", await app.overgit(.cherryPick(picked)) && exists("picked.swift"))
        guard let onMain = await head() else { return check("the picked commit", false) }
        check("Revert undoes it, as a commit", await app.overgit(.revert(onMain)) && !exists("picked.swift"))
        let before = await out(["rev-list", "--count", "HEAD"])
        guard let target = await head("HEAD~1") else { return check("one back", false) }
        // GIT-U7: commits a remote has are asked about; this checkout's own aren't.
        let root = await out(["rev-list", "--max-parents=0", "HEAD"])
        if let start = await head(root) {
            let asked = await app.rewriteQuestion(.reset(start, .mixed), in: repo, current: "main")
            check(
                "a reset taking pushed commits off asks, naming them",
                asked?.title.hasPrefix("Reset main to") == true && asked?.detail.contains("already on a remote") == true, asked?.detail ?? "nothing asked")
            // A commit beside the first: rebasing onto it makes every later one again.
            let side = await out(["commit-tree", "\(root)^{tree}", "-p", root, "-m", "Side"])
            let rebase = await app.rewriteQuestion(.rebase(onto: side), in: repo, current: "main")
            check(
                "so does a rebase that would make them again", rebase?.title == "Rebase main onto \(side)?" && rebase?.detail.contains("--force") == true,
                rebase?.detail ?? "nothing asked")
        }
        check("a reset of this checkout's own commits asks nothing", await app.rewriteQuestion(.reset(target, .soft), in: repo, current: "main") == nil)
        check("nor a rebase onto an ancestor", await app.rewriteQuestion(.rebase(onto: root), in: repo, current: "main") == nil)
        let reset = await app.overgit(.reset(target, .soft))
        let after = await out(["rev-list", "--count", "HEAD"])
        check("Soft reset moves the branch back", reset && Int(after) == (Int(before) ?? 0) - 1, "\(before) → \(after)")
        // The revert undone: its removal of the picked file is staged still.
        let staged = await out(["diff", "--cached", "--name-only"])
        check("keeping what it undid staged", staged == "picked.swift", staged)

        // GIT-U8: a second remote; Publish goes where git would, or where it is told.
        let fork = scratch.appendingPathComponent("ops-fork.git")
        try? await git(["init", "-q", "--bare", "-b", "main", fork.path], in: scratch)
        try? await git(["remote", "add", "fork", fork.path], in: repo)
        try? await git(["checkout", "-q", "-b", "feat/fork"], in: repo)
        await app.diff.refresh()
        await model.refresh()
        check(
            "two remotes and nothing said: Publish asks which",
            await PushRemote.read(branch: "feat/fork", in: repo) == .ask(["fork", "origin"], suggested: "origin"))
        let published = await app.overgit(.push, answer: "fork")
        let onFork = await out(["branch", "--list", "feat/fork"], in: fork)
        check("the one picked gets it, tracked", published && onFork.contains("feat/fork") && model.tracking.upstream == "fork/feat/fork", "\(model.tracking) \(onFork)")
        try? await git(["config", "remote.pushDefault", "fork"], in: repo)
        check("remote.pushDefault decides without asking", await PushRemote.read(branch: "feat/other", in: repo) == .remote("fork"))
        check("nothing left running", model.running == nil)
        try? await git(["checkout", "-q", "main"], in: repo)
        await blameAndHistoryChecks(repo: repo)
        await undoChecks(repo: repo)
        await historyEditChecks(repo: repo)
        await worktreeStatusChecks(repo: repo, remotes: [remote, fork])
    }

    /// GIT-G13: an earlier commit of the branch reworded, squashed, fixed
    /// up and dropped — asked, pushed ones counted — and a drop that
    /// conflicts stopping on the strip, aborted.
    private func historyEditChecks(repo: URL) async {
        func out(_ arguments: [String]) async -> String {
            ((try? await Git.run(arguments, in: repo)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        func write(_ name: String, _ text: String) { try? text.write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        func commit(_ message: String) async {
            try? await git(["add", "-A"], in: repo)
            try? await git(["commit", "-q", "-m", message], in: repo)
        }
        func head(_ ref: String) async -> Commit? { CommitLog.parse((try? await Git.run(CommitShow.headerArguments(ref), in: repo)) ?? "").first }
        func subjects() async -> [String] { await out(["log", "--format=%s", "main..HEAD"]).split(separator: "\n").map(String.init) }
        func dismissSheet() {
            if let window = app.window, let sheet = window.attachedSheet { window.endSheet(sheet) }
        }
        let model = app.overgit
        try? await git(["checkout", "-q", "-b", "rewrite"], in: repo)
        for (file, subject) in [("alpha", "Alpha"), ("beta", "Beta"), ("gamma", "Gamma")] {
            write("\(file).swift", "let \(file) = 1\n")
            await commit(subject)
        }
        await app.diff.refresh()
        await model.refresh([.commits])
        guard let beta = await head("HEAD~1"), let alpha = await head("HEAD~2") else { return check("the branch's commits", false) }
        // A refresh while another reads is read after it, and returns at once.
        _ = await eventually(10) { OvergitHistoryEdit.branchLine(model.commits).contains { $0.sha == beta.sha } }
        let line = OvergitHistoryEdit.branchLine(model.commits)
        let menu = OvergitMenus.history(
            beta, current: "rewrite", line: line,
            actions: OvergitActions(
                showCommit: { _ in }, checkOut: { _ in }, newWorktree: { _ in }, showPullRequest: {}, openPullRequest: { _ in }, applyStash: { _ in },
                dropStash: { _ in }, showChanges: {}))
        let titles = menu.compactMap(\.title)
        check("a branch commit's menu edits history", titles == ["Reword…", "Squash into Parent…", "Fix Up into", "Drop…"], "\(titles)")

        if case .success(let plan) = await app.historyEditPlan(beta, .drop, root: repo, branch: "rewrite") {
            check(
                "a drop of this checkout's own asks, counting",
                plan.asked.title == "Drop \(beta.shortSHA) from rewrite?" && plan.asked.detail.contains("2 commits are made again") && !plan.asked.detail.contains("remote"), plan.asked.detail)
        } else {
            check("a drop's plan", false)
        }
        let root = await out(["rev-list", "--max-parents=0", "HEAD"])
        if let first = await head(root), case .success(let plan) = await app.historyEditPlan(first, .reword, root: repo, branch: "rewrite") {
            check("rewording the pushed root says how many a remote has", plan.base == nil && plan.asked.detail.contains("already on a remote"), plan.asked.detail)
        } else {
            check("the root's plan", false)
        }

        // Changes in the files ride along.
        write("dirty.txt", "not committed\n")
        let reworded = await app.overgit(.editHistory(beta, .reword), answer: "Beta, said better")
        var said = await subjects()
        check("Reword… changes only that message", reworded && said == ["Gamma", "Beta, said better", "Alpha"], "\(said)")
        guard let gamma = await head("HEAD") else { return check("Gamma", false) }
        let squashed = await app.overgit(.editHistory(gamma, .squashIntoParent), confirmed: true)
        said = await subjects()
        let body = await out(["log", "-1", "--format=%b", "HEAD"])
        check("Squash into Parent makes one, both messages", squashed && said == ["Beta, said better", "Alpha"] && body == "Gamma", "\(said) \(body)")
        write("delta.swift", "let delta = 1\n")
        await commit("Delta")
        guard let delta = await head("HEAD") else { return check("Delta", false) }
        let fixed = await app.overgit(.editHistory(delta, .fixup(into: alpha.sha)), confirmed: true)
        said = await subjects()
        let alphaFiles = await out(["show", "--name-only", "--format=", "HEAD~1"])
        check("Fix Up into moves its change into that commit", fixed && said == ["Beta, said better", "Alpha"] && alphaFiles.contains("delta.swift"), "\(said) \(alphaFiles)")
        guard let newest = await head("HEAD") else { return check("the newest", false) }
        let dropped = await app.overgit(.editHistory(newest, .drop), confirmed: true)
        said = await subjects()
        check("Drop takes it off the branch", dropped && said == ["Alpha"] && !FileManager.default.fileExists(atPath: repo.appendingPathComponent("beta.swift").path), "\(said)")
        check("the change in the files is back", (try? String(contentsOf: repo.appendingPathComponent("dirty.txt"), encoding: .utf8)) == "not committed\n")
        try? FileManager.default.removeItem(at: repo.appendingPathComponent("dirty.txt"))

        // A drop the later commit depends on stops on the conflict strip.
        write("alpha.swift", "let alpha = 2\n")
        await commit("Epsilon")
        write("alpha.swift", "let alpha = 3\n")
        await commit("Zeta")
        guard let epsilon = await head("HEAD~1") else { return check("Epsilon", false) }
        let clash = await app.overgit(.editHistory(epsilon, .drop), confirmed: true)
        check("a drop that conflicts stops, with the strip", !clash && model.inProgress != nil, "\(String(describing: model.inProgress))")
        dismissSheet()
        check("Abort puts the branch back", await app.overgit(.abortOperation, confirmed: true) && model.inProgress == nil)
        said = await subjects()
        check("as it was", said == ["Zeta", "Epsilon", "Alpha"], "\(said)")
        check("nothing left running", model.running == nil)
        try? await git(["checkout", "-q", "main"], in: repo)
        try? await git(["branch", "-q", "-D", "rewrite"], in: repo)
        await app.diff.refresh()
        await model.refresh()
    }

    /// GIT-N8: the overview's Undo after a move, a deleted branch and a
    /// dropped stash; refused once the branch moved again; the Reflog
    /// section and its Reset Here….
    private func undoChecks(repo: URL) async {
        func out(_ arguments: [String]) async -> String {
            ((try? await Git.run(arguments, in: repo)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        func write(_ name: String, _ text: String) { try? text.write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        func commit(_ message: String) async {
            try? await git(["add", "-A"], in: repo)
            try? await git(["commit", "-q", "-m", message], in: repo)
        }
        func head(_ ref: String) async -> Commit? { CommitLog.parse((try? await Git.run(CommitShow.headerArguments(ref), in: repo)) ?? "").first }
        func dismissSheet() {
            if let window = app.window, let sheet = window.attachedSheet { window.endSheet(sheet) }
        }
        let model = app.overgit
        app.showOvergit(nil)
        try? await git(["checkout", "-q", "-b", "undo-test"], in: repo)
        for name in ["u1", "u2"] {
            write("\(name).swift", "let \(name) = 1\n")
            await commit(name)
        }
        await app.diff.refresh()
        await model.refresh()
        let tip = await out(["rev-parse", "HEAD"])
        guard let back = await head("HEAD~1") else { return check("one back", false) }
        model.undo = nil
        check("a reset leaves an Undo", await app.overgit(.reset(back, .soft)) && model.undo?.title == "Undo Reset to \(back.shortSHA)", model.undo?.title ?? "none")
        // The overview draws the row whenever nothing runs and nothing stopped half way.
        check("with nothing in its way in the overview", model.running == nil && model.inProgress == nil)
        if let undo = model.undo {
            // The soft reset left u2's change staged: the undo is asked, then puts it back.
            let undone = await app.overgit(.undo(undo), confirmed: true)
            let now = await out(["rev-parse", "HEAD"])
            check("Undo puts the branch back", undone && now == tip && model.undo == nil, "\(now) \(tip)")
        }
        // Moved again since: refused, never thrown away.
        _ = await app.overgit(.reset(back, .mixed))
        await commit("u2 again")
        if let undo = model.undo {
            let refused = await app.overgit(.undo(undo), confirmed: true)
            dismissSheet()
            let last = await out(["log", "-1", "--format=%s"])
            check("an undo after the branch moved again is refused", !refused && model.undo == nil && last == "u2 again", last)
        } else {
            check("the reset's undo", false)
        }

        // A branch deleted comes back at its commit.
        try? await git(["branch", "gone"], in: repo)
        let goneSHA = await out(["rev-parse", "gone"])
        if let gone = Refs.parse(branches: await out(Refs.branchArguments())).first(where: { $0.name == "gone" }) {
            let deleted = await app.overgit(.deleteBranch(gone), confirmed: true)
            check("deleting a branch leaves an Undo", deleted && model.undo?.title == "Undo Delete of gone", model.undo?.title ?? "none")
            if let undo = model.undo {
                let restored = await app.overgit(.undo(undo))
                let again = await out(["rev-parse", "gone"])
                check("which makes it again where it was", restored && again == goneSHA, again)
            }
            try? await git(["branch", "-q", "-D", "gone"], in: repo)
        } else {
            check("the branch to delete", false)
        }

        // A stash dropped is stored again.
        write("u1.swift", "let u1 = 2\n")
        try? await git(["stash", "push", "-q", "-m", "undo me"], in: repo)
        if let stash = Stashes.parse(await out(Stashes.arguments)).first {
            app.dropStash(stash, confirmed: true)
            check("dropping a stash leaves an Undo", await eventually(5) { model.undo?.title == "Undo Drop of stash@{0}" }, model.undo?.title ?? "none")
            let left = Stashes.parse(await out(Stashes.arguments))
            check("and it is gone", left.isEmpty, "\(left.map(\.subject))")
            if let undo = model.undo {
                let stored = await app.overgit(.undo(undo))
                let back = Stashes.parse(await out(Stashes.arguments))
                check("Undo stores it again", stored && back.first?.sha == stash.sha && back.first?.subject.contains("undo me") == true, "\(back.map(\.subject))")
            }
            try? await git(["stash", "drop", "-q"], in: repo)
        } else {
            check("a stash to drop", false)
        }

        // The Reflog: where HEAD has been, Reset Here… to one of them.
        if !model.isExpanded(.reflog) { model.toggle(.reflog) }
        await model.refresh([.reflog])
        // Asked while another read runs (the Undo's own), it is read after that one.
        check(
            "the Reflog section reads HEAD's moves",
            await eventually(10) { model.reflog.contains { $0.subject == "commit: u2 again" } && model.reflog.contains { $0.subject.hasPrefix("reset: moving to") } },
            "\(model.reflog.prefix(4).map(\.subject))")
        if let earlier = model.reflog.first(where: { $0.sha == tip }) {
            let reset = await app.overgit(.resetHere(earlier.sha), confirmed: true)
            let now = await out(["rev-parse", "HEAD"])
            check("Reset Here… moves the branch there, with an Undo", reset && now == tip && model.undo?.title == "Undo Reset to \(earlier.shortSHA)", model.undo?.title ?? "none")
        } else {
            check("the first tip in the reflog", false)
        }
        model.toggle(.reflog)
        check("nothing left running", model.running == nil)
        try? await git(["checkout", "-q", "main"], in: repo)
        try? await git(["branch", "-q", "-D", "undo-test"], in: repo)
        model.undo = nil
        await app.diff.refresh()
        await model.refresh()
    }

    /// GIT-G7: the caret line's blame in the editor's status bar, its
    /// commit in the right-hand pane; File History in Overgit's search.
    private func blameAndHistoryChecks(repo: URL) async {
        let file = repo.appendingPathComponent("blamed file.txt")
        try? "first line\nsecond line\n".write(to: file, atomically: true, encoding: .utf8)
        try? await git(["add", "-A"], in: repo)
        try? await git(["-c", "user.name=Blame Author", "-c", "user.email=b@example.test", "commit", "-q", "-m", "Lines to blame"], in: repo)
        let sha = ((try? await Git.run(["rev-parse", "HEAD"], in: repo)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        app.openInEditor(file, line: 2)
        guard let editor = app.editor else { return check("the editor", false) }
        check(
            "the caret line's blame in the status bar",
            await eventually(5) { editor.statusBar.blameShown?.hasPrefix("Blame Author · ") == true && editor.statusBar.blameShown?.hasSuffix("Lines to blame") == true },
            editor.statusBar.blameShown ?? "nothing")
        editor.showBlamedCommit()
        check(
            "pressed: its commit in the right-hand pane",
            await eventually(5) { self.app.rightPane.mode == .commit && self.app.commitDetail.detail?.commit.sha == sha },
            "\(app.rightPane.mode) \(app.commitDetail.detail?.commit.sha ?? "none")")
        app.showFileHistory(file)
        check("File History: Overgit searched by its path", app.overgit.commitQuery == "path:\"blamed file.txt\"" && app.sidebarPanel.panel == .git, app.overgit.commitQuery)
        check(
            "finding that commit",
            await eventually(8) { self.app.overgit.searchResults?.first?.sha == sha }, "\(app.overgit.searchResults?.map(\.subject) ?? [])")
        app.overgit.commitQuery = ""
        try? "first line\nsecond line\nedited\n".write(to: file, atomically: true, encoding: .utf8)
        app.openInEditor(file, line: 3)
        check("an uncommitted line says so", await eventually(5) { editor.statusBar.blameShown == "Not committed yet" }, editor.statusBar.blameShown ?? "nothing")
        try? await git(["checkout", "--", "blamed file.txt"], in: repo)
    }
}
#endif
