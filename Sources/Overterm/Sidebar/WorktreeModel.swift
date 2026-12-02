import Foundation

/// The worktrees of the repository the selected tab is in.
@MainActor
package final class WorktreeModel: ObservableObject {
    package init() {}

    @Published package private(set) var worktrees: [Worktree] = []
    /// Branches of linked worktrees that are merged (see MergedWorktrees).
    @Published package private(set) var merged: [String: MergedWorktrees.Reason] = [:]
    /// Each branch's pull request (gh), when there is one.
    @Published package private(set) var pullRequests: [String: PullRequestSummary] = [:]
    /// Why pull requests aren't shown (no gh, not logged in, no remote) —
    /// for the repository shown now, never one asked about before: an error
    /// left over from a tab outside a repository (or a worktree whose .git
    /// points nowhere) hid the list of the next one.
    @Published package private(set) var pullRequestError: String?
    private var pullRequestErrors: [URL: String] = [:]
    /// gh is network: a tab switch reuses what a minute-old list said.
    private var pullRequestCache: [URL: (at: Date, byBranch: [String: PullRequestSummary])] = [:]
    package static let pullRequestMaxAge: TimeInterval = 60
    /// gh's own login — whom "Needs your review" and "Yours" mean (GIT-G4).
    /// Asked of gh once a run, the first time a list has a pull request,
    /// never a row at a time; nil until then, or when gh wouldn't say.
    @Published package private(set) var viewerLogin: String?
    private static var viewerAsked = false
    private static var viewer: String?

    private func readViewer(in repo: URL, list: [String: PullRequestSummary]) async {
        if let known = Self.viewer {
            if viewerLogin != known { viewerLogin = known }
            return
        }
        guard !Self.viewerAsked, !list.isEmpty else { return }
        Self.viewerAsked = true
        let login = (try? await GitHub.run(["api", "user", "--jq", ".login"], in: repo))
            .map { String(decoding: $0, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines) }
        guard let login, !login.isEmpty, !login.contains(where: \.isWhitespace) else { return }
        Self.viewer = login
        viewerLogin = login
    }

    // MARK: Each worktree's own state (GIT-N6)

    /// Each worktree's ahead/behind, uncommitted changes and last commit,
    /// by folder — read only while Overgit's Worktrees shows
    /// (`readStatuses`), never on a tab switch.
    @Published package private(set) var statuses: [URL: WorktreeStatus] = [:]
    private var statusesRead: (at: Date, of: [URL])?
    private var statusTask: Task<Void, Never>?
    /// At most this many worktrees are read; the rest show no state.
    package static let maxStatusWorktrees = 30
    /// One read of a list stands this long, unless forced.
    package static let statusMaxAge: TimeInterval = 15

    /// Reads every listed worktree's state: three short git calls each, four
    /// worktrees at a time, each call 10 s at most. `force` after a write
    /// (a push, a merge) that changed one; otherwise a list read in the
    /// last 15 s stands.
    package func readStatuses(force: Bool = false) {
        let listed = worktrees.filter { !$0.isBare && !$0.isPrunable }.prefix(Self.maxStatusWorktrees)
        let paths = listed.map(\.path)
        guard let repo = main?.path, !paths.isEmpty else { return }
        if !force, let read = statusesRead, read.of == paths, Date().timeIntervalSince(read.at) < Self.statusMaxAge { return }
        statusesRead = (Date(), paths)
        statusTask?.cancel()
        let mainBranch = main?.branch
        let items = Array(listed)
        statusTask = Task { [weak self] in
            let base = await MergedWorktrees.base(in: repo, mainBranch: mainBranch)
            var read: [URL: WorktreeStatus] = [:]
            await withTaskGroup(of: (URL, WorktreeStatus).self) { group in
                var next = 0
                func add() {
                    guard next < items.count else { return }
                    let worktree = items[next]
                    next += 1
                    group.addTask { (worktree.path, await Self.status(of: worktree, base: base)) }
                }
                for _ in 0..<4 { add() }
                for await (path, status) in group {
                    read[path] = status
                    add()
                }
            }
            guard !Task.isCancelled, let self else { return }
            self.statuses = read
            await self.readConflicts(in: repo, base: base, worktrees: items, statuses: read)
        }
    }

    // MARK: Would they conflict (GIT-N7)

    /// Each task branch's trial merges that would conflict — with the base,
    /// or with another worktree's branch — by branch. Read with the
    /// statuses, so only while Worktrees shows.
    @Published package private(set) var conflicts: [String: [WorktreeConflict]] = [:]
    /// Why nothing is checked: git older than 2.38.
    @Published package private(set) var conflictCheckNote: String?
    /// A trial merge's conflicted files (empty: clean), by the two tips —
    /// it stands until either branch moves.
    private var conflictCache: [String: [String]] = [:]
    private static var gitVersion: String?
    /// Branch pairs checked against each other at most (the base's are
    /// one a branch, never capped beyond `maxStatusWorktrees`).
    package static let maxConflictPairs = 15
    private static let maxConflictCache = 500

    /// Trial merges — `git merge-tree --write-tree`, in git's object store,
    /// no checkout touched — of every branch with commits of its own
    /// against the base, then of the first of them against each other
    /// (`maxConflictPairs`), four at a time, 10 s each, cached by tips.
    /// Uncommitted work isn't seen, and the row's tooltip says so.
    private func readConflicts(in repo: URL, base: String?, worktrees: [Worktree], statuses: [URL: WorktreeStatus]) async {
        if Self.gitVersion == nil {
            Self.gitVersion = (try? await Git.run(["version"], in: repo, timeout: 10, outputLimit: 512)) ?? ""
        }
        if let version = Self.gitVersion, WorktreeConflicts.supported(version) == false {
            conflictCheckNote = WorktreeConflicts.unsupported(version: version)
            conflicts = [:]
            return
        }
        conflictCheckNote = nil
        let branches = worktrees.compactMap { worktree -> String? in
            guard !worktree.isMain, !worktree.isDetached, let branch = worktree.branch, (statuses[worktree.path]?.ahead ?? 0) > 0 else { return nil }
            return branch
        }
        guard let base, !branches.isEmpty else {
            conflicts = [:]
            return
        }
        var tips = await Self.branchTips(in: repo)
        if let baseTip = try? await Git.run(["rev-parse", "--verify", "--quiet", "\(base)^{commit}"], in: repo, timeout: 10, outputLimit: 256) {
            tips[base] = baseTip.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        struct Job: Sendable {
            let ours: String, theirs: String, isBase: Bool, key: String, oursTip: String, theirsTip: String
        }
        var jobs: [Job] = []
        let checked = branches.map { (base, $0, true) } + WorktreeConflicts.pairs(branches, limit: Self.maxConflictPairs).map { ($0.0, $0.1, false) }
        for (ours, theirs, isBase) in checked {
            guard let a = tips[ours], let b = tips[theirs], !a.isEmpty, !b.isEmpty else { continue }
            jobs.append(Job(ours: ours, theirs: theirs, isBase: isBase, key: WorktreeConflicts.key(a, b), oursTip: a, theirsTip: b))
        }
        let toRun = jobs.filter { conflictCache[$0.key] == nil }
        var answers: [String: [String]] = [:]
        await withTaskGroup(of: (String, [String]?).self) { group in
            var next = 0
            func add() {
                guard next < toRun.count else { return }
                let job = toRun[next]
                next += 1
                group.addTask {
                    let output = try? await Git.run(
                        WorktreeConflicts.arguments(job.oursTip, job.theirsTip), in: repo, success: [0, 1], timeout: 10, outputLimit: 65_536)
                    return (job.key, output.flatMap(WorktreeConflicts.parse))
                }
            }
            for _ in 0..<4 { add() }
            for await (key, files) in group {
                if let files { answers[key] = files }
                add()
            }
        }
        guard !Task.isCancelled else { return }
        if conflictCache.count + answers.count > Self.maxConflictCache { conflictCache = [:] }
        conflictCache.merge(answers) { _, new in new }
        var found: [String: [WorktreeConflict]] = [:]
        for job in jobs {
            guard let files = conflictCache[job.key], !files.isEmpty else { continue }
            found[job.theirs, default: []].append(WorktreeConflict(other: job.ours, files: files, isBase: job.isBase))
            if !job.isBase { found[job.ours, default: []].append(WorktreeConflict(other: job.theirs, files: files, isBase: false)) }
        }
        conflicts = found
    }

    /// One worktree's state, read with bounded git calls; what can't be
    /// read is left unknown.
    nonisolated static func status(of worktree: Worktree, base: String?) async -> WorktreeStatus {
        let path = worktree.path
        func git(_ arguments: [String]) async -> String? {
            try? await Git.run(arguments, in: path, timeout: 10, outputLimit: 4096)
        }
        var status = WorktreeStatus(base: base)
        if let base, !worktree.isDetached, let counts = await git(["rev-list", "--left-right", "--count", "\(base)...HEAD"]).flatMap(WorktreeStatus.parseLeftRight) {
            status.ahead = counts.ahead
            status.behind = counts.behind
        }
        if let stat = await git(["diff", "--shortstat", "HEAD"]) {
            let parsed = WorktreeStatus.parseShortstat(stat)
            status.files = parsed.files
            status.insertions = parsed.insertions
            status.deletions = parsed.deletions
        }
        status.lastCommit = await git(["log", "-1", "--format=%ct"]).flatMap(WorktreeStatus.parseCommitTime)
        return status
    }

    /// What needs you in `worktree`: its agent asking, its checks failed,
    /// changes asked for — the order Worktrees lists them in.
    package func attention(of worktree: Worktree, tabs: [Tab]) -> WorktreeAttention {
        if tabs.contains(where: { $0.activity.mark == .waiting }) { return .agentWaiting }
        guard !worktree.isMain, let pr = worktree.branch.flatMap({ pullRequests[$0] }), pr.state == .open || pr.state == .draft else { return .none }
        if pr.checks.overall == .failing { return .checksFailed }
        if pr.reviewDecision == .changesRequested { return .changesRequested }
        return .none
    }

    /// What the selected tab shows, and why (set by the window).
    @Published package var showing: (root: URL, reason: CheckoutReason)?
    /// A directory inside the repository (the file tree's root).
    package private(set) var anchor: URL?

    package func setAnchor(_ url: URL?) {
        guard url != anchor else { return }
        anchor = url
        Task { await refresh() }
    }

    /// Re-lists worktrees. Outside a repository the list is simply empty.
    /// `fetch` first runs `git fetch --prune` (network), so merges made on
    /// the remote show up.
    /// `fetch` also asks GitHub again for pull requests.
    package func refresh(fetch: Bool = false) async {
        guard let anchor else {
            worktrees = []
            merged = [:]
            pullRequests = [:]
            return
        }
        if fetch { await MergedWorktrees.fetch(in: anchor) }
        let listed = (try? await Git.run(["worktree", "list", "--porcelain"], in: anchor)).map(Worktree.parse(porcelain:)) ?? []
        // Not in a repository (or in a worktree git can't follow): nothing
        // to ask GitHub about, and no error to show for it.
        guard let repo = listed.first(where: { $0.isMain })?.path else {
            guard anchor == self.anchor else { return }
            worktrees = []
            merged = [:]
            pullRequests = [:]
            pullRequestError = nil
            return
        }
        // The selected tab is in a checkout — the Start card's first step —
        // said before GitHub is asked about it.
        if anchor == self.anchor { Start.shared.note(.inRepository) }
        var merged = await MergedWorktrees.find(in: anchor, worktrees: listed)
        let pullRequests = await pullRequests(in: repo, force: fetch)
        let branches = listed.filter { !$0.isMain }.compactMap(\.branch)
        let tips = await Self.branchTips(in: repo)
        merged.merge(MergedWorktrees.mergedByPullRequest(pullRequests, branches: branches, tips: tips)) { git, _ in git }
        // A tab switch may have moved the anchor while git ran.
        guard anchor == self.anchor else { return }
        worktrees = listed
        self.merged = merged
        self.pullRequests = pullRequests
        pullRequestError = pullRequestErrors[repo]
        await readViewer(in: repo, list: pullRequests)
    }

    /// Asks gh again for the current repository's pull requests (CI moves on
    /// while nothing local changes).
    package func refreshPullRequests() async {
        if let repo = main?.path { pullRequestCache[repo] = nil }
        await refresh()
    }

    /// `repo`'s pull requests by branch as this list reads them — what a
    /// list under a minute old said, else gh asked once — and why there are
    /// none: an agent's `git_task_status` (GitMCP) polls nothing of its own.
    package func pullRequestList(in repo: URL) async -> (byBranch: [String: PullRequestSummary], error: String?) {
        let list = await pullRequests(in: repo, force: false)
        return (list, pullRequestErrors[repo])
    }

    /// Open pull requests asked for at most — more than a repository has open.
    package static let maxOpenPullRequests = 500

    private func pullRequests(in repo: URL, force: Bool) async -> [String: PullRequestSummary] {
        if !force, let cached = pullRequestCache[repo], Date().timeIntervalSince(cached.at) < Self.pullRequestMaxAge {
            return cached.byBranch
        }
        do {
            // Every open one, then the newest of all for the merged: the
            // newest 60 alone left out every open pull request older than
            // the last 60 merged — a busy repository showed 1 of 7.
            let open = try await GitHub.run(
                ["pr", "list", "--state", "open", "--limit", "\(Self.maxOpenPullRequests)", "--json", PullRequestSummary.listFields], in: repo)
            let recent = try await GitHub.run(
                ["pr", "list", "--state", "all", "--limit", "60", "--json", PullRequestSummary.listFields], in: repo)
            let byBranch = PullRequestSummary.byBranch(
                PullRequestSummary.merged(try PullRequestSummary.parseList(open), try PullRequestSummary.parseList(recent)))
            pullRequestCache[repo] = (Date(), byBranch)
            pullRequestErrors[repo] = nil
            return byBranch
        } catch {
            // What gh said last time stands only while there is no list:
            // a failed refresh of a list we have keeps showing the list.
            pullRequestErrors[repo] = pullRequestCache[repo] == nil ? error.localizedDescription : nil
            return pullRequestCache[repo]?.byBranch ?? [:]
        }
    }

    private static func branchTips(in repo: URL) async -> [String: String] {
        let output = (try? await Git.run(["for-each-ref", "--format=%(refname:short)%00%(objectname)", "refs/heads"], in: repo)) ?? ""
        var tips: [String: String] = [:]
        for line in output.split(separator: "\n") {
            let fields = line.split(separator: "\0").map(String.init)
            if fields.count == 2 { tips[fields[0]] = fields[1] }
        }
        return tips
    }

    /// Linked worktrees there is no reason to keep: merged, or their
    /// directory already gone.
    package var cleanable: [Worktree] {
        worktrees.filter { !$0.isMain && ($0.isPrunable || $0.branch.map { merged[$0] != nil } == true) }
    }

    /// The main worktree — where new worktrees are created from.
    package var main: Worktree? { worktrees.first { $0.isMain } }
}
