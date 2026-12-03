import AppKit

/// A worktree's own verbs from its Overgit row (GIT-N6): Update from Base
/// (asked), Push, its pull request, Review — each in that worktree, not
/// the selected tab's checkout — and its stack, from Docker's model.
extension TerminalWindowController {
    /// Merges the base into `worktree`'s branch, after asking. A merge that
    /// stops on a conflict opens the worktree, where Overgit resolves it.
    package func updateWorktreeFromBase(_ worktree: Worktree) {
        guard let branch = worktree.branch, let window else { return NSSound.beep() }
        Task { @MainActor [weak self] in
            guard let self else { return }
            var base = self.worktrees.statuses[worktree.path]?.base
            if base == nil { base = await MergedWorktrees.base(in: worktree.path, mainBranch: self.worktrees.main?.branch) }
            guard let base else { return self.alert("No base to update from", "Neither origin's default branch nor the main worktree's branch was found.") }
            let behind = self.worktrees.statuses[worktree.path]?.behind
            let question = WriteConfirmation(
                title: "Merge \(base) into \(branch)?", scope: Self.gitScope(root: worktree.path, branch: branch),
                detail: (behind.map { "\($0) commit\($0 == 1 ? "" : "s") from \(base). " } ?? "")
                    + "Runs git merge --no-edit \(base) in that worktree. A conflict stops the merge there and opens the worktree to resolve it.",
                button: "Merge")
            guard await question.ask(on: window) != nil else { return }
            do {
                _ = try await Git.run(["merge", "--no-edit", base], in: worktree.path, timeout: nil)
            } catch let error as GitError {
                let conflicted = (try? await Git.run(["diff", "--name-only", "--diff-filter=U"], in: worktree.path))?.isEmpty == false
                if conflicted { self.openWorktree(worktree) }
                self.alert(conflicted ? "The merge stopped on a conflict" : "Couldn’t merge \(base)", conflicted ? "Resolve it in Overgit's Changes, in \(worktree.displayName)." : error.stderr)
            } catch {}
            self.worktrees.readStatuses(force: true)
        }
    }

    /// Pushes `worktree`'s branch: to its upstream, or the first time to
    /// the remote git would push it to, as its upstream (`PushRemote`).
    package func pushWorktree(_ worktree: Worktree) {
        guard let branch = worktree.branch else { return NSSound.beep() }
        Task { @MainActor [weak self] in
            guard let self else { return }
            let root = worktree.path
            let upstream = (try? await Git.run(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"], in: root)) != nil
            var arguments = ["push"]
            if !upstream {
                switch await PushRemote.read(branch: branch, in: root) {
                case .remote(let remote): arguments = PushRemote.pushArguments(remote: remote, branch: branch, setUpstream: true)
                case .ask(let remotes, _):
                    return self.alert("Which remote?", "Several remotes (\(remotes.joined(separator: ", "))) and none set for \(branch): publish it from Overgit's overview there, which asks.")
                case .none: return self.alert("No remote to push to", "git remote add <name> <url> first.")
                }
            }
            do {
                _ = try await Git.run(arguments, in: root, timeout: nil)
            } catch let error as GitError {
                self.alert("Couldn’t push \(branch)" as String, error.stderr)
            } catch {}
            self.worktrees.readStatuses(force: true)
            await self.worktrees.refreshPullRequests()
        }
    }

    /// `worktree`'s pull request in the right-hand pane; without one, its
    /// checkout opened and Create Pull Request… asked there.
    package func openWorktreePullRequest(_ worktree: Worktree) {
        if let branch = worktree.branch, let pr = worktrees.pullRequests[branch] { return showPullRequest(number: pr) }
        openWorktree(worktree)
        Task { @MainActor [weak self] in
            guard let self else { return }
            // The selected tab's checkout follows the open: wait for it.
            for _ in 0..<30 where self.diff.root?.standardizedFileURL != worktree.path.standardizedFileURL {
                try? await Task.sleep(nanoseconds: 100_000_000)
            }
            guard self.diff.root?.standardizedFileURL == worktree.path.standardizedFileURL else { return NSSound.beep() }
            await self.presentCreatePullRequest()
        }
    }

    /// A review tab of `worktree`'s branch against the base it was counted against.
    package func reviewWorktree(_ worktree: Worktree) {
        guard let branch = worktree.branch else { return NSSound.beep() }
        let base = worktrees.statuses[worktree.path]?.base ?? worktrees.main?.branch ?? "main"
        reviewRange(base: base, head: branch)
    }

    /// "stack 3/4 up": its compose stack's containers, nil without one.
    package func worktreeStack(_ worktree: Worktree) -> String? {
        let projects = DockerModel.shared.projects(in: worktree.path).filter { !$0.containers.isEmpty }
        guard !projects.isEmpty else { return nil }
        let running = projects.reduce(0) { $0 + $1.running }
        let all = projects.reduce(0) { $0 + $1.containers.count }
        return running == 0 ? "stack down" : "stack \(running)/\(all) up"
    }
}
