import AppKit
import Combine
import Foundation

/// What Overgit knows about the checkout you are in: its history, its
/// branches, its stashes, its tags, its remotes.
///
/// Laziness is the whole design. The panel is one of five in the sidebar
/// and most of the time it is not the one on screen, so nothing is read
/// unless the panel is showing **and** the section asking is open — the
/// inbox's rule ("the column is only polled while it is open"), applied a
/// section at a time. Opening a section reads just that section; closing
/// one keeps what it had, because reopening it should not blink.
///
/// Pull requests are not read here at all: `WorktreeModel` already asks
/// `gh` once a minute for the whole repository, and a second asker would
/// double the rate limit for the same answer.
@MainActor
package final class OvergitModel: ObservableObject {
    /// The panel's collapsible parts, in the order they are drawn. The
    /// overview above them is not one: it is always there.
    package enum Section: String, CaseIterable, Identifiable {
        case changes, commits, branches, pullRequests, worktrees, stashes, tags, remotes, reflog

        package var id: String { rawValue }

        package var title: String {
            switch self {
            case .changes: "Changes"
            case .commits: "Commits"
            case .branches: "Branches"
            case .pullRequests: "Pull Requests"
            case .worktrees: "Worktrees"
            case .stashes: "Stashes"
            case .tags: "Tags"
            case .remotes: "Remotes"
            case .reflog: "Reflog"
            }
        }

        package var symbol: String {
            switch self {
            case .changes: "plusminus.circle"
            case .commits: "clock.arrow.circlepath"
            case .branches: "arrow.triangle.branch"
            case .pullRequests: "arrow.triangle.pull"
            case .worktrees: "square.split.2x1"
            case .stashes: "tray.full"
            case .tags: "tag"
            case .remotes: "cloud"
            case .reflog: "arrow.uturn.backward.circle"
            }
        }

        /// Asked of git, rather than of something the window already has.
        /// The changes are DiffModel's, the pull requests and worktrees WorktreeModel's.
        package var isRead: Bool { self != .pullRequests && self != .worktrees && self != .changes }
    }

    private static let sectionsKey = "overgitSections"
    private static let defaultSections: Set<Section> = [.changes, .commits, .branches, .pullRequests, .worktrees]

    @Published package private(set) var commits: [Commit] = []
    @Published package private(set) var graph: [GraphRow] = []
    /// The list ends where the setting's count does, and git has more
    /// (GIT-U9): "Older commits…" is drawn under the last one.
    @Published package private(set) var hasOlderCommits = false
    /// "Older commits…" is reading its page.
    @Published package private(set) var isReadingOlder = false
    /// Pages read past the setting's count: every refresh reads that many
    /// more, so a file saved doesn't take the older commits away again.
    package private(set) var olderPages = 0
    /// How many commits were listed when "Older commits…" was pressed while
    /// another read ran: that read's follow-up brings the page, and the
    /// keyboard on the row goes on to its first commit then.
    private var olderAskedAt: Int?
    @Published package private(set) var branches: [BranchRef] = []
    /// The stacks the branches make (`BranchStacks`): read with the
    /// branches, only while Branches is open and the panel shows.
    @Published package private(set) var stacks = StackSnapshot()
    /// The window's pull requests by branch (`WorktreeModel`'s, the list it
    /// asks gh for anyway): their bases place stacked branches. Set by the
    /// window; never asked of gh here.
    package private(set) var pullRequests: [String: PullRequestSummary] = [:]
    private let stackReader = StackReader()
    @Published package private(set) var stashes: [Stash] = []
    @Published package private(set) var tags: [TagRef] = []
    @Published package private(set) var remotes: [Remote] = []
    /// Where HEAD has been (GIT-N8), newest first — read only while its section is open.
    @Published package private(set) var reflog: [ReflogEntry] = []
    /// The way back from the last move or deletion a command of the panel's made (GIT-N8).
    @Published package var undo: OvergitUndo?
    /// The folder is not in a repository: the panel says so instead of
    /// showing seven empty sections.
    @Published package private(set) var isRepository = false
    /// What git said when it refused, in its own words.
    @Published package private(set) var error: String?
    @Published package private(set) var isReading = false
    /// The checked-out branch against its upstream, for Pull and Push —
    /// read every refresh, whichever sections are open.
    @Published package private(set) var tracking = BranchTracking()
    /// A merge, rebase, cherry-pick or revert stopped half way.
    @Published package private(set) var inProgress: GitInProgress?
    /// What a command of the panel's is doing ("Pulling…"), while it runs.
    @Published package var running: String?
    /// Which sections are open, remembered between launches.
    @Published package private(set) var expanded: Set<Section>
    /// Which folders of the branch tree are open (`feature`, `origin`).
    @Published package var expandedBranchFolders: Set<String> = []
    /// The Branches section's filter: the names holding its words.
    @Published package var branchQuery = ""
    /// The commit whose detail the right-hand pane is showing.
    @Published package var selected: String?

    /// The Commits section's search (CommitSearch): the commits already read
    /// filter at once, and `git log` searches the whole history after a pause.
    @Published package var commitQuery = "" {
        didSet { if commitQuery != oldValue { searchCommits() } }
    }
    /// A branch, tag or commit picked with "Select for Compare".
    @Published package var compareBase: String?
    /// A commit picked as one end of a run to review (Review from Here…).
    @Published package var reviewStart: Commit?
    /// What the search found — nil while there is no query.
    @Published package private(set) var searchResults: [Commit]?
    @Published package private(set) var isSearching = false
    private var search: Task<Void, Never>?

    /// Set while the panel is the one on screen and the sidebar is open.
    package var visible = false {
        didSet {
            guard visible != oldValue, visible else { return }
            Task { await refresh() }
        }
    }

    package private(set) var root: URL?
    /// Guards against two reads at once, and remembers that another was
    /// asked for while one ran — `UsageModel` and `DiffModel` both do this.
    private var reading = false
    private var again: Set<Section> = []

    package init() {
        let saved = AppEnvironment.defaults.stringArray(forKey: Self.sectionsKey)
        expanded = saved.map { Set($0.compactMap(Section.init(rawValue:))) } ?? Self.defaultSections
    }

    /// The checkout the panel is about — the same one the sidebar's file
    /// tree and the changes pane follow.
    package func setRoot(_ url: URL?) {
        guard url?.standardizedFileURL != root?.standardizedFileURL else { return }
        root = url
        // Another checkout's upstream would send a push to the wrong place.
        tracking = BranchTracking()
        commits = []
        graph = []
        hasOlderCommits = false
        olderPages = 0
        olderAskedAt = nil
        branches = []
        stacks = StackSnapshot()
        stashes = []
        tags = []
        remotes = []
        reflog = []
        // Another checkout's undo would move the wrong branch.
        undo = nil
        error = nil
        isRepository = false
        selected = nil
        commitQuery = ""
        searchResults = nil
        guard visible else { return }
        Task { await refresh() }
    }

    package func isExpanded(_ section: Section) -> Bool { expanded.contains(section) }

    // MARK: The keyboard (A11Y-U2, GIT-U1)

    /// What the keyboard can stand on: each section's title, the files
    /// under an open Changes — conflicted, staged, not — and the commits
    /// under an open Commits, the search's when one is shown.
    package enum KeyItem: Hashable {
        case section(Section)
        case commit(String)
        case conflict(String)
        case change(String, staged: Bool)
        /// A worktree under an open Worktrees, by its folder's path.
        case worktree(String)
        /// "Older commits…" under the last commit (GIT-U9).
        case olderCommits
    }

    /// Where the keyboard is, while the panel has it.
    @Published package var keyFocus: KeyItem?
    /// `c`: the commit message is asked for the keyboard — taken by the
    /// field once it is drawn, then cleared.
    @Published package var wantsCommitFocus = false
    /// The questions a row's menu asks — the right click's and `m`'s alike.
    @Published package var discarding: ChangedFile?
    @Published package var taking: (file: ChangedFile, side: MergeConflict.Side)?
    @Published package var markingAnyway: ChangedFile?
    /// The row the keyboard stands on, as AppKit has it: where `m` opens
    /// its menu. Not published — nothing is drawn from it.
    package weak var keyAnchor: NSView?
    /// The window's: the sidebar takes the keyboard — a click on a row
    /// does that, nothing that only redraws one.
    package var takeKeyboard: () -> Void = {}

    /// A row clicked: the keyboard stands there, in the sidebar.
    package func clicked(_ item: KeyItem) {
        keyFocus = item
        takeKeyboard()
    }

    /// `changes`: Changes' rows, `OvergitChangeList.keyItems`; `worktrees`:
    /// Worktrees' rows, from the window's `WorktreeModel`.
    package func keyItems(changes: [KeyItem] = [], worktrees: [KeyItem] = []) -> [KeyItem] {
        Section.allCases.flatMap { section -> [KeyItem] in
            guard isExpanded(section) else { return [.section(section)] }
            switch section {
            case .changes: return [.section(section)] + changes
            case .commits:
                let older: [KeyItem] = searchResults == nil && hasOlderCommits ? [.olderCommits] : []
                return [.section(section)] + (searchResults ?? commits).map { .commit($0.sha) } + older
            case .worktrees: return [.section(section)] + worktrees
            default: return [.section(section)]
            }
        }
    }

    /// ↓/↑ (j/k): the next or previous item; a commit stood on is selected.
    package func moveKeyFocus(by step: Int, changes: [KeyItem] = [], worktrees: [KeyItem] = []) {
        let items = keyItems(changes: changes, worktrees: worktrees)
        guard !items.isEmpty else { return }
        let at = keyFocus.flatMap { items.firstIndex(of: $0) }
        let next = at.map { min(max($0 + step, 0), items.count - 1) } ?? (step > 0 ? 0 : items.count - 1)
        keyFocus = items[next]
        if case .commit(let sha) = items[next] { selected = sha }
    }

    /// → opens the section stood on, ← closes it — or, on a row, closes
    /// its section and stands on its title.
    package func setKeySectionOpen(_ open: Bool) {
        switch keyFocus {
        case .section(let section) where isExpanded(section) != open: toggle(section)
        case .commit where !open, .olderCommits where !open: close(.commits)
        case .conflict where !open, .change where !open: close(.changes)
        case .worktree where !open: close(.worktrees)
        default: break
        }
    }

    private func close(_ section: Section) {
        keyFocus = .section(section)
        if isExpanded(section) { toggle(section) }
    }

    /// The commit the keyboard stands on.
    package var keyCommit: Commit? {
        guard case .commit(let sha) = keyFocus else { return nil }
        return (searchResults ?? commits).first { $0.sha == sha }
    }

    /// The file the keyboard stands on, from Changes' own list.
    package func keyFile(in files: [ChangedFile], conflicts: ConflictProgress?) -> ChangedFile? {
        switch keyFocus {
        case .conflict(let path): conflicts?.unresolved.first { $0.path == path }
        case .change(let path, _): files.first { $0.path == path }
        default: nil
        }
    }

    /// Opening a section reads it; closing one keeps what it read.
    package func toggle(_ section: Section) {
        if expanded.contains(section) {
            expanded.remove(section)
        } else {
            expanded.insert(section)
            if visible { Task { await refresh([section]) } }
        }
        AppEnvironment.defaults.set(expanded.map(\.rawValue).sorted(), forKey: Self.sectionsKey)
    }

    /// `sections` nil means every open one.
    package func refresh(_ sections: Set<Section>? = nil) async {
        guard let root, visible else { return }
        let wanted = (sections ?? Set(Section.allCases)).intersection(expanded).filter(\.isRead)
        guard !wanted.isEmpty || sections == nil else { return }
        guard !reading else {
            again.formUnion(wanted)
            return
        }
        reading = true
        isReading = true
        defer { finishReading() }

        let inside =
            (try? await Git.run(["rev-parse", "--is-inside-work-tree"], in: root))?
            .trimmingCharacters(in: .whitespacesAndNewlines) == "true"
        guard root.standardizedFileURL == self.root?.standardizedFileURL else { return }
        isRepository = inside
        guard inside else {
            error = nil
            return
        }

        // Cheap, and what the overview's buttons and banner stand on.
        let upstream = try? await Git.run(BranchTracking.arguments, in: root)
        let counts = upstream == nil ? nil : try? await Git.run(BranchTracking.countArguments, in: root)
        let gitDir = (try? await Git.run(["rev-parse", "--absolute-git-dir"], in: root))?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard root.standardizedFileURL == self.root?.standardizedFileURL else { return }
        let nowTracking = BranchTracking.parse(upstream: upstream, counts: counts)
        if tracking != nowTracking { tracking = nowTracking }
        let state = gitDir.flatMap { GitInProgress.read(gitDir: URL(fileURLWithPath: $0)) }
        if inProgress != state { inProgress = state }

        var failure: String?
        func run(_ arguments: [String], outputLimit: Int = 8 << 20) async -> String? {
            do {
                return try await Git.run(arguments, in: root, outputLimit: outputLimit)
            } catch let error as GitError {
                failure = failure ?? error.stderr.split(separator: "\n").first.map(String.init)
                return nil
            } catch {
                return nil
            }
        }

        let limit = commitLimit
        let allRefs = Settings.shared.overgitAllRefs
        var read: [Section: String] = [:]
        for section in Section.allCases where wanted.contains(section) {
            switch section {
            case .commits: read[.commits] = await run(CommitLog.arguments(limit: limit, allRefs: allRefs), outputLimit: (8 << 20) * (1 + olderPages))
            case .branches: read[.branches] = await run(Refs.branchArguments())
            case .stashes: read[.stashes] = await run(Stashes.arguments)
            case .tags: read[.tags] = await run(Refs.tagArguments())
            case .remotes: read[.remotes] = await run(Refs.remoteArguments)
            case .reflog: read[.reflog] = await run(ReflogEntry.arguments())
            case .pullRequests, .worktrees, .changes: break
            }
        }
        // A tab switch may have moved the root while git ran.
        guard root.standardizedFileURL == self.root?.standardizedFileURL else { return }

        if let output = read[.commits] {
            commits = CommitLog.parse(output)
            graph = GraphLayout.rows(for: commits)
            hasOlderCommits = commits.count >= limit
            if let listed = olderAskedAt { keyPastOlderCommits(listed: listed) }
        }
        if let output = read[.branches] {
            branches = Refs.parse(branches: output)
            let snapshot = await stackReader.read(branches: branches, pullRequests: pullRequests, in: root)
            guard root.standardizedFileURL == self.root?.standardizedFileURL else { return }
            if snapshot != stacks { stacks = snapshot }
        }
        if let output = read[.stashes] { stashes = Stashes.parse(output) }
        if let output = read[.tags] { tags = Refs.parse(tags: output) }
        if let output = read[.remotes] { remotes = Refs.parse(remotes: output) }
        if let output = read[.reflog] { reflog = ReflogEntry.parse(output) }
        error = failure
    }

    /// A section opened while a read ran is read next — however that read
    /// ended: an early return used to drop it, and the section stayed empty.
    private func finishReading() {
        reading = false
        isReading = false
        let pending = again
        again = []
        if !pending.isEmpty { Task { await refresh(pending) } }
    }

    /// How many commits a refresh reads: the setting's, and a page of as
    /// many again for each "Older commits…" pressed.
    package var commitLimit: Int {
        let page = max(1, Settings.shared.overgitCommits)
        return page * (1 + olderPages)
    }

    /// "Older commits…" (GIT-U9): the next page, after the commits listed —
    /// `log --skip` — and the graph laid out again over the whole list.
    /// While another read runs, that one's follow-up reads the longer list.
    package func readOlderCommits() async {
        guard let root, visible, hasOlderCommits, !isReadingOlder, searchResults == nil else { return }
        olderPages += 1
        guard !reading else {
            // The read running may be a shorter one: the follow-up reads
            // the page, and the keyboard goes on to it then.
            olderAskedAt = commits.count
            again.insert(.commits)
            return
        }
        reading = true
        isReadingOlder = true
        defer {
            isReadingOlder = false
            finishReading()
        }
        let page = max(1, Settings.shared.overgitCommits)
        let listed = commits
        let arguments = CommitLog.arguments(limit: page, allRefs: Settings.shared.overgitAllRefs, skip: listed.count)
        guard let output = try? await Git.run(arguments, in: root, outputLimit: 8 << 20),
            root.standardizedFileURL == self.root?.standardizedFileURL
        else { return }
        let older = CommitLog.parse(output)
        commits = CommitLog.appending(older, to: listed)
        graph = GraphLayout.rows(for: commits)
        hasOlderCommits = older.count >= page
        keyPastOlderCommits(listed: listed.count)
    }

    /// The keyboard on "Older commits…" goes on to the first commit its
    /// page brought, past the `listed` ones; with nothing brought and
    /// nothing older, to the section's title. A list no longer than before
    /// (a shorter read that ran while the page was asked for) waits for
    /// the read that brings it.
    private func keyPastOlderCommits(listed: Int) {
        guard keyFocus == .olderCommits else {
            olderAskedAt = nil
            return
        }
        if commits.count > listed {
            let first = commits[listed]
            keyFocus = .commit(first.sha)
            selected = first.sha
            olderAskedAt = nil
        } else if !hasOlderCommits {
            keyFocus = .section(.commits)
            olderAskedAt = nil
        }
    }

    /// ⌘K's Check Out rows (GIT-U2) when the panel hasn't read the
    /// branches: read once as ⌘K opens — a person's press, not the panel
    /// reading off screen. True when it read them.
    package func readBranchesIfUnread() async -> Bool {
        guard let root, branches.isEmpty, !reading else { return false }
        guard let output = try? await Git.run(Refs.branchArguments(), in: root, outputLimit: 8 << 20) else { return false }
        guard root.standardizedFileURL == self.root?.standardizedFileURL, branches.isEmpty else { return false }
        branches = Refs.parse(branches: output)
        return !branches.isEmpty
    }

    // MARK: Searching the history

    private func searchCommits() {
        search?.cancel()
        let query = CommitSearch(commitQuery)
        guard !query.isEmpty, let root else {
            searchResults = nil
            isSearching = false
            return
        }
        // At once, from what is read; git's answer replaces it.
        searchResults = commits.filter(query.matches)
        isSearching = true
        let allRefs = Settings.shared.overgitAllRefs
        let limit = max(200, Settings.shared.overgitCommits)
        search = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 350_000_000)
            guard !Task.isCancelled else { return }
            var found = CommitLog.parse((try? await Git.run(query.arguments(limit: limit, allRefs: allRefs), in: root, outputLimit: 8 << 20)) ?? "")
            // A hash, from anywhere in the repository.
            if let sha = query.possibleSHA, !found.contains(where: { $0.sha.hasPrefix(sha) }),
                let output = try? await Git.run(CommitShow.headerArguments(sha), in: root)
            {
                found = CommitLog.parse(output) + found
            }
            guard let self, !Task.isCancelled, root == self.root else { return }
            self.searchResults = found
            self.isSearching = false
        }
    }

    /// The window's list changed (the value `@Published` emitted, never the
    /// model read back): the stacks are placed again, while they are shown.
    package func setPullRequests(_ list: [String: PullRequestSummary]) {
        guard list != pullRequests else { return }
        pullRequests = list
        guard visible, isExpanded(.branches), let root, !branches.isEmpty else { return }
        Task {
            let snapshot = await stackReader.read(branches: branches, pullRequests: list, in: root)
            guard root.standardizedFileURL == self.root?.standardizedFileURL else { return }
            if snapshot != stacks { stacks = snapshot }
        }
    }

    /// The branch's own row, for the overview card's ahead/behind.
    package func branch(named name: String?) -> BranchRef? {
        guard let name else { return nil }
        return branches.first { !$0.isRemote && $0.name == name }
    }

    /// The commit a row shows, with the graph row beside it. Both lists are
    /// built from the same read, so they are the same length — but a view
    /// must not crash if a refresh lands between two draws.
    package func graphRow(at index: Int) -> GraphRow? {
        index < graph.count ? graph[index] : nil
    }

    package var gutterLanes: Int { GraphLayout.width(of: graph) }
}
