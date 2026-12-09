import Foundation

/// Stacked branches (issue-tracker#62): a chain of branches, each built on
/// the one below, each with its own pull request whose base is the branch
/// below — what Graphite, GitButler, Tower and GitHub's own stacked pull
/// requests work with.
///
/// **Derived, never kept.** Overterm writes no file of its own for a stack.
/// A branch's parent is, in this order:
/// 1. its pull request's base (`baseRefName`, from the list `WorktreeModel`
///    already asks gh for once a minute — one batched call, never a row);
/// 2. git config, as the tools that keep stacks write it: `gh pr create`'s
///    own `branch.<name>.gh-merge-base`, then git-town's
///    `git-town-branch.<name>.parent` — read, never written;
/// 3. else the nearest branch below it in its own history (first parent,
///    commits the trunk hasn't — `StackAncestry`).
///
/// Everything here is pure; `StackReader` reads git for it.
package enum StackParentSource: String, Equatable, Sendable {
    case pullRequest, ghMergeBase, gitTown, ancestry

    /// How the row's tooltip and an agent's answer say where it came from.
    package var said: String {
        switch self {
        case .pullRequest: "its pull request's base"
        case .ghMergeBase: "git config branch.<name>.gh-merge-base"
        case .gitTown: "git config git-town-branch.<name>.parent"
        case .ancestry: "the nearest branch below it in its history"
        }
    }
}

package struct StackParent: Equatable, Sendable {
    package let name: String
    package let source: StackParentSource

    package init(_ name: String, _ source: StackParentSource) {
        self.name = name
        self.source = source
    }
}

/// The config keys stack tools write, read in one call.
package enum StackConfig {
    /// `git config --get-regexp` exits 1 when nothing matches: that is an answer.
    package static let arguments = ["config", "--get-regexp", #"^(branch\..*\.gh-merge-base|git-town-branch\..*\.parent)$"#]

    /// `branch.feature/x.gh-merge-base main` → feature/x's parent is main;
    /// gh's key over git-town's when a branch has both. Pure.
    package static func parse(_ output: String) -> [String: StackParent] {
        var gh: [String: String] = [:]
        var town: [String: String] = [:]
        for line in output.split(whereSeparator: \.isNewline) {
            guard let space = line.firstIndex(of: " ") else { continue }
            let key = String(line[..<space])
            let value = String(line[line.index(after: space)...]).trimmingCharacters(in: .whitespaces)
            guard !value.isEmpty else { continue }
            if key.hasPrefix("branch."), key.hasSuffix(".gh-merge-base") {
                let name = String(key.dropFirst("branch.".count).dropLast(".gh-merge-base".count))
                if !name.isEmpty { gh[name] = value }
            } else if key.hasPrefix("git-town-branch."), key.hasSuffix(".parent") {
                let name = String(key.dropFirst("git-town-branch.".count).dropLast(".parent".count))
                if !name.isEmpty { town[name] = value }
            }
        }
        var parents: [String: StackParent] = [:]
        for (name, value) in town { parents[name] = StackParent(value, .gitTown) }
        for (name, value) in gh { parents[name] = StackParent(value, .ghMergeBase) }
        return parents
    }
}

/// The nearest branch below a branch in its own history: its first-parent
/// commits the trunk hasn't, newest first, each with the local branches
/// on it — the first other branch met is the one it was built on.
package enum StackAncestry {
    /// How far back a branch is walked.
    package static let depth = 200

    package static func arguments(branch: String, trunkRef: String) -> [String] {
        [
            "log", "--first-parent", "--format=%H%x00%D", "--decorate-refs=refs/heads/", "--max-count=\(depth)", "refs/heads/\(branch)", "^\(trunkRef)",
            "--",
        ]
    }

    /// The parent the walk found: nil when it met no other branch before
    /// reaching the trunk's history — the branch sits on the trunk. Its
    /// own tip is passed over (a branch just made there is no parent of
    /// it); of several branches on one commit, the first by name. Pure.
    package static func parent(of branch: String, log: String, locals: Set<String>) -> String? {
        var first = true
        for line in log.split(separator: "\n") {
            defer { first = false }
            guard !first else { continue }
            let fields = line.split(separator: "\0", maxSplits: 1, omittingEmptySubsequences: false)
            guard fields.count == 2, !fields[1].isEmpty else { continue }
            let names = fields[1].split(separator: ",").map { part -> String in
                var name = part.trimmingCharacters(in: .whitespaces)
                if name.hasPrefix("HEAD -> ") { name = String(name.dropFirst("HEAD -> ".count)) }
                return name
            }
            let found = names.filter { $0 != branch && $0 != "HEAD" && locals.contains($0) }.sorted()
            if let name = found.first { return name }
        }
        return nil
    }
}

/// One branch of a stack, as a row draws it.
package struct StackRow: Identifiable, Equatable, Sendable {
    package let branch: String
    /// The branch below, as found — a merged one included.
    package let parent: StackParent
    /// What it is restacked onto: the parent, or, the parent's pull request
    /// merged, the first branch below that isn't (the trunk at the bottom).
    package let onto: String
    /// 0 for the bottom of the stack.
    package let depth: Int
    package let pullRequest: PullRequestSummary?
    /// The branch below moved (or merged) since this one was built on it.
    package let needsRestack: Bool
    /// Its pull request still goes into a branch whose pull request merged:
    /// the base to offer instead (`gh pr edit --base`).
    package let retarget: String?

    package init(
        branch: String, parent: StackParent, onto: String, depth: Int, pullRequest: PullRequestSummary?, needsRestack: Bool, retarget: String?
    ) {
        self.branch = branch
        self.parent = parent
        self.onto = onto
        self.depth = depth
        self.pullRequest = pullRequest
        self.needsRestack = needsRestack
        self.retarget = retarget
    }

    package var id: String { branch }
    package var parentMerged: Bool { parent.name != onto }
}

/// A stack: a branch on the trunk and the branches built on it, depth first.
package struct BranchStack: Identifiable, Equatable, Sendable {
    package let trunk: String
    package let rows: [StackRow]

    package init(trunk: String, rows: [StackRow]) {
        self.trunk = trunk
        self.rows = rows
    }

    package var id: String { rows.first?.branch ?? trunk }
    package var bottom: String { rows.first?.branch ?? trunk }
    package var branches: [String] { rows.map(\.branch) }
    package var needsRestack: Bool { rows.contains(where: \.needsRestack) }
    package func row(_ branch: String) -> StackRow? { rows.first { $0.branch == branch } }
}

package enum BranchStacks {
    /// Branches whose parent is looked for, newest first: past these a
    /// repository's old branches are left alone.
    package static let maxBranches = 60

    /// Each local branch's parent by the order above; the trunk has none.
    /// A pull request counts while open or merged (a closed one says
    /// nothing), and only from this repository. Pure.
    package static func parents(
        locals: [String], trunk: String, pullRequests: [String: PullRequestSummary], config: [String: StackParent], ancestry: [String: String]
    ) -> [String: StackParent] {
        var parents: [String: StackParent] = [:]
        for branch in locals where branch != trunk {
            if let pr = pullRequests[branch], pr.state != .closed, !pr.crossRepository || pr.base != nil, let base = pr.base, base != branch {
                parents[branch] = StackParent(base, .pullRequest)
            } else if let configured = config[branch], configured.name != branch {
                parents[branch] = configured
            } else if let found = ancestry[branch], found != branch {
                parents[branch] = StackParent(found, .ancestry)
            } else {
                parents[branch] = StackParent(trunk, .ancestry)
            }
        }
        return parents
    }

    /// Whether `branch`'s pull request merged.
    package static func isMerged(_ branch: String, _ pullRequests: [String: PullRequestSummary]) -> Bool {
        pullRequests[branch]?.state == .merged
    }

    /// What `branch` is restacked onto: its parent, past every merged one,
    /// the trunk when the walk ends there or nowhere. Loops end. Pure.
    package static func onto(_ branch: String, parents: [String: StackParent], trunk: String, pullRequests: [String: PullRequestSummary]) -> String {
        var seen: Set<String> = [branch]
        var current = parents[branch]?.name ?? trunk
        while current != trunk, isMerged(current, pullRequests), let next = parents[current]?.name, seen.insert(current).inserted {
            current = next
        }
        return isMerged(current, pullRequests) ? trunk : current
    }

    /// The stacks the parents make: every tree of unmerged local branches
    /// standing on the trunk (or on a branch that isn't local) with a
    /// branch on top of another — or one alone whose parent merged under
    /// it. `restack`: the branches whose `onto` isn't in their history
    /// (`StackReader` asks git). Children by name; a cycle — config can
    /// say anything — is cut where it closes. Pure.
    package static func stacks(
        locals: [String], trunk: String, parents: [String: StackParent], pullRequests: [String: PullRequestSummary], restack: Set<String>
    ) -> [BranchStack] {
        let local = Set(locals)
        let live = locals.filter { $0 != trunk && !isMerged($0, pullRequests) }
        var onto: [String: String] = [:]
        for branch in live { onto[branch] = self.onto(branch, parents: parents, trunk: trunk, pullRequests: pullRequests) }
        var children: [String: [String]] = [:]
        var roots: [String] = []
        for branch in live {
            let below = onto[branch] ?? trunk
            if below == trunk || !local.contains(below) || isMerged(below, pullRequests) || onto[below] == nil {
                roots.append(branch)
            } else {
                children[below, default: []].append(branch)
            }
        }
        // A cycle has no root: its members are made roots, each cut there.
        var placed: Set<String> = []
        func walk(_ branch: String, depth: Int, into rows: inout [StackRow]) {
            guard placed.insert(branch).inserted else { return }
            let parent = parents[branch] ?? StackParent(trunk, .ancestry)
            let below = onto[branch] ?? trunk
            let pr = pullRequests[branch]
            let live = pr.map { $0.state == .open || $0.state == .draft } ?? false
            let retarget = live && pr?.base == parent.name && parent.name != below ? below : nil
            rows.append(
                StackRow(
                    branch: branch, parent: parent, onto: below, depth: depth, pullRequest: pr, needsRestack: restack.contains(branch), retarget: retarget))
            for child in (children[branch] ?? []).sorted() { walk(child, depth: depth + 1, into: &rows) }
        }
        var stacks: [BranchStack] = []
        for root in roots.sorted() {
            var rows: [StackRow] = []
            walk(root, depth: 0, into: &rows)
            let alone = rows.count == 1 && !(rows[0].parentMerged && rows[0].parent.name != trunk)
            if !rows.isEmpty, !alone { stacks.append(BranchStack(trunk: trunk, rows: rows)) }
        }
        for branch in live.sorted() where !placed.contains(branch) {
            var rows: [StackRow] = []
            walk(branch, depth: 0, into: &rows)
            if rows.count > 1 { stacks.append(BranchStack(trunk: trunk, rows: rows)) }
        }
        return stacks
    }

    /// The branches whose `onto` git is asked about: every row standing on
    /// another branch, or on the trunk because its parent merged — a
    /// bottom branch is never "behind" the trunk here: that is a rebase on
    /// main, the Rebase command's. Pure.
    package static func restackCandidates(_ stacks: [BranchStack]) -> [(branch: String, onto: String)] {
        stacks.flatMap { stack in
            stack.rows.compactMap { row in
                row.onto != stack.trunk || row.parentMerged ? (row.branch, row.onto) : nil
            }
        }
    }
}

// MARK: Restack

/// One branch's rebase: the commits after `oldBase` up to `tip`, put on
/// `onto`'s new tip.
package struct RestackStep: Equatable, Sendable {
    package let branch: String
    /// The branch (or the trunk) it goes onto, by name.
    package let onto: String
    /// What `onto` is read as when it isn't rewritten itself: a local
    /// branch's full ref, or the trunk's (`origin/main`).
    package let ontoRef: String
    /// The commit it was built on — where its own commits start.
    package let oldBase: String
    /// Its tip now, before anything moves: what it is checked against.
    package let tip: String

    package init(branch: String, onto: String, ontoRef: String, oldBase: String, tip: String) {
        self.branch = branch
        self.onto = onto
        self.ontoRef = ontoRef
        self.oldBase = oldBase
        self.tip = tip
    }

    /// The same rebase typed by hand, in the branch's checkout.
    package var command: String {
        "git rebase --onto \(onto) \(String(oldBase.prefix(12))) \(branch)"
    }
}

package enum RestackPlan {
    /// The branches a restack rewrites, bottom up: each that needs it, and
    /// every branch above one that is rewritten. Pure.
    package static func branches(_ stack: BranchStack) -> [String] {
        var rewritten: Set<String> = []
        var order: [String] = []
        for row in stack.rows where row.needsRestack || rewritten.contains(row.onto) {
            rewritten.insert(row.branch)
            order.append(row.branch)
        }
        return order
    }

    /// The steps, bottom up — a parent's before its children's, which go
    /// onto the parent's new tip. `tips` and `oldBases` are read before
    /// anything moves; a branch missing either is left out, and so is
    /// what stands on it. Pure.
    package static func steps(_ stack: BranchStack, trunkRef: String, tips: [String: String], oldBases: [String: String]) -> [RestackStep] {
        var steps: [RestackStep] = []
        var skipped: Set<String> = []
        for branch in branches(stack) {
            guard let row = stack.row(branch) else { continue }
            guard !skipped.contains(row.onto), let tip = tips[branch], let oldBase = oldBases[branch] else {
                skipped.insert(branch)
                continue
            }
            let ref = row.onto == stack.trunk ? trunkRef : "refs/heads/\(row.onto)"
            steps.append(RestackStep(branch: branch, onto: row.onto, ontoRef: ref, oldBase: oldBase, tip: tip))
        }
        return steps
    }
}

/// A checkout a restack would rewrite the branch of, as it stands.
package struct RestackCheckout: Equatable, Sendable {
    package let branch: String
    package let path: String
    /// `git status` lists tracked changes there.
    package var dirty = false
    /// A merge, rebase, cherry-pick or revert stopped half way there.
    package var inProgress: String? = nil
    /// What works there: an agent, a command running in a pane, a process.
    package var busy: [String] = []

    package init(branch: String, path: String, dirty: Bool = false, inProgress: String? = nil, busy: [String] = []) {
        self.branch = branch
        self.path = path
        self.dirty = dirty
        self.inProgress = inProgress
        self.busy = busy
    }
}

/// Why a restack doesn't start, each said with what to do.
package enum RestackRefusal: Equatable, Sendable {
    case nothingToDo
    case uncommitted(branch: String, path: String)
    case inProgress(branch: String, path: String, what: String)
    case busy(branch: String, path: String, what: [String])

    package var sentence: String {
        switch self {
        case .nothingToDo:
            "Every branch is already on the one below it."
        case .uncommitted(let branch, let path):
            "\(branch) has uncommitted changes in \(Self.place(path)). Commit them first: a restack never stashes your work."
        case .inProgress(let branch, let path, let what):
            "\(branch)'s checkout (\(Self.place(path))) is in the middle of a \(what.lowercased()). Continue or abort it first."
        case .busy(let branch, let path, let what):
            "\(branch) is checked out in \(Self.place(path)), where \(what.joined(separator: ", ")) \(what.count == 1 ? "is" : "are") working. Rewriting the branch under it would change its files mid-work; wait until it is done."
        }
    }

    private static func place(_ path: String) -> String { (path as NSString).abbreviatingWithTildeInPath }

    /// Every refusal, in the plan's order; empty when it may go. Pure.
    package static func check(_ steps: [RestackStep], checkouts: [RestackCheckout]) -> [RestackRefusal] {
        guard !steps.isEmpty else { return [.nothingToDo] }
        var refusals: [RestackRefusal] = []
        for step in steps {
            for checkout in checkouts where checkout.branch == step.branch {
                if let what = checkout.inProgress { refusals.append(.inProgress(branch: step.branch, path: checkout.path, what: what)) }
                if checkout.dirty { refusals.append(.uncommitted(branch: step.branch, path: checkout.path)) }
                if !checkout.busy.isEmpty { refusals.append(.busy(branch: step.branch, path: checkout.path, what: checkout.busy)) }
            }
        }
        return refusals
    }
}

/// What the restack's sheet says. Pure.
package struct RestackQuestion: Equatable, Sendable {
    package let title: String
    package let detail: String
    /// Branches already pushed: the bottom's name is typed to go on.
    package let typedName: String?

    package init(title: String, detail: String, typedName: String?) {
        self.title = title
        self.detail = detail
        self.typedName = typedName
    }

    /// `pushed`: the branches whose upstream has commits the restack makes
    /// again — anyone who fetched them has the old ones.
    package static func make(stack: BranchStack, steps: [RestackStep], pushed: [String], note: String? = nil) -> RestackQuestion {
        let lines = steps.map { step in
            "• \(step.branch) onto \(step.onto)" + (pushed.contains(step.branch) ? " — pushed" : "")
        }
        var detail = "Rewrites \(steps.count == 1 ? "1 branch" : "\(steps.count) branches"), bottom up:\n" + lines.joined(separator: "\n")
        detail +=
            "\n\nEach is rebased in a scratch checkout of Overterm's; the branches move only once every one is done. A conflict moves none of them."
        if !pushed.isEmpty {
            detail +=
                "\n\n\(pushed.joined(separator: ", ")) \(pushed.count == 1 ? "was" : "were") pushed: whoever fetched \(pushed.count == 1 ? "it" : "them") keeps the old commits, and the next push needs Push Stack (--force-with-lease). Type \(stack.bottom) to go on."
        }
        if let note { detail += "\n\n" + note }
        return RestackQuestion(
            title: "Restack \(stack.bottom)'s stack?", detail: detail, typedName: pushed.isEmpty ? nil : stack.bottom)
    }
}

/// How a restack ended.
package enum RestackOutcome: Equatable, Sendable {
    /// Every branch moved: each one's new tip.
    case done([String: String])
    /// A rebase stopped on conflicts: which branch, its conflicted files,
    /// and the steps to do it by hand. Nothing was moved.
    case conflict(branch: String, onto: String, files: [String], steps: [RestackStep])
    /// git refused something else; nothing was moved (or what was, put back).
    case failed(branch: String?, message: String)

    package var title: String {
        switch self {
        case .done(let moved): moved.count == 1 ? "Restacked 1 branch" : "Restacked \(moved.count) branches"
        case .conflict(let branch, let onto, _, _): "Restack stopped at \(branch): conflicts with \(onto)"
        case .failed(let branch, _): branch.map { "Couldn’t restack \($0)" } ?? "Couldn’t restack"
        }
    }

    /// What the alert says under the title. Pure.
    package var detail: String {
        switch self {
        case .done(let moved):
            return moved.keys.sorted().joined(separator: ", ") + " moved. Push Stack sends them (--force-with-lease)."
        case .conflict(let branch, _, let files, let steps):
            let listed = files.prefix(12).map { "• \($0)" }.joined(separator: "\n") + (files.count > 12 ? "\n…and \(files.count - 12) more" : "")
            return "Conflicting files in \(branch):\n\(listed)\n\nThe rebase was aborted and nothing moved: every branch is where it was. "
                + "To resolve it by hand, run these in order, each in its branch's checkout, resolving as git stops:\n"
                + steps.map { "  " + $0.command }.joined(separator: "\n")
        case .failed(_, let message):
            return message + "\n\nNothing moved: every branch is where it was."
        }
    }
}

/// What an agent's `git_stack` says. Pure.
package enum StackText {
    package static func text(_ stacks: [BranchStack], current: String?) -> String {
        guard !stacks.isEmpty else {
            return "No stacked branches: no local branch is built on another (by its pull request's base, git config's gh-merge-base or git-town parent, or its history)."
        }
        var lines: [String] = []
        for stack in stacks {
            lines.append("Stack on \(stack.trunk) (bottom \(stack.bottom))" + (stack.needsRestack ? " — needs restack" : "") + ":")
            for row in stack.rows {
                var words = String(repeating: "  ", count: row.depth + 1) + row.branch
                if row.branch == current { words += " (your checkout)" }
                words += " ← \(row.parent.name)"
                if row.parentMerged { words += " (merged; restacks onto \(row.onto))" }
                words += " [\(row.parent.source.said)]"
                if let pr = row.pullRequest {
                    words += " · #\(pr.number) \(pr.state)"
                    if let decision = pr.reviewDecision { words += ", review \(decision.rawValue.lowercased().replacingOccurrences(of: "_", with: " "))" }
                    switch pr.checks.overall {
                    case .failing: words += ", CI failing"
                    case .pending: words += ", CI running"
                    case .passing: words += ", CI passing"
                    case .none: break
                    }
                    if let base = pr.base { words += ", base \(base)" }
                } else {
                    words += " · no pull request"
                }
                if row.needsRestack { words += " · needs restack" }
                if let retarget = row.retarget { words += " · its pull request's base should become \(retarget)" }
                lines.append(words)
            }
        }
        lines.append("Restacking and pushing are the person's (Overgit ▸ Branches); this tool only reads.")
        return lines.joined(separator: "\n")
    }
}
