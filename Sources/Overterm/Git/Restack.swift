import Foundation

/// A stack's branches rebased onto their parents, bottom up — all of them,
/// or none.
///
/// **Where.** Each rebase runs in a scratch worktree of Overterm's, on a
/// detached HEAD (`git rebase --onto <parent's new tip> <old base>`): no
/// checkout of the person's is touched while it runs, and a branch checked
/// out in a worktree of its own — the usual case here, a worktree a task —
/// is rebased like any other. `git rebase --update-refs` was the other way;
/// it doesn't move a branch checked out in another worktree, and a stop
/// half way leaves the lower branches moved and the upper not.
///
/// **Then the branches move**, only once every rebase is done, each
/// compared with the tip it had when the plan was made: one not checked
/// out by `update-ref <new> <old>`, one checked out by `reset --keep` in its
/// own checkout (clean, refused otherwise before this starts). A move that
/// fails puts back the ones already moved.
///
/// **A conflict** aborts that rebase, removes the scratch worktree and
/// moves nothing: the repository is as it was, and the outcome names the
/// branch, its conflicted files and the rebases to run by hand. Nothing is
/// ever stashed, and the hooks are off in the scratch worktree.
package enum Restack {
    /// `worktrees`: each branch's checkout, where one has it checked out.
    package static func run(_ steps: [RestackStep], repo: URL, worktrees: [String: URL], scratch: URL = FileManager.default.temporaryDirectory)
        async -> RestackOutcome
    {
        guard let first = steps.first else { return .done([:]) }
        let place = scratch.appendingPathComponent("overterm-restack-\(UUID().uuidString.prefix(8))")
        let quiet = ["-c", "core.hooksPath=/dev/null"]
        let environment = ["GIT_EDITOR": "true", "GIT_SEQUENCE_EDITOR": "true"]
        func git(_ arguments: [String], in folder: URL) async throws -> String {
            try await Git.run(quiet + arguments, in: folder, timeout: nil, environment: environment)
        }
        do {
            _ = try await git(["worktree", "add", "--detach", "--quiet", place.path, first.tip], in: repo)
        } catch {
            return .failed(branch: nil, message: "A scratch checkout couldn’t be made: \(error.localizedDescription)")
        }
        // Gone however it ends.
        func removeScratch() async {
            _ = try? await Git.run(["worktree", "remove", "--force", place.path], in: repo, timeout: 30)
            try? FileManager.default.removeItem(at: place)
            _ = try? await Git.run(["worktree", "prune"], in: repo, timeout: 30)
        }

        var rebased: [String: String] = [:]
        for step in steps {
            let base: String
            if let moved = rebased[step.onto] {
                base = moved
            } else if let tip = await StackReader.tip(step.ontoRef, in: repo) {
                base = tip
            } else {
                await removeScratch()
                return .failed(branch: step.branch, message: "\(step.onto) couldn’t be read.")
            }
            do {
                _ = try await git(["switch", "--detach", "--quiet", step.tip], in: place)
                _ = try await git(["rebase", "--quiet", "--onto", base, step.oldBase], in: place)
            } catch {
                let files = ((try? await Git.run(["diff", "--name-only", "--diff-filter=U"], in: place, timeout: 10)) ?? "")
                    .split(separator: "\n").map(String.init)
                _ = try? await git(["rebase", "--abort"], in: place)
                await removeScratch()
                if !files.isEmpty { return .conflict(branch: step.branch, onto: step.onto, files: files, steps: steps) }
                return .failed(branch: step.branch, message: (error as? GitError)?.errorDescription ?? error.localizedDescription)
            }
            guard let head = await StackReader.tip("HEAD", in: place) else {
                await removeScratch()
                return .failed(branch: step.branch, message: "The rebase left no commit to read.")
            }
            rebased[step.branch] = head
        }
        await removeScratch()

        // Every rebase is done: the branches move, each from the tip it had.
        var moved: [(step: RestackStep, new: String)] = []
        for step in steps {
            guard let new = rebased[step.branch] else { continue }
            if let problem = await move(step.branch, from: step.tip, to: new, repo: repo, checkout: worktrees[step.branch]) {
                for done in moved.reversed() {
                    _ = await move(done.step.branch, from: done.new, to: done.step.tip, repo: repo, checkout: worktrees[done.step.branch])
                }
                return .failed(branch: step.branch, message: problem)
            }
            moved.append((step, new))
        }
        return .done(rebased)
    }

    /// One branch from `old` to `new`: its checkout's `reset --keep` where
    /// it is checked out, else `update-ref` against `old`. Nil when it
    /// moved, else why not.
    static func move(_ branch: String, from old: String, to new: String, repo: URL, checkout: URL?) async -> String? {
        let ref = "refs/heads/\(branch)"
        guard await StackReader.tip(ref, in: repo) == old else { return "\(branch) moved while it was being restacked; run Restack again." }
        do {
            if let checkout {
                let head = (try? await Git.run(["symbolic-ref", "--quiet", "HEAD"], in: checkout, timeout: 10))?.trimmingCharacters(in: .whitespacesAndNewlines)
                guard head == ref else { return "\(branch) is no longer checked out in \(checkout.path)." }
                _ = try await Git.run(["reset", "--keep", "--quiet", new], in: checkout, timeout: 60)
            } else {
                _ = try await Git.run(["update-ref", "-m", "restack (Overterm)", ref, new, old], in: repo, timeout: 30)
            }
            return nil
        } catch {
            return "\(branch) couldn’t be moved: " + ((error as? GitError)?.errorDescription ?? error.localizedDescription)
        }
    }

    // MARK: Pushed

    /// The branches whose upstream holds commits a restack makes again:
    /// someone may have fetched them.
    package static func pushed(_ steps: [RestackStep], branches: [BranchRef], in root: URL) async -> [String] {
        var pushed: [String] = []
        for step in steps {
            guard let ref = branches.first(where: { !$0.isRemote && $0.name == step.branch }), let upstream = ref.upstream, !ref.isGone else { continue }
            let count = (try? await Git.run(["rev-list", "--count", "\(step.oldBase)..refs/remotes/\(upstream)"], in: root, timeout: 10))
                .flatMap { Int($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
            // Unreadable: counted as pushed — asking once too often is the cheap mistake.
            if count.map({ $0 > 0 }) ?? true { pushed.append(step.branch) }
        }
        return pushed
    }
}

/// Push Stack: each branch of a stack, bottom up — one with an upstream
/// with `--force-with-lease` against what this checkout last fetched of
/// it, one without published to `remote` with its upstream set. Never run
/// without its own question. Pure.
package enum StackPush {
    package struct Push: Equatable, Sendable {
        package let branch: String
        package let arguments: [String]
        /// Replaces what the remote has (a lease); else it is published.
        package let forced: Bool

        package init(branch: String, arguments: [String], forced: Bool) {
            self.branch = branch
            self.arguments = arguments
            self.forced = forced
        }
    }

    package static func plan(_ stack: BranchStack, branches: [BranchRef], remotes: [String], remote defaultRemote: String?) -> (pushes: [Push], skipped: [String]) {
        var pushes: [Push] = []
        var skipped: [String] = []
        for row in stack.rows {
            let ref = branches.first { !$0.isRemote && $0.name == row.branch }
            if let upstream = ref?.upstream, ref?.isGone == false, let (remote, target) = OvergitCommand.split(remoteBranch: upstream, remotes: remotes),
                remotes.contains(remote)
            {
                pushes.append(Push(branch: row.branch, arguments: GitFailure.forcePushArguments(remote: remote, branch: row.branch, target: target), forced: true))
            } else if let defaultRemote {
                pushes.append(Push(branch: row.branch, arguments: PushRemote.pushArguments(remote: defaultRemote, branch: row.branch, setUpstream: true), forced: false))
            } else {
                skipped.append(row.branch)
            }
        }
        return (pushes, skipped)
    }

    /// The sheet's words: every branch and the command it gets.
    package static func detail(_ pushes: [Push], skipped: [String]) -> String {
        var lines = pushes.map { "• \($0.branch): git \($0.arguments.joined(separator: " "))" }
        if !skipped.isEmpty { lines.append("Not pushed — no remote to say where: " + skipped.joined(separator: ", ")) }
        return
            "Each branch is pushed in turn, bottom up. --force-with-lease replaces the remote's branch only if nobody pushed there since this checkout last fetched it; if someone did, that branch is refused and said.\n\n"
            + lines.joined(separator: "\n")
    }
}

/// After a lower pull request merged: the next one's base offered to move
/// to what is below it now (`gh pr edit <n> --base <branch>`). Pure.
package enum StackRetarget {
    package struct Offer: Equatable, Sendable {
        package let number: Int
        package let branch: String
        package let from: String
        package let to: String

        package init(number: Int, branch: String, from: String, to: String) {
            self.number = number
            self.branch = branch
            self.from = from
            self.to = to
        }

        package var arguments: [String] { ["pr", "edit", "\(number)", "--base", to] }
        package var title: String { "Retarget #\(number) onto \(to)?" }
        package var detail: String {
            "\(from)'s pull request merged, and #\(number) (\(branch)) still goes into \(from). Its base becomes \(to) on GitHub: the pull request then shows only \(branch)'s own commits once it is restacked.\n\nEquals: gh \(arguments.joined(separator: " "))"
        }
    }

    package static func offers(_ stacks: [BranchStack]) -> [Offer] {
        stacks.flatMap { stack in
            stack.rows.compactMap { row in
                guard let to = row.retarget, let pr = row.pullRequest else { return nil }
                return Offer(number: pr.number, branch: row.branch, from: row.parent.name, to: to)
            }
        }
    }
}
