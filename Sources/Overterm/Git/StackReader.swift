import Foundation

/// The repository's trunk: what stacks stand on and what a bottom branch's
/// pull request goes into — `origin/HEAD`'s branch, read as `origin/main`
/// where the remote has it (that is what pull requests merge into, and a
/// fetch moves it), else the main worktree's branch.
package struct StackTrunk: Equatable, Sendable {
    package let name: String
    package let ref: String

    package init(name: String, ref: String) {
        self.name = name
        self.ref = ref
    }

    package static func read(in root: URL) async -> StackTrunk? {
        guard let base = await MergedWorktrees.base(in: root) else { return nil }
        let remotes = PushRemote.parse(remotes: (try? await Git.run(PushRemote.remotesArguments, in: root, timeout: 10)) ?? "")
        if let (remote, name) = OvergitCommand.split(remoteBranch: base, remotes: remotes), remotes.contains(remote) {
            return StackTrunk(name: name, ref: "refs/remotes/\(remote)/\(name)")
        }
        let remote = (try? await Git.run(["rev-parse", "--verify", "--quiet", "refs/remotes/origin/\(base)"], in: root, timeout: 10)) != nil
        return StackTrunk(name: base, ref: remote ? "refs/remotes/origin/\(base)" : "refs/heads/\(base)")
    }
}

/// What the stacks are now, read from git and the pull requests the window
/// already has (`WorktreeModel`'s list — gh is never asked here).
package struct StackSnapshot: Equatable, Sendable {
    package var trunk: StackTrunk?
    package var stacks: [BranchStack] = []
    /// Every local branch's parent, as found (`BranchStacks.parents`).
    package var parents: [String: StackParent] = [:]

    package init(trunk: StackTrunk? = nil, stacks: [BranchStack] = [], parents: [String: StackParent] = [:]) {
        self.trunk = trunk
        self.stacks = stacks
        self.parents = parents
    }

    package func stack(containing branch: String) -> BranchStack? {
        stacks.first { $0.branches.contains(branch) }
    }
}

/// Reads what `BranchStacks` derives from: the config keys (one call), the
/// ancestry of the branches nothing else places (one `log` each, kept by
/// the tips), and whether each stacked branch still has its parent's tip
/// in its history (one `merge-base --is-ancestor` each, kept by both tips).
/// Every call through `Git.run`.
@MainActor
package final class StackReader {
    private var ancestry: [String: (key: String, parent: String?)] = [:]
    private var ancestors: [String: Bool] = [:]

    package init() {}

    /// `branches`: the local ones, newest first, as Overgit read them.
    package func read(branches: [BranchRef], pullRequests: [String: PullRequestSummary], in root: URL) async -> StackSnapshot {
        guard let trunk = await StackTrunk.read(in: root) else { return StackSnapshot() }
        let locals = branches.filter { !$0.isRemote }.prefix(BranchStacks.maxBranches)
        let names = locals.map(\.name)
        let tips = Dictionary(locals.map { ($0.name, $0.sha) }, uniquingKeysWith: { first, _ in first })
        let config = StackConfig.parse((try? await Git.run(StackConfig.arguments, in: root, success: [0, 1], timeout: 10)) ?? "")
        let trunkTip = await Self.tip(trunk.ref, in: root) ?? ""
        // The tips of every branch: a walk's answer stands while none moves.
        let everyTip = names.sorted().map { "\($0)=\(tips[$0] ?? "")" }.joined(separator: ",") + "|" + trunkTip
        var found: [String: String] = [:]
        let localSet = Set(names)
        for branch in names where branch != trunk.name {
            let pr = pullRequests[branch]
            let placed = (pr.map { $0.state != .closed && $0.base != nil } ?? false) || config[branch] != nil
            guard !placed else { continue }
            if let kept = ancestry[branch], kept.key == everyTip {
                if let parent = kept.parent { found[branch] = parent }
                continue
            }
            let log = (try? await Git.run(StackAncestry.arguments(branch: branch, trunkRef: trunk.ref), in: root, timeout: 10, outputLimit: 256 << 10)) ?? ""
            let parent = StackAncestry.parent(of: branch, log: log, locals: localSet)
            ancestry[branch] = (everyTip, parent)
            if let parent { found[branch] = parent }
        }
        let parents = BranchStacks.parents(locals: names, trunk: trunk.name, pullRequests: pullRequests, config: config, ancestry: found)
        let shaped = BranchStacks.stacks(locals: names, trunk: trunk.name, parents: parents, pullRequests: pullRequests, restack: [])
        var restack: Set<String> = []
        for candidate in BranchStacks.restackCandidates(shaped) {
            let ontoRef = candidate.onto == trunk.name ? trunk.ref : "refs/heads/\(candidate.onto)"
            guard let ontoTip = candidate.onto == trunk.name ? trunkTip : await Self.tip(ontoRef, in: root), !ontoTip.isEmpty else { continue }
            let key = "\(ontoTip)..\(tips[candidate.branch] ?? candidate.branch)"
            let contained: Bool
            if let kept = ancestors[key] {
                contained = kept
            } else {
                contained = await Self.isAncestor(ontoTip, of: "refs/heads/\(candidate.branch)", in: root)
                if ancestors.count > 2_000 { ancestors = [:] }
                ancestors[key] = contained
            }
            if !contained { restack.insert(candidate.branch) }
        }
        let stacks = BranchStacks.stacks(locals: names, trunk: trunk.name, parents: parents, pullRequests: pullRequests, restack: restack)
        return StackSnapshot(trunk: trunk, stacks: stacks, parents: parents)
    }

    /// One branch's parent without a pull request — Create Pull Request's
    /// default base: git config's, else the nearest branch below it; nil
    /// when that is the trunk.
    package nonisolated static func parent(of branch: String, trunk: StackTrunk, in root: URL) async -> StackParent? {
        let config = StackConfig.parse((try? await Git.run(StackConfig.arguments, in: root, success: [0, 1], timeout: 10)) ?? "")
        if let configured = config[branch] { return configured.name == trunk.name || configured.name == branch ? nil : configured }
        let names = ((try? await Git.run(["for-each-ref", "--format=%(refname:short)", "refs/heads"], in: root, timeout: 10)) ?? "")
            .split(separator: "\n").map(String.init)
        let log = (try? await Git.run(StackAncestry.arguments(branch: branch, trunkRef: trunk.ref), in: root, timeout: 10, outputLimit: 256 << 10)) ?? ""
        guard let found = StackAncestry.parent(of: branch, log: log, locals: Set(names)), found != trunk.name else { return nil }
        return StackParent(found, .ancestry)
    }

    /// `ref`'s commit, nil when there is none.
    package nonisolated static func tip(_ ref: String, in root: URL) async -> String? {
        let sha = (try? await Git.run(["rev-parse", "--verify", "--quiet", "\(ref)^{commit}"], in: root, timeout: 10))?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return sha?.isEmpty == false ? sha : nil
    }

    /// `git merge-base --is-ancestor`: 0 yes, 1 no; anything else counted as yes —
    /// a branch is never flagged on a read that failed.
    package nonisolated static func isAncestor(_ ancestor: String, of descendant: String, in root: URL) async -> Bool {
        do {
            _ = try await Git.run(["merge-base", "--is-ancestor", ancestor, descendant], in: root, timeout: 10)
            return true
        } catch let error as GitError {
            return error.status != 1
        } catch {
            return true
        }
    }

    /// Where `branch`'s own commits start, on `parent` as it was: the fork
    /// point git's reflog of the parent knows (a parent amended or rebased
    /// since), else their merge base, else — the parent gone — its pull
    /// request's last head.
    package nonisolated static func oldBase(of branch: String, parent: String, parentHead: String?, in root: URL) async -> String? {
        func read(_ arguments: [String]) async -> String? {
            let sha = (try? await Git.run(arguments, in: root, timeout: 10))?.trimmingCharacters(in: .whitespacesAndNewlines)
            return sha?.isEmpty == false ? sha : nil
        }
        let parentRef = "refs/heads/\(parent)"
        if await tip(parentRef, in: root) != nil {
            if let fork = await read(["merge-base", "--fork-point", parentRef, "refs/heads/\(branch)"]) { return fork }
            if let base = await read(["merge-base", parentRef, "refs/heads/\(branch)"]) { return base }
        }
        if let head = parentHead, await tip(head, in: root) != nil {
            return await read(["merge-base", head, "refs/heads/\(branch)"])
        }
        return nil
    }
}
