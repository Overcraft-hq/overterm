import AppKit
import SwiftUI

/// What the file tree asks the window to do with an entry.
package struct FileTreeActions {
    /// Quick Look on the entry.
    package var quickLook: (URL) -> Void
    /// Type the entry's path into the selected terminal.
    package var insertPath: (URL) -> Void
    /// Show a file in the editor pane.
    package var openInEditor: (URL) -> Void
    /// Open a file in the app picked for files (ExternalOpener), asking
    /// which the first time.
    package var openExternally: (URL) -> Void
    /// Open a new tab whose shell starts in this folder.
    package var newTab: (URL) -> Void
    /// The path as the selected tab's shell would write it (relative to its
    /// cwd when inside it).
    package var relativePath: (URL) -> String
    /// A new file or folder in this folder, asking for its name.
    package var newFile: (URL) -> Void = { _ in }
    /// The file's commits in Overgit (GIT-G7).
    package var fileHistory: (URL) -> Void = { _ in }
    package var newFolder: (URL) -> Void = { _ in }
    /// Asks for a new name.
    package var rename: (URL) -> Void = { _ in }
    /// Moves it to the Trash, after asking.
    package var trash: (URL) -> Void = { _ in }
    /// A row dropped on a folder (EDIT-G7): moved into it, or copied when
    /// the third is true (⌥ held at the drop).
    package var transfer: (URL, URL, Bool) -> Void = { _, _, _ in }
    /// A copy beside it, named as Finder names one.
    package var duplicate: (URL) -> Void = { _ in }
    /// Run… (EDIT-N5): the checkout's targets and the file's snippets,
    /// one typed into the selected terminal.
    package var run: (URL) -> Void = { _ in }

    package init(
        quickLook: @escaping (URL) -> Void = { _ in },
        insertPath: @escaping (URL) -> Void, openInEditor: @escaping (URL) -> Void, openExternally: @escaping (URL) -> Void, newTab: @escaping (URL) -> Void, relativePath: @escaping (URL) -> String,
        newFile: @escaping (URL) -> Void = { _ in }, newFolder: @escaping (URL) -> Void = { _ in }, rename: @escaping (URL) -> Void = { _ in }, trash: @escaping (URL) -> Void = { _ in },
        fileHistory: @escaping (URL) -> Void = { _ in }, transfer: @escaping (URL, URL, Bool) -> Void = { _, _, _ in },
        duplicate: @escaping (URL) -> Void = { _ in }, run: @escaping (URL) -> Void = { _ in }
    ) {
        self.quickLook = quickLook
        self.run = run
        self.fileHistory = fileHistory
        self.transfer = transfer
        self.duplicate = duplicate
        self.insertPath = insertPath
        self.openInEditor = openInEditor
        self.openExternally = openExternally
        self.newTab = newTab
        self.relativePath = relativePath
        self.newFile = newFile
        self.newFolder = newFolder
        self.rename = rename
        self.trash = trash
    }
}

/// What the worktree list asks the window to do.
package struct WorktreeActions {
    /// Go to a tab in this worktree, or open one.
    package var open: (Worktree) -> Void
    package var newTab: (Worktree) -> Void
    package var newAgentTab: (Worktree, Agent) -> Void
    package var remove: (Worktree) -> Void
    /// Pin the selected tab's sidebar and diff to this worktree.
    package var attach: (Worktree) -> Void
    /// Back to following the agent / shell.
    package var detach: () -> Void
    package var newTask: () -> Void
    /// Remove the merged (and vanished) linked worktrees, after confirming.
    package var cleanUp: () -> Void
    /// The right pane on the current checkout's pull request.
    package var showPullRequest: () -> Void
    /// File ▸ Open Folder…: what a panel outside a repository offers (onboarding 7.5).
    package var openFolder: () -> Void
    // GIT-N6: a worktree's own verbs, from its row.
    /// Merge the base into it — asked first.
    package var updateFromBase: (Worktree) -> Void = { _ in }
    /// Push its branch (publishing it the first time).
    package var push: (Worktree) -> Void = { _ in }
    /// Its pull request: shown when there is one, else Create Pull Request… in it.
    package var openPullRequest: (Worktree) -> Void = { _ in }
    /// A review tab of its branch against the base.
    package var review: (Worktree) -> Void = { _ in }
    /// Finish Task: its review, pull request, stack, tabs and removal, in the right slot (AGT-N2).
    package var finish: (Worktree) -> Void = { _ in }
    /// Archive Task… (#61): its worktree removed, its branch and task kept to restore.
    package var archive: (Worktree) -> Void = { _ in }
    /// The repository's run command (#61), nil when it has none.
    package var runCommand: (Worktree) -> String? = { _ in nil }
    /// That command typed in a new tab of the worktree.
    package var run: (Worktree) -> Void = { _ in }
    /// Its compose stack, said ("stack 3/4 up"), nil without one — the window's, from Docker's model.
    package var stack: (Worktree) -> String? = { _ in nil }
    /// Open in Container: a tab in the worktree's Linux container, Claude Code started there.
    package var openInContainer: (Worktree) -> Void = { _ in }
    /// Whether that is offered for it: Docker on, not a macOS project.
    package var offersContainer: (Worktree) -> Bool = { _ in false }
    /// Its branch's note in the vault, opened — made the first time (NOTE-N1).
    package var openBranchNote: (Worktree) -> Void = { _ in }

    package init(
        open: @escaping (Worktree) -> Void, newTab: @escaping (Worktree) -> Void, newAgentTab: @escaping (Worktree, Agent) -> Void, remove: @escaping (Worktree) -> Void,
        attach: @escaping (Worktree) -> Void, detach: @escaping () -> Void, newTask: @escaping () -> Void, cleanUp: @escaping () -> Void, showPullRequest: @escaping () -> Void,
        openFolder: @escaping () -> Void = {}
    ) {
        self.openFolder = openFolder
        self.open = open
        self.newTab = newTab
        self.newAgentTab = newAgentTab
        self.remove = remove
        self.attach = attach
        self.detach = detach
        self.newTask = newTask
        self.cleanUp = cleanUp
        self.showPullRequest = showPullRequest
    }

    /// The same actions with `change` made to them — the window's GIT-N6 verbs.
    package func with(_ change: (inout WorktreeActions) -> Void) -> WorktreeActions {
        var copy = self
        change(&copy)
        return copy
    }
}

/// What the snippet list asks the window to do.
package struct SnippetActions {
    /// Use it: type it in (run: and press Return), asking for placeholder
    /// values first if it has any.
    package var use: (Snippet, _ run: Bool) -> Void
    /// Open the editor; nil for a new snippet.
    package var edit: (Snippet?) -> Void
    /// Delete…: asked first, naming it (EDIT-U10).
    package var delete: (Snippet) -> Void
    /// The repository's own (EDIT-N6): Save to This Repository… (`move`
    /// false) and Move to This Repository… of a global snippet, asked first.
    package var toRepository: (Snippet, _ move: Bool) -> Void = { _, _ in }
    /// Add Snippet… into the repository's file, asked first.
    package var addToRepository: () -> Void = {}
    /// The repository's file in the editor.
    package var openRepositoryFile: () -> Void = {}

    package init(use: @escaping (Snippet, _ run: Bool) -> Void, edit: @escaping (Snippet?) -> Void, delete: @escaping (Snippet) -> Void = { _ in }) {
        self.use = use
        self.edit = edit
        self.delete = delete
    }

    package func with(_ change: (inout SnippetActions) -> Void) -> SnippetActions {
        var copy = self
        change(&copy)
        return copy
    }
}

/// What the Snippets panel's History list asks the window to do (EDIT-N7).
package struct HistoryActions {
    /// Typed into the focused terminal — and run, when `run`.
    package var use: (HistoryEntry, _ run: Bool) -> Void
    /// The snippet editor, its command filled in.
    package var saveAsSnippet: (HistoryEntry) -> Void
    /// Out of the history, as ⌘K's Forget does it.
    package var forget: (HistoryEntry) -> Void

    package init(
        use: @escaping (HistoryEntry, _ run: Bool) -> Void, saveAsSnippet: @escaping (HistoryEntry) -> Void,
        forget: @escaping (HistoryEntry) -> Void
    ) {
        self.use = use
        self.saveAsSnippet = saveAsSnippet
        self.forget = forget
    }
}

/// What the Sessions panel asks the window to do.
package struct SessionActions {
    /// Go to the tab it runs in, else resume it in a new tab there.
    package var resume: (AgentSession) -> Void
    /// Always a new tab, even when it runs somewhere.
    package var resumeInNewTab: (AgentSession) -> Void
    package var refresh: () -> Void
    /// Its transcript, read only, in the right slot (AGT-N5).
    package var show: (AgentSession) -> Void

    package init(
        resume: @escaping (AgentSession) -> Void, resumeInNewTab: @escaping (AgentSession) -> Void, refresh: @escaping () -> Void,
        show: @escaping (AgentSession) -> Void = { _ in }
    ) {
        self.resume = resume
        self.resumeInNewTab = resumeInNewTab
        self.refresh = refresh
        self.show = show
    }
}

/// What the sidebar can show, one at a time — the rail down its left
/// edge picks between them (`SidebarRail`).
package enum SidebarPanel: String, CaseIterable, Identifiable, Sendable {
    case files, git, sessions, snippets, api, notes, database, docker, kubernetes, terraform, browser, tabs

    package var id: String { rawValue }

    /// The rail's icons, in the user's order (`general.sidebarOrder`): each
    /// optional panel's only while Settings has it on.
    @MainActor package static var shown: [SidebarPanel] { order.filter(\.isEnabled) }

    /// Every panel, in the order the rail draws them.
    @MainActor package static var order: [SidebarPanel] { ordered(Settings.shared.value("general.sidebarOrder")?.list ?? []) }

    /// The panels in the order `names` gives: names it doesn't know (or
    /// gives twice) are passed over, and panels it leaves out keep their
    /// place at the end — a new panel turns up in an old order.
    package static func ordered(_ names: [String]) -> [SidebarPanel] {
        var panels: [SidebarPanel] = []
        for name in names {
            guard let panel = SidebarPanel(rawValue: name), !panels.contains(panel) else { continue }
            panels.append(panel)
        }
        return panels + allCases.filter { !panels.contains($0) }
    }

    /// `order` with `panel` moved `offset` places among `visible` — past
    /// the next one you can see, not a hidden one between the two.
    package static func moving(_ panel: SidebarPanel, by offset: Int, in order: [SidebarPanel], visible: [SidebarPanel]) -> [SidebarPanel] {
        guard let at = visible.firstIndex(of: panel), visible.indices.contains(at + offset),
            let from = order.firstIndex(of: panel), let to = order.firstIndex(of: visible[at + offset])
        else { return order }
        var moved = order
        moved.remove(at: from)
        moved.insert(panel, at: to)
        return moved
    }

    /// Moves the panel in the rail and writes the order to settings.json.
    @MainActor package static func move(_ panel: SidebarPanel, by offset: Int) {
        let moved = moving(panel, by: offset, in: order, visible: shown)
        Settings.shared.set("general.sidebarOrder", .list(moved.map(\.rawValue)))
    }

    /// The toggle that shows the panel; nil for Files and Overgit, which
    /// are always there.
    package var toggleKey: String? {
        switch self {
        case .api: "api.enabled"
        case .notes: "notes.enabled"
        case .database: "database.enabled"
        case .docker: "docker.enabled"
        case .kubernetes: "kubernetes.enabled"
        case .terraform: "terraform.enabled"
        case .browser: "browser.enabled"
        case .tabs: "general.verticalTabs"
        case .sessions: "general.sessions"
        case .snippets: "general.snippets"
        case .files, .git: nil
        }
    }

    @MainActor package var isEnabled: Bool { toggleKey.map { Settings.shared.bool($0) } ?? true }

    /// The Settings page its switch is on, as the schema files it; nil for Files and Overgit.
    package var settingsSection: SettingsSection? { toggleKey.flatMap { key in SettingsSchema.byKey[key]?.section } }

    /// What the stored choice means. `worktrees` had an icon of its own
    /// until Overgit took it in; somebody who left the sidebar there finds
    /// their worktrees where they went, not an empty panel.
    package init(stored: String?) {
        switch stored {
        case "worktrees": self = .git
        default: self = stored.flatMap(SidebarPanel.init(rawValue:)) ?? .files
        }
    }

    /// The glyph in the rail. Overgit draws its own mark instead (`icon`),
    /// but keeps a symbol for anywhere a plain one is wanted.
    ///
    /// One symbol each, no `.fill` twin: three of the four have none, and a
    /// set that changes shape for the open panel reads as four different
    /// icons rather than one of them being on.
    package var symbol: String {
        switch self {
        case .files: "doc.on.doc"
        case .git: "arrow.triangle.branch"
        case .sessions: "bubble.left.and.bubble.right"
        case .snippets: "curlybraces"
        case .api: "arrow.left.arrow.right"
        case .notes: "note.text"
        case .database: "cylinder.split.1x2"
        case .docker: "shippingbox"
        case .kubernetes: "helm"
        case .terraform: "square.stack.3d.up"
        case .browser: "globe"
        case .tabs: "list.bullet.rectangle"
        }
    }

    /// The glyph as the rail draws it: the open panel's is a shade heavier,
    /// which is all the weight the selection needs beside its bar.
    @ViewBuilder package func icon(selected: Bool, compact: Bool = false) -> some View {
        switch self {
        // Wider than the symbols beside it: a drawn mark with this much
        // air in it reads a size smaller than Apple's do.
        case .git: OvergitMark().frame(width: compact ? 16 : 19, height: compact ? 16 : 19)
        default: Image(systemName: symbol).font(.system(size: compact ? 13 : 15, weight: selected ? .semibold : .regular))
        }
    }

    /// The command that shows the panel, for the rail's tooltip (DISC-U4).
    /// Docker's and Kubernetes' panels have theirs too (CON-G6).
    package var commandID: String? {
        switch self {
        case .files: "files.show"
        case .git: "overgit.show"
        case .sessions: "sessions.show"
        case .snippets: "snippets.show"
        case .api: "api.show"
        case .notes: "notes.show"
        case .database: "database.show"
        case .terraform: "terraform.show"
        case .browser: "browser.panel"
        case .tabs: "tabs.list"
        case .docker: "docker.panel"
        case .kubernetes: "kubernetes.panel"
        }
    }

    package var title: String {
        switch self {
        case .git: "Overgit"
        case .api: "API"
        default: rawValue.capitalized
        }
    }
}

/// A file tree row, dragged: its file URL.
package enum FileTreeDrag {
    package static func item(for url: URL) -> NSItemProvider {
        let provider = NSItemProvider(object: url as NSURL)
        provider.suggestedName = url.lastPathComponent
        return provider
    }

    /// The file URLs a drop holds, handed over on the main thread once
    /// every one is read: a bucket's upload, a container's copy.
    package static func urls(_ providers: [NSItemProvider], done: @escaping @MainActor ([URL]) -> Void) {
        let lock = NSLock()
        nonisolated(unsafe) var urls: [URL] = []
        let group = DispatchGroup()
        for provider in providers {
            group.enter()
            _ = provider.loadObject(ofClass: URL.self) { url, _ in
                if let url, url.isFileURL { lock.withLock { urls.append(url) } }
                group.leave()
            }
        }
        group.notify(queue: .main) { MainActor.assumeIsolated { done(lock.withLock { urls }) } }
    }
}

/// One worktree, in Overgit's Worktrees section: the branch, what is
/// happening in it, and everything you can do to it.
package struct WorktreeRowView: View {
    package let worktree: Worktree
    package let isCurrent: Bool
    /// The tabs working in this checkout, so the row says what is going on
    /// in it rather than only that it exists.
    package let tabs: [Tab]
    /// Why the selected tab shows this worktree, when it does.
    package let reason: CheckoutReason?
    package let merged: MergedWorktrees.Reason?
    package let pullRequest: PullRequestSummary?
    /// Its own git state (GIT-N6), nil until read.
    package let status: WorktreeStatus?
    /// What needs you in it, said first.
    package let attention: WorktreeAttention
    /// Branches it would conflict with if merged (GIT-N7).
    package let conflicts: [WorktreeConflict]
    /// What its task's record says it is for (ERA-N1), if New Task made it.
    package var task: String?
    /// Its branch's note, when the vault's loaded index has one, with how
    /// many of its tasks are open (NOTE-N1).
    package var note: (path: String, open: Int)?
    @ObservedObject package var theme: ChromeTheme
    package let actions: WorktreeActions
    @State private var hovering = false

    package init(
        worktree: Worktree, isCurrent: Bool, tabs: [Tab], reason: CheckoutReason?, merged: MergedWorktrees.Reason?, pullRequest: PullRequestSummary?,
        status: WorktreeStatus? = nil, attention: WorktreeAttention = .none, conflicts: [WorktreeConflict] = [], task: String? = nil,
        note: (path: String, open: Int)? = nil, theme: ChromeTheme, actions: WorktreeActions
    ) {
        self.task = task
        self.note = note
        self.status = status
        self.conflicts = conflicts
        self.attention = attention
        self.worktree = worktree
        self.isCurrent = isCurrent
        self.tabs = tabs
        self.reason = reason
        self.merged = merged
        self.pullRequest = pullRequest
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
    }

    private var mergedHelp: String {
        switch merged {
        case .upstreamGone: "Merged — its branch was deleted on the remote"
        case .mergedInto(let base): "Merged into \(base)"
        case .pullRequestMerged(let number): "Pull request #\(number) merged"
        case nil: ""
        }
    }

    /// What its tabs are doing, in one line. A blocked agent is the thing
    /// worth crossing the sidebar for, so it is named and coloured.
    private var subtitle: (text: String, color: Color)? {
        guard !tabs.isEmpty else { return nil }
        if let blocked = tabs.first(where: { $0.activity.mark == .waiting }) {
            return ("Agent waiting · \(blocked.title)", theme.orangeText)
        }
        let names = tabs.map(\.title).joined(separator: ", ")
        return (names, tabs.contains(where: \.activity.isWorking) ? theme.text2 : theme.text3)
    }

    private var top: some View {
        HStack(spacing: 6) {
            Image(systemName: worktree.isMain ? "house" : "arrow.triangle.branch")
                .font(.system(size: ChromeMetrics.text(10)))
                .frame(width: 14)
            Text(worktree.displayName)
                .font(.system(size: ChromeMetrics.text(12), weight: isCurrent ? .semibold : .regular))
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer(minLength: 4)
            switch reason {
            case .attached:
                Image(systemName: "pin.fill").font(.system(size: ChromeMetrics.text(9))).help("Attached to this tab")
            case .agent(let agent):
                Image(systemName: agent.symbol).font(.system(size: ChromeMetrics.text(9))).foregroundStyle(TabStatusStyle.signal)
                    .help("\(agent.name) is working here" as String)
            default:
                EmptyView()
            }
            if let pullRequest, !worktree.isMain {
                HStack(spacing: 2) {
                    CIGlyph(overall: pullRequest.checks.overall).font(.system(size: ChromeMetrics.text(8), weight: .bold))
                    Text(verbatim: "#\(pullRequest.number)").font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                        .foregroundStyle(StatePill.color(pullRequest.state))
                }
                .fixedSize()
                .help("#\(pullRequest.number) \(pullRequest.title)" as String)
            }
            if let note {
                Button {
                    actions.openBranchNote(worktree)
                } label: {
                    HStack(spacing: 2) {
                        Image(systemName: "note.text").font(.system(size: ChromeMetrics.text(9)))
                        if note.open > 0 {
                            Text(verbatim: "\(note.open)").font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                        }
                    }
                }
                .buttonStyle(.plain)
                .fixedSize()
                .help(BranchNoteMark.help(open: note.open))
                .accessibilityLabel(BranchNoteMark.help(open: note.open))
                .accessibilityIdentifier("worktree.note")
            }
            if merged != nil {
                Image(systemName: "arrow.triangle.merge").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(TabStatusStyle.merged)
                    .help(mergedHelp)
            } else if worktree.isPrunable {
                Image(systemName: "questionmark.folder").font(.system(size: ChromeMetrics.text(9))).help("Its folder is gone")
            }
            if worktree.isLocked {
                Image(systemName: "lock.fill").font(.system(size: ChromeMetrics.text(9))).help("Locked")
            }
        }
        .foregroundStyle(isCurrent ? theme.text : theme.text2)
    }

    /// The state line: ahead/behind, uncommitted, the last commit's age, the
    /// review's verdict and the stack (GIT-N6).
    @ViewBuilder private var stateLine: some View {
        let now = Date()
        let review: (String, Color)? =
            switch pullRequest?.reviewDecision {
            case .approved: ("approved", DiffColors.added)
            case .changesRequested: ("changes requested", theme.orangeText)
            case .reviewRequired: ("review required", theme.text3)
            case nil: nil
            }
        let stack = actions.stack(worktree)
        if status != nil || review != nil || stack != nil || attention != .none || !conflicts.isEmpty {
            HStack(spacing: 6) {
                if let said = attention.said {
                    Text(verbatim: said).foregroundStyle(theme.orangeText)
                }
                if let conflict = WorktreeConflict.summary(conflicts) {
                    Text(verbatim: conflict).foregroundStyle(theme.orangeText)
                        .help(WorktreeConflict.help(conflicts))
                }
                if let status {
                    Text(verbatim: status.summary(now: now)).foregroundStyle(status.isDirty ? theme.text2 : theme.text3)
                        .help(status.help(now: now))
                }
                if let review, pullRequest?.state == .open || pullRequest?.state == .draft {
                    Text(verbatim: review.0).foregroundStyle(review.1)
                }
                if let stack { Text(verbatim: stack).foregroundStyle(theme.text3) }
            }
            .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
            .lineLimit(1)
            .truncationMode(.tail)
            .padding(.leading, 20)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("worktree.state.\(worktree.displayName)")
        }
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            top
            if let task {
                Text(verbatim: task.split(whereSeparator: \.isNewline).first.map(String.init) ?? task)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text2)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .padding(.leading, 20)
                    .help(task)
                    .accessibilityIdentifier("worktree.task")
            }
            stateLine
            if let subtitle {
                Text(subtitle.text)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(subtitle.color)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .padding(.leading, 20)
            }
        }
        .padding(.vertical, 5)
        .padding(.horizontal, 12)
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(isCurrent ? theme.rowSel : (hovering ? theme.rowHover : .clear))
                .padding(.horizontal, 4)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { actions.open(worktree) }
        .contextMenu {
            if reason == .attached {
                Button("Detach from This Tab") { actions.detach() }
            } else {
                Button("Attach to This Tab") { actions.attach(worktree) }
            }
            Divider()
            Button("New Tab Here") { actions.newTab(worktree) }
            if let command = actions.runCommand(worktree) {
                Button(TaskScripts.runTitle(command)) { actions.run(worktree) }
            }
            ForEach(Agent.allCases) { agent in
                Button("New \(agent.name) Tab Here" as String) { actions.newAgentTab(worktree, agent) }
            }
            if actions.offersContainer(worktree) {
                Button("Open in Container") { actions.openInContainer(worktree) }
            }
            if let pullRequest {
                Divider()
                if isCurrent { Button("Show Pull Request #\(pullRequest.number)" as String) { actions.showPullRequest() } }
                if let url = pullRequest.url { Button("Open #\(pullRequest.number) on GitHub" as String) { NSWorkspace.shared.open(url) } }
            }
            if worktree.branch != nil && !worktree.isMain {
                Divider()
                Button("Update from \(WorktreeStatus.shortBase(status?.base))…" as String) { actions.updateFromBase(worktree) }
                Button(status?.ahead == nil && pullRequest == nil ? "Push (Publish)" : "Push") { actions.push(worktree) }
                Button(pullRequest.map { "Pull Request #\($0.number)" } ?? "Create Pull Request…") { actions.openPullRequest(worktree) }
                Button("Review Its Changes") { actions.review(worktree) }
                Button("Finish Task…") { actions.finish(worktree) }
                Button("Archive Task…") { actions.archive(worktree) }
            }
            if worktree.branch != nil {
                Button(note == nil ? "New Branch Note" : "Open Branch Note") { actions.openBranchNote(worktree) }
            }
            Divider()
            Button("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([worktree.path]) }
            Button("Copy Path") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(worktree.path.path, forType: .string)
            }
            if !worktree.isMain {
                Divider()
                Button("Remove Worktree…") { actions.remove(worktree) }
                if merged != nil || worktree.isPrunable {
                    Button("Clean Up Merged Worktrees…") { actions.cleanUp() }
                }
            }
        }
        .help(worktree.path.path)
    }
}
