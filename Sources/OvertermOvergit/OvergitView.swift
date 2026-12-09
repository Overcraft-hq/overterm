import AppKit
import SwiftUI

/// What the Overgit panel asks the window to do.
package struct OvergitActions {
    /// Show this commit in the right-hand pane.
    package var showCommit: (Commit) -> Void
    /// Check a branch out in the checkout the panel is about.
    package var checkOut: (BranchRef) -> Void
    /// A new worktree (and a tab) on this branch.
    package var newWorktree: (BranchRef) -> Void
    /// The right pane on the current checkout's pull request.
    package var showPullRequest: () -> Void
    /// A pull request on github.com.
    package var openPullRequest: (PullRequestSummary) -> Void
    /// Any pull request of the repository, in the right-hand pane.
    package var showPullRequestNumber: (PullRequestSummary) -> Void = { _ in }
    package var applyStash: (Stash) -> Void
    package var dropStash: (Stash) -> Void
    /// The changes pane, for the working tree.
    package var showChanges: () -> Void
    /// The changes pane, at one file's diff.
    package var showChangedFile: (ChangedFile) -> Void = { _ in }
    /// What `head` has that `base` doesn't, in the right-hand pane.
    package var compare: (_ base: String, _ head: String) -> Void = { _, _ in }
    /// Review tabs: commits `from` through `to` (either order), a branch
    /// against the base, a pull request.
    package var reviewCommits: (_ from: String, _ to: String) -> Void = { _, _ in }
    package var reviewBranch: (String) -> Void = { _ in }
    package var reviewPullRequest: (Int) -> Void = { _ in }
    /// Pull, push, branches, commits, tags, stashes (`overgit(_:)`).
    package var git: (OvergitCommand) -> Void = { _ in }
    /// Create Pull Request…, for the branch that has none.
    package var createPullRequest: () -> Void
    /// A stash's changes in the right-hand pane, before it is applied (GIT-G9).
    package var showStash: (Stash) -> Void = { _ in }
    /// A ref's commit in the right-hand pane — a tag's (GIT-U3).
    package var showRef: (String) -> Void = { _ in }
    /// A pull request's head in a worktree of its own, a tab there (GIT-G12).
    package var newTaskFromPullRequest: (PullRequestSummary) -> Void = { _ in }
    /// Restack, Push Stack, Retarget (Branches ▸ Stacks).
    package var stacks = StackActions()

    package func with(stacks: StackActions) -> OvergitActions {
        var actions = self
        actions.stacks = stacks
        return actions
    }

    /// A conflicted file in the editor at its first conflict, and the
    /// conflicts to the checkout's agent — who that is, nil when several
    /// or none (GIT-U5).
    package var openConflict: (ChangedFile) -> Void = { _ in }
    package var askToResolve: () -> Void = {}
    package var conflictAgent: () -> String? = { nil }

    package func with(
        openConflict: @escaping (ChangedFile) -> Void, askToResolve: @escaping () -> Void, conflictAgent: @escaping () -> String?
    ) -> OvergitActions {
        var actions = self
        actions.openConflict = openConflict
        actions.askToResolve = askToResolve
        actions.conflictAgent = conflictAgent
        return actions
    }

    package func with(showStash: @escaping (Stash) -> Void) -> OvergitActions {
        var actions = self
        actions.showStash = showStash
        return actions
    }

    package func with(newTaskFromPullRequest: @escaping (PullRequestSummary) -> Void) -> OvergitActions {
        var actions = self
        actions.newTaskFromPullRequest = newTaskFromPullRequest
        return actions
    }

    package func with(showRef: @escaping (String) -> Void) -> OvergitActions {
        var actions = self
        actions.showRef = showRef
        return actions
    }

    package init(
        showCommit: @escaping (Commit) -> Void, checkOut: @escaping (BranchRef) -> Void, newWorktree: @escaping (BranchRef) -> Void, showPullRequest: @escaping () -> Void,
        openPullRequest: @escaping (PullRequestSummary) -> Void, showPullRequestNumber: @escaping (PullRequestSummary) -> Void = { _ in }, applyStash: @escaping (Stash) -> Void,
        dropStash: @escaping (Stash) -> Void, showChanges: @escaping () -> Void, showChangedFile: @escaping (ChangedFile) -> Void = { _ in },
        compare: @escaping (_ base: String, _ head: String) -> Void = { _, _ in }, reviewCommits: @escaping (_ from: String, _ to: String) -> Void = { _, _ in },
        reviewBranch: @escaping (String) -> Void = { _ in }, reviewPullRequest: @escaping (Int) -> Void = { _ in }, git: @escaping (OvergitCommand) -> Void = { _ in },
        createPullRequest: @escaping () -> Void = {}
    ) {
        self.createPullRequest = createPullRequest
        self.showCommit = showCommit
        self.checkOut = checkOut
        self.newWorktree = newWorktree
        self.showPullRequest = showPullRequest
        self.openPullRequest = openPullRequest
        self.showPullRequestNumber = showPullRequestNumber
        self.applyStash = applyStash
        self.dropStash = dropStash
        self.showChanges = showChanges
        self.showChangedFile = showChangedFile
        self.compare = compare
        self.reviewCommits = reviewCommits
        self.reviewBranch = reviewBranch
        self.reviewPullRequest = reviewPullRequest
        self.git = git
    }
}

/// Overgit: one git home in the sidebar — where you are, what has
/// happened, what branches there are, what is in flight, and the worktrees
/// that used to have a panel of their own.
///
/// Every section but the overview is collapsible and reads nothing while
/// it is shut (`OvergitModel`). The rows are plain: a click opens the
/// thing, the context menu does the rest.
package struct OvergitView: View {
    @ObservedObject package var model: OvergitModel
    /// The working tree's own numbers and branch — already read, once, for
    /// the title bar's badge; Overgit does not ask again.
    @ObservedObject package var diff: DiffModel
    @ObservedObject package var worktrees: WorktreeModel
    /// Which tabs are in which worktree, for the Worktrees section.
    @ObservedObject package var store: TabStore
    package let currentRoot: URL?
    package let group: TabGroup?
    @ObservedObject package var theme: ChromeTheme
    package let actions: OvergitActions
    package let worktreeActions: WorktreeActions
    /// So the header's tooltip follows a rebound key.
    @ObservedObject private var keys = Keybindings.shared
    /// What each worktree's task is for (ERA-N1).
    @ObservedObject private var tasks = TaskRecords.shared
    @ObservedObject private var branchNotes = BranchNotes.shared

    package init(
        model: OvergitModel, diff: DiffModel, worktrees: WorktreeModel, store: TabStore, currentRoot: URL?, group: TabGroup?, theme: ChromeTheme, actions: OvergitActions,
        worktreeActions: WorktreeActions
    ) {
        self._model = ObservedObject(wrappedValue: model)
        self._diff = ObservedObject(wrappedValue: diff)
        self._worktrees = ObservedObject(wrappedValue: worktrees)
        self._store = ObservedObject(wrappedValue: store)
        self.currentRoot = currentRoot
        self.group = group
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
        self.worktreeActions = worktreeActions
    }

    /// Fixed, because the graph's lines have to meet across rows.
    package static var commitRowHeight: CGFloat { ChromeMetrics.row(36) }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(title: "Overgit", group: group, theme: theme, help: model.root?.path) {
                if model.isReading {
                    ProgressView().controlSize(.small).scaleEffect(0.6).frame(width: 22, height: 22)
                }
                PanelHeaderButton(symbol: "plus", help: KeyHints.help("New Task…", command: "tasks.new", keys: keys), action: worktreeActions.newTask, theme: theme)
                PanelHeaderButton(
                    symbol: "arrow.clockwise", help: "Fetch and reload", action: reload, theme: theme)
            }
            if !model.isRepository {
                // The way into one (onboarding 7.5): Open Folder…, or a `cd`
                // the window follows.
                VStack(alignment: .leading, spacing: 8) {
                    Text(EmptyStates.overgit).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                        .fixedSize(horizontal: false, vertical: true)
                    OpenFolderButton(theme: theme, identifier: "overgit.openFolder", action: worktreeActions.openFolder)
                }
                .padding(12)
                Spacer()
            } else {
                list
            }
        }
    }

    private func reload() {
        Task {
            await worktrees.refresh(fetch: true)
            await model.refresh()
        }
    }

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    overview
                    if let error = model.error {
                        Text(verbatim: error)
                            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText)
                            .padding(.horizontal, 12).padding(.bottom, 6)
                    }
                    ForEach(OvergitModel.Section.allCases) { section in
                        OvergitSectionHeader(
                            section: section, open: model.isExpanded(section), count: count(of: section), theme: theme,
                            onToggle: { model.toggle(section) }, highlighted: model.keyFocus == .section(section)
                        )
                        .id(OvergitModel.KeyItem.section(section))
                        if model.isExpanded(section) { rows(of: section) }
                    }
                }
                .padding(.bottom, 8)
            }
            // What the keyboard moves to is brought into view; nothing else scrolls.
            .onChange(of: model.keyFocus) { _, focus in
                guard let focus else { return }
                proxy.scrollTo(focus)
            }
        }
    }

    private func count(of section: OvergitModel.Section) -> Int {
        switch section {
        case .changes: diff.files.count
        case .commits: model.commits.count
        case .branches: model.branches.count
        case .pullRequests: livePullRequests.count
        case .worktrees: worktrees.worktrees.count
        case .stashes: model.stashes.count
        case .tags: model.tags.count
        case .remotes: model.remotes.count
        case .reflog: model.reflog.count
        }
    }

    @ViewBuilder private func rows(of section: OvergitModel.Section) -> some View {
        switch section {
        case .changes:
            let ref = model.branch(named: diff.branch)
            OvergitChanges(
                diff: diff, model: model, theme: theme, ahead: ref?.ahead ?? 0, hasUpstream: ref?.upstream != nil,
                onOpen: { actions.showChangedFile($0) },
                onCommitted: { Task { await model.refresh([.commits, .branches]) } }, onPush: { actions.git(.push) },
                onOpenConflict: actions.openConflict, onAskToResolve: actions.askToResolve,
                agentName: diff.conflicts == nil ? nil : actions.conflictAgent(),
                onByReason: {
                    diff.showByReason()
                    actions.showChanges()
                })
        case .commits: commits
        case .branches: branches
        case .pullRequests: pullRequests
        case .worktrees:
            // Each worktree's state, read only while this shows (GIT-N6).
            worktreeRows
                .onAppear { worktrees.readStatuses() }
                .onChange(of: worktrees.worktrees) { _, _ in worktrees.readStatuses() }
                .onChange(of: diff.refreshCount) { _, _ in worktrees.readStatuses() }
        case .stashes: stashes
        case .tags: tags
        case .remotes: remotes
        case .reflog: reflog
        }
    }

    /// Where you are: the branch, how it stands against its upstream, what
    /// is uncommitted, and the pull request if there is one.
    private var overview: some View {
        OvergitOverview(
            branch: diff.branch, ref: model.branch(named: diff.branch), badge: diff.badge,
            pullRequest: diff.branch.flatMap { worktrees.pullRequests[$0] }, tracking: model.tracking, inProgress: model.inProgress,
            running: model.running, undo: model.undo, theme: theme, onChanges: actions.showChanges, onPullRequest: actions.showPullRequest,
            onCommand: actions.git,
            onCommit: { if !model.isExpanded(.changes) { model.toggle(.changes) } }, onCreatePullRequest: actions.createPullRequest)
    }

    // MARK: Commits

    @ViewBuilder private var commits: some View {
        CommitSearchField(model: model, theme: theme)
        if let results = model.searchResults {
            // Found commits don't make a graph: their rows go without one.
            if results.isEmpty {
                OvergitEmpty(text: model.isSearching ? "Searching…" : "No commit matches", theme: theme)
            } else {
                ForEach(results) { commit in
                    CommitRowView(
                        commit: commit, row: nil, lanes: 0, isSelected: model.selected == commit.sha, theme: theme,
                        onOpen: {
                            model.clicked(.commit(commit.sha))
                            actions.showCommit(commit)
                        }
                    ) {
                        OvergitMenuEntries(OvergitMenus.commit(commit, current: diff.branch, model: model, actions: actions))
                    }
                    .background { if model.keyFocus == .commit(commit.sha) { OvergitKeyAnchor(model: model) } }
                    .id(OvergitModel.KeyItem.commit(commit.sha))
                }
            }
        } else if model.commits.isEmpty {
            OvergitEmpty(text: "No commits yet", theme: theme)
        } else {
            let lanes = model.gutterLanes
            ForEach(Array(model.commits.enumerated()), id: \.element.id) { index, commit in
                CommitRowView(
                    commit: commit, row: model.graphRow(at: index), lanes: lanes,
                    isSelected: model.selected == commit.sha, theme: theme,
                    onOpen: {
                        model.clicked(.commit(commit.sha))
                        actions.showCommit(commit)
                    }
                ) {
                    OvergitMenuEntries(OvergitMenus.commit(commit, current: diff.branch, model: model, actions: actions))
                }
                .background { if model.keyFocus == .commit(commit.sha) { OvergitKeyAnchor(model: model) } }
                .id(OvergitModel.KeyItem.commit(commit.sha))
            }
            if model.hasOlderCommits {
                OlderCommitsRow(model: model, theme: theme)
                    .background { if model.keyFocus == .olderCommits { OvergitKeyAnchor(model: model) } }
                    .id(OvergitModel.KeyItem.olderCommits)
            }
        }
    }

    // MARK: Branches

    @ViewBuilder private var branches: some View {
        if model.branches.isEmpty {
            OvergitEmpty(text: "No branches", theme: theme)
        } else {
            if model.branchQuery.isEmpty {
                OvergitStacksView(snapshot: model.stacks, current: diff.branch, theme: theme, actions: actions, stackActions: actions.stacks)
            }
            BranchSearchField(model: model, theme: theme)
            let found = BranchTree.matching(model.branches, query: model.branchQuery)
            // Searching, every folder a match is in is open: the matches show.
            let open = model.branchQuery.isEmpty ? model.expandedBranchFolders : BranchTree.folders(of: found)
            if found.isEmpty { OvergitEmpty(text: "No branch matches", theme: theme) }
            ForEach(BranchTree.rows(found, expanded: open)) { node in
                BranchRowView(
                    model: model,
                    node: node, isCurrent: node.branch?.name == diff.branch && node.branch?.isRemote == false,
                    isOpen: open.contains(node.id), theme: theme,
                    onToggle: {
                        if model.expandedBranchFolders.contains(node.id) {
                            model.expandedBranchFolders.remove(node.id)
                        } else {
                            model.expandedBranchFolders.insert(node.id)
                        }
                    },
                    actions: actions, current: diff.branch)
            }
        }
    }

    // MARK: Pull requests

    private var livePullRequests: [PullRequestSummary] {
        worktrees.pullRequests.values
            .filter { $0.state == .open || $0.state == .draft }
            .sorted { $0.number > $1.number }
    }

    @ViewBuilder private var pullRequests: some View {
        if let error = worktrees.pullRequestError {
            OvergitEmpty(text: error, theme: theme)
        } else if livePullRequests.isEmpty {
            OvergitEmpty(text: "No open pull requests", theme: theme)
        } else {
            // Needs your review, yours, the rest (GIT-G4) — one list without gh's login.
            ForEach(PullRequestSummary.grouped(livePullRequests, me: worktrees.viewerLogin), id: \.title) { group in
                if let title = group.title {
                    Text(verbatim: title.uppercased())
                        .font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
                        .padding(.leading, 26).padding(.top, 4).padding(.bottom, 1)
                }
                ForEach(group.pullRequests, id: \.number) { pr in
                    PullRequestRowView(
                        pullRequest: pr, isCurrent: pr.branch == diff.branch, theme: theme,
                        // In the right-hand pane, whichever it is; ↗ for GitHub.
                        onOpen: { actions.showPullRequestNumber(pr) },
                        onOpenExternally: { actions.openPullRequest(pr) },
                        onReview: { actions.reviewPullRequest(pr.number) }, onNewTask: { actions.newTaskFromPullRequest(pr) },
                        me: worktrees.viewerLogin)
                }
            }
        }
    }

    // MARK: Worktrees — the panel that used to have an icon of its own

    @ViewBuilder private var worktreeRows: some View {
        if worktrees.worktrees.isEmpty {
            OvergitEmpty(text: "No worktrees", theme: theme)
        } else {
            // What needs you first (GIT-N6), each with its own git state.
            let tabsOf: (Worktree) -> [Tab] = { worktree in
                store.tabs.filter { tab in
                    let directory = tab.attachedCheckout?.path ?? tab.agentDirectory ?? tab.workingDirectory
                    return directory.map { Worktree.containing($0, in: worktrees.worktrees)?.path == worktree.path } ?? false
                }
            }
            ForEach(WorktreeAttention.ordered(worktrees.worktrees) { worktrees.attention(of: $0, tabs: tabsOf($0)) }) { worktree in
                WorktreeRowView(
                    worktree: worktree,
                    isCurrent: currentRoot?.standardizedFileURL == worktree.path.standardizedFileURL,
                    tabs: tabsOf(worktree),
                    reason: worktrees.showing.flatMap {
                        $0.root.standardizedFileURL == worktree.path.standardizedFileURL ? $0.reason : nil
                    },
                    merged: worktree.branch.flatMap { worktrees.merged[$0] },
                    pullRequest: worktree.branch.flatMap { worktrees.pullRequests[$0] },
                    status: worktrees.statuses[worktree.path], attention: worktrees.attention(of: worktree, tabs: tabsOf(worktree)),
                    conflicts: worktree.isMain ? [] : worktree.branch.flatMap { worktrees.conflicts[$0] } ?? [],
                    task: tasks.record(for: TaskRecord.key(worktree.path)).flatMap { $0.task.isEmpty ? nil : $0.task },
                    note: branchNotes.note(repo: worktrees.main.map { BranchNotes.repoName(main: $0.path) }, branch: worktree.branch)
                        .map { ($0, branchNotes.openTasks($0).count) },
                    theme: theme, actions: worktreeActions
                )
                // Where the keyboard stands (A11Y-U2).
                .overlay {
                    if model.keyFocus == .worktree(worktree.path.path) {
                        RoundedRectangle(cornerRadius: 5).stroke(theme.accentText.opacity(0.8), lineWidth: 1.5).padding(.horizontal, 4)
                    }
                }
                .background { if model.keyFocus == .worktree(worktree.path.path) { OvergitKeyAnchor(model: model) } }
                .id(OvergitModel.KeyItem.worktree(worktree.path.path))
            }
            if let note = worktrees.conflictCheckNote {
                OvergitEmpty(text: note, theme: theme)
            }
            if !worktrees.cleanable.isEmpty {
                Button(action: worktreeActions.cleanUp) {
                    HStack(spacing: 4) {
                        Image(systemName: "arrow.triangle.merge").font(.system(size: ChromeMetrics.text(9)))
                        Text(verbatim: "Clean up \(worktrees.cleanable.count) merged")
                    }
                    .font(.system(size: ChromeMetrics.text(11)))
                    .padding(.horizontal, 12)
                    .frame(height: ChromeMetrics.row(24))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(TabStatusStyle.merged)
            }
        }
    }

    // MARK: Stashes, tags, remotes

    @ViewBuilder private var stashes: some View {
        if model.stashes.isEmpty {
            OvergitEmpty(text: "Nothing stashed", theme: theme)
        } else {
            ForEach(model.stashes) { stash in
                StashRowView(stash: stash, theme: theme, actions: actions)
            }
        }
    }

    /// Where HEAD has been (GIT-N8): its commit on a press, Reset Here… and Branch Here… on its menu.
    @ViewBuilder private var reflog: some View {
        if model.reflog.isEmpty {
            OvergitEmpty(text: "No reflog", theme: theme)
        } else {
            ForEach(model.reflog) { entry in
                OvergitPlainRow(
                    symbol: "clock.arrow.circlepath", title: entry.subject, detail: "\(entry.selector) · \(entry.relative)", trailing: entry.shortSHA,
                    theme: theme, help: "\(entry.selector) · \(entry.shortSHA) · \(entry.subject)",
                    onTap: { actions.showRef(entry.sha) }
                )
                .contextMenu {
                    Button("Reset Here…") { actions.git(.resetHere(entry.sha)) }
                        .help("git reset --keep: the branch to this commit, uncommitted changes kept — asked first")
                    Button("Branch Here…") { actions.git(.newBranch(from: entry.sha)) }
                    Divider()
                    Button("Show Commit") { actions.showRef(entry.sha) }
                }
            }
        }
    }

    @ViewBuilder private var tags: some View {
        if model.tags.isEmpty {
            OvergitEmpty(text: "No tags", theme: theme)
        } else {
            ForEach(model.tags) { tag in
                OvergitPlainRow(
                    symbol: "tag", title: tag.name, detail: tag.subject, trailing: tag.sha, theme: theme,
                    help: "\(tag.name) · \(tag.sha)",
                    // Its commit in the right-hand pane (GIT-U3): the tag's ref, never a branch of its name.
                    onTap: { actions.showRef(OvergitRowTap.tagRef(tag.name)) }
                )
                .contextMenu {
                    Button("Check Out (Detached)") { actions.git(.checkOutCommit(tag.name)) }
                    Button("Push to Remote") { actions.git(.pushTag(tag)) }
                        .help("To the current branch's remote, as git would push it; asked when there are several")
                    Button("Delete…", role: .destructive) { actions.git(.deleteTag(tag)) }
                    Divider()
                    CompareMenuItems(ref: tag.name, model: model, actions: actions)
                }
            }
        }
    }

    @ViewBuilder private var remotes: some View {
        if model.remotes.isEmpty {
            OvergitEmpty(text: "No remotes", theme: theme)
        } else {
            ForEach(model.remotes) { remote in
                OvergitPlainRow(
                    symbol: "cloud", title: remote.name, detail: remote.host ?? remote.url, trailing: nil, theme: theme,
                    help: remote.url
                )
                .contextMenu {
                    Button("Fetch") { actions.git(.fetchRemote(remote)) }
                    Button("Copy URL") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(remote.url, forType: .string)
                    }
                }
            }
        }
    }
}

// MARK: - The pieces

/// A collapsible section's title row.
package struct OvergitSectionHeader: View {
    package let section: OvergitModel.Section
    package let open: Bool
    package let count: Int
    @ObservedObject package var theme: ChromeTheme
    package let onToggle: () -> Void
    /// The keyboard stands on it (A11Y-U2).
    package var highlighted = false
    @State private var hovering = false

    package var body: some View {
        Button(action: onToggle) {
            HStack(spacing: 5) {
                Image(systemName: open ? "chevron.down" : "chevron.right")
                    .font(.system(size: ChromeMetrics.text(8), weight: .semibold)).frame(width: 10)
                Image(systemName: section.symbol).font(.system(size: ChromeMetrics.text(10))).frame(width: 14)
                Text(section.title)
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                    .textCase(.uppercase)
                if count > 0 {
                    Text(verbatim: "\(count)")
                        .font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                        .foregroundStyle(theme.text3)
                }
                Spacer(minLength: 0)
            }
            .foregroundStyle(theme.text2)
            .padding(.leading, 8)
            .padding(.trailing, 8)
            .frame(height: ChromeMetrics.row(28))
            .background(
                RoundedRectangle(cornerRadius: 6).fill(highlighted ? theme.rowSel : (hovering ? theme.rowHover : .clear)).padding(.horizontal, 4)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
    }
}

/// What a section says when it has nothing in it.
package struct OvergitEmpty: View {
    package let text: String
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        Text(verbatim: text)
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.text3)
            .lineLimit(3)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.leading, 26)
            .padding(.trailing, 10)
            .padding(.vertical, 4)
    }
}

/// Under the last commit while git has more (GIT-U9): the next page, as
/// many as the setting lists, read and laid into the graph.
struct OlderCommitsRow: View {
    @ObservedObject var model: OvergitModel
    @ObservedObject var theme: ChromeTheme
    @State private var hovering = false

    var body: some View {
        let page = max(1, Settings.shared.overgitCommits)
        let isKey = model.keyFocus == .olderCommits
        HStack(spacing: 6) {
            Image(systemName: "ellipsis.circle").font(.system(size: ChromeMetrics.text(10))).frame(width: 14).foregroundStyle(theme.text3)
            Text(verbatim: model.isReadingOlder ? "Reading older commits…" : "Older commits…")
                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).lineLimit(1)
            Text(verbatim: "the next \(page)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.leading, 32)
        .padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(26))
        .background(
            RoundedRectangle(cornerRadius: 6).fill(isKey ? theme.rowSel : (hovering ? theme.rowHover : .clear)).padding(.horizontal, 4)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { press() }
        .help("Read the next \(page) commits, older than the last one listed" as String)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "Older commits, the next \(page)"))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { press() }
        .accessibilityIdentifier("overgit.olderCommits")
    }

    private func press() {
        model.clicked(.olderCommits)
        Task { await model.readOlderCommits() }
    }
}

/// A row with nothing clever about it: a glyph, a name, a note.
package struct OvergitPlainRow: View {
    package let symbol: String
    package let title: String
    package let detail: String
    package let trailing: String?
    @ObservedObject package var theme: ChromeTheme
    package var help: String?
    package var onTap: (() -> Void)?
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 6) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10))).frame(width: 14).foregroundStyle(theme.text3)
            Text(verbatim: title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
            if !detail.isEmpty {
                Text(verbatim: detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.tail)
            }
            Spacer(minLength: 0)
            if let trailing {
                Text(verbatim: trailing)
                    .font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(theme.text3)
                    .lineLimit(1).fixedSize()
            }
        }
        .padding(.leading, 32)
        .padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(26))
        .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { onTap?() }
        .help(help ?? title)
        // GIT-U15: one element; a button where it does something.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [title, detail, trailing ?? ""].filter { !$0.isEmpty }.joined(separator: ", ")))
        .accessibilityAddTraits(onTap == nil ? [] : .isButton)
        .accessibilityAction { onTap?() }
    }
}
