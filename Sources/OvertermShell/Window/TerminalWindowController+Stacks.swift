import AppKit

/// Branches ▸ Stacks' verbs (issue-tracker#62): Restack, Push Stack and
/// Retarget — each asked on the shared sheet first, none of them an
/// agent's, none run on its own. Restack refuses a stack one of whose
/// branches is checked out where there are uncommitted changes, a merge or
/// rebase half done, or an agent or a command working; a branch already
/// pushed is said, and the bottom's name typed. It never stashes and never
/// pushes: Push Stack is its own question, `--force-with-lease` a branch.
extension TerminalWindowController {
    package var stackActions: StackActions {
        StackActions(
            restack: { [weak self] stack in Task { await self?.restackStack(stack) } },
            push: { [weak self] stack in Task { await self?.pushStack(stack) } },
            retarget: { [weak self] offer in Task { await self?.retargetStack(offer) } })
    }

    /// The window's pull requests to Overgit as gh's list changes — the
    /// value emitted (`@Published` emits before the change).
    package func wireStacks() {
        worktrees.$pullRequests
            .sink { [weak self] list in self?.overgit.setPullRequests(list) }
            .store(in: &cancellables)
    }

    /// Asks the shared sheet, or a scenario's recorder: the text typed
    /// ("" with no field), nil for Cancel.
    private func askStack(_ asked: WriteConfirmation) async -> String? {
        if let stackQuestionRecorder { return stackQuestionRecorder(asked) }
        return await asked.ask(on: window)
    }

    private func sayStack(_ title: String, _ detail: String) {
        if let stackOutcomeRecorder { return stackOutcomeRecorder(title, detail) }
        alert(title, detail)
    }

    // MARK: Restack

    /// Read again now, refused or asked, then run (`Restack.run`). The
    /// outcome, also said.
    @discardableResult
    package func restackStack(_ shown: BranchStack) async -> RestackOutcome? {
        guard let root = overgit.root ?? diff.root, overgit.running == nil else { return nil }
        // The stack as it is now, not as the panel last drew it: read again
        // (a panel read under way would answer late).
        let branches = Refs.parse(branches: (try? await Git.run(Refs.branchArguments(includeRemotes: false), in: root, timeout: 10)) ?? "")
        let now = await StackReader().read(branches: branches, pullRequests: overgit.pullRequests, in: root)
        let stack = now.stacks.first { found in shown.branches.contains { found.branches.contains($0) } }
        guard let trunk = now.trunk, let stack else {
            sayStack("Nothing to restack", "That stack isn’t there any more.")
            return nil
        }
        var tips: [String: String] = [:]
        var oldBases: [String: String] = [:]
        for branch in RestackPlan.branches(stack) {
            guard let row = stack.row(branch), let tip = await StackReader.tip("refs/heads/\(branch)", in: root) else { continue }
            tips[branch] = tip
            let parentHead = overgit.pullRequests[row.parent.name]?.headOid
            oldBases[branch] = await StackReader.oldBase(of: branch, parent: row.parent.name, parentHead: parentHead, in: root)
        }
        let steps = RestackPlan.steps(stack, trunkRef: trunk.ref, tips: tips, oldBases: oldBases)
        let listed = ((try? await Git.run(["worktree", "list", "--porcelain"], in: root, timeout: 10)).map(Worktree.parse(porcelain:)) ?? [])
            .filter { !$0.isBare && !$0.isPrunable }
        var checkouts: [RestackCheckout] = []
        var places: [String: URL] = [:]
        for step in steps {
            guard let worktree = listed.first(where: { $0.branch == step.branch }) else { continue }
            places[step.branch] = worktree.path
            checkouts.append(await restackCheckout(step.branch, worktree: worktree))
        }
        let refusals = RestackRefusal.check(steps, checkouts: checkouts)
        guard refusals.isEmpty else {
            let outcome = RestackOutcome.failed(branch: nil, message: refusals.map(\.sentence).joined(separator: "\n\n"))
            sayStack(refusals == [.nothingToDo] ? "Nothing to restack" : "Restack refused", refusals.map(\.sentence).joined(separator: "\n\n"))
            return outcome
        }
        let pushed = await Restack.pushed(steps, branches: branches, in: root)
        let question = RestackQuestion.make(stack: stack, steps: steps, pushed: pushed)
        let asked = WriteConfirmation(
            title: question.title, scope: Self.gitScope(root: root, branch: diff.branch), detail: question.detail, button: "Restack",
            typedName: question.typedName, critical: question.typedName != nil, destroys: question.typedName != nil)
        guard let typed = await askStack(asked) else { return nil }
        if let name = question.typedName, !DestructiveKeys.enables(typed, name: name) { return nil }

        overgit.running = "Restacking…"
        let outcome = await Restack.run(steps, repo: root, worktrees: places)
        overgit.running = nil
        await diff.refresh()
        await overgit.refresh()
        await worktrees.refresh()
        sayStack(outcome.title, outcome.detail)
        return outcome
    }

    /// A checkout a restack would rewrite the branch of: dirty, mid-merge,
    /// or worked in — an agent in a tab there, or a command running in one
    /// of its panes (Ghostty's own "would closing kill something").
    private func restackCheckout(_ branch: String, worktree: Worktree) async -> RestackCheckout {
        let path = worktree.path
        var checkout = RestackCheckout(branch: branch, path: path.path)
        let status = (try? await Git.run(["status", "--porcelain", "--untracked-files=no"], in: path, timeout: 10)) ?? ""
        checkout.dirty = !status.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        if let gitDir = (try? await Git.run(["rev-parse", "--absolute-git-dir"], in: path, timeout: 10))?.trimmingCharacters(in: .whitespacesAndNewlines),
            let state = GitInProgress.read(gitDir: URL(fileURLWithPath: gitDir))
        {
            checkout.inProgress = state.title
        }
        let base = path.resolvingSymlinksInPath().standardizedFileURL.path
        func inside(_ folder: String?) -> Bool {
            guard let folder else { return false }
            let resolved = URL(fileURLWithPath: folder).resolvingSymlinksInPath().standardizedFileURL.path
            return resolved == base || resolved.hasPrefix(base.hasSuffix("/") ? base : base + "/")
        }
        for tab in store.tabs {
            let here = inside(tab.workingDirectory) || inside(tab.agentDirectory) || tab.terminals.contains { inside($0.workingDirectory) }
            guard here else { continue }
            if let agent = tab.askableAgent?.agent {
                checkout.busy.append("\(agent.name) (tab “\(tab.title)”)")
            } else if tab.terminals.contains(where: { $0.needsConfirmClose }) {
                checkout.busy.append("a command (tab “\(tab.title)”)")
            }
        }
        return checkout
    }

    // MARK: Push Stack

    /// Every branch of the stack pushed in turn, bottom up — asked first,
    /// each branch and its command listed. A refusal is said by branch;
    /// the rest go on.
    @discardableResult
    package func pushStack(_ stack: BranchStack) async -> [String: Bool] {
        guard let root = overgit.root ?? diff.root, overgit.running == nil else { return [:] }
        let remotes = PushRemote.parse(remotes: (try? await Git.run(PushRemote.remotesArguments, in: root, timeout: 10)) ?? "")
        var defaultRemote: String?
        if case .remote(let name) = await PushRemote.read(branch: stack.bottom, in: root) { defaultRemote = name }
        let plan = StackPush.plan(stack, branches: overgit.branches, remotes: remotes, remote: defaultRemote)
        guard !plan.pushes.isEmpty else {
            sayStack("Nothing to push", "No remote to push \(stack.bottom)'s stack to. Add one first: git remote add <name> <url>.")
            return [:]
        }
        let asked = WriteConfirmation(
            title: "Push \(stack.bottom)'s stack (\(plan.pushes.count) branches)?", scope: Self.gitScope(root: root, branch: diff.branch),
            detail: StackPush.detail(plan.pushes, skipped: plan.skipped), button: "Push Stack", destroys: plan.pushes.contains(where: \.forced))
        guard await askStack(asked) != nil else { return [:] }
        var results: [String: Bool] = [:]
        var refused: [String] = []
        overgit.running = "Pushing…"
        for push in plan.pushes {
            do {
                _ = try await Git.run(push.arguments, in: root, timeout: nil)
                results[push.branch] = true
            } catch {
                results[push.branch] = false
                refused.append("\(push.branch): " + GitFailure.excerpt((error as? GitError)?.errorDescription ?? error.localizedDescription))
            }
        }
        overgit.running = nil
        await overgit.refresh()
        await worktrees.refreshPullRequests()
        if refused.isEmpty {
            sayStack("Pushed \(plan.pushes.count) branches", plan.pushes.map(\.branch).joined(separator: ", "))
        } else {
            sayStack("Some branches weren’t pushed", refused.joined(separator: "\n\n"))
        }
        return results
    }

    // MARK: Retarget

    /// `gh pr edit <n> --base <branch>`, asked first.
    @discardableResult
    package func retargetStack(_ offer: StackRetarget.Offer) async -> Bool {
        guard let root = overgit.root ?? diff.root else { return false }
        let asked = WriteConfirmation(title: offer.title, scope: Self.gitScope(root: root, branch: diff.branch), detail: offer.detail, button: "Retarget")
        guard await askStack(asked) != nil else { return false }
        do {
            _ = try await GitHub.run(offer.arguments, in: root, timeout: 60)
        } catch {
            sayStack("Couldn’t retarget #\(offer.number)", error.localizedDescription)
            return false
        }
        await worktrees.refreshPullRequests()
        return true
    }
}
