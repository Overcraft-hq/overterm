import AppKit
import QuickLookUI
import SwiftUI

/// The left column: a rail down its edge choosing Files, Overgit, Sessions
/// or Snippets, and the chosen one filling the rest.
package struct SidebarView: View {
    @ObservedObject package var sidebar: SidebarModel
    @ObservedObject package var tree: FileTreeModel
    @ObservedObject package var worktrees: WorktreeModel
    @ObservedObject package var overgit: OvergitModel
    /// The working tree's numbers, which Overgit's overview reads rather
    /// than asking git for them a second time.
    @ObservedObject package var diff: DiffModel
    @ObservedObject package var snippets: SnippetStore
    /// The selected tab's repository's own snippets (EDIT-N6).
    @ObservedObject package var repoSnippets: RepoSnippets
    /// What this machine has run: observed only by the History list, so a
    /// finished command redraws nothing while that list isn't on screen.
    package let history: CommandHistory
    @ObservedObject package var sessions: SessionsModel
    @ObservedObject package var api: APIWorkspace
    /// Which vault the Notes panel shows: the app's, or a checkout's docs (NOTE-N10).
    @ObservedObject package var notesVaults: NotesVaultChoice
    @ObservedObject package var database: DatabaseModel
    @ObservedObject package var dockerPanel: DockerPanelModel
    @ObservedObject package var kubernetesPanel: KubernetesPanelModel
    @ObservedObject package var terraformPanel: TerraformPanelModel
    /// The Browser panel's rows (browser Stage 4).
    @ObservedObject package var browserPanel: BrowserPanelModel
    /// The tabs, for the island the panels are scoped to.
    @ObservedObject package var store: TabStore
    package let opener: ExternalOpener
    @ObservedObject package var theme: ChromeTheme
    package let actions: FileTreeActions
    package let worktreeActions: WorktreeActions
    package let overgitActions: OvergitActions
    package let snippetActions: SnippetActions
    package let historyActions: HistoryActions
    package let sessionActions: SessionActions
    package let apiActions: APIActions
    package let notesActions: NotesActions
    package let databaseActions: DatabaseActions
    package let dockerActions: DockerActions
    package let terraformActions: TerraformPanelActions
    package let browserActions: BrowserPanelActions
    /// The Kubernetes page, from the panel's header.
    package let openKubernetesPage: () -> Void
    /// The buttons at the foot of the rail: Activity, the gear, Hide.
    package let railAction: (SidebarRailAction) -> Void
    /// A press on the Start card at the panel column's foot (onboarding 7.3).
    package let startAction: (StartCardAction) -> Void
    /// The panel's keys while the sidebar has the keyboard (A11Y-U2), and
    /// the view that takes it — handed to the window, which alone gives it.
    package var onKey: (NSEvent) -> Bool = { _ in false }
    package var keyView: (NSView) -> Void = { _ in }
    /// A press on a row of the Tabs panel: go to that tab.
    package var openTab: (Tab) -> Void = { _ in }

    package var body: some View {
        HStack(spacing: 0) {
            SidebarRail(sidebar: sidebar, theme: theme, perform: railAction)
            // Put away by its icon: the column is the rail's width, and the
            // panel isn't drawn at all — nothing of it on screen to read for.
            if !sidebar.panelHidden { panelColumn }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .background(theme.card)
        .background(SidebarKeyCatcher(onKey: onKey, made: keyView))
    }

    /// The panel and the Start card under it, beside the rail.
    private var panelColumn: some View {
        GeometryReader { geometry in
            VStack(spacing: 0) {
                panel.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                // Under whichever panel shows; never a rail icon or a
                // panel of its own. Past 40% of the column, it scrolls.
                StartCardView(
                    start: .shared, theme: theme, inRepository: worktrees.main != nil, maxHeight: geometry.size.height * 0.4,
                    columnOpen: sidebar.columnOpen, anyNeedsYou: sidebar.needsYou, perform: startAction)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    /// The panel the rail has chosen.
    @ViewBuilder private var panel: some View {
        VStack(spacing: 0) {
            switch sidebar.panel {
            case .files: files
            case .git:
                OvergitView(
                    model: overgit, diff: diff, worktrees: worktrees, store: store, currentRoot: tree.root, group: group,
                    theme: theme, actions: overgitActions, worktreeActions: worktreeActions)
            case .sessions:
                SessionListView(
                    model: sessions, worktrees: worktrees, sidebar: sidebar, group: group, theme: theme, actions: sessionActions)
            case .snippets:
                SnippetListView(
                    store: snippets, repo: repoSnippets, history: history, sidebar: sidebar, group: group, theme: theme, actions: snippetActions,
                    historyActions: historyActions, checkout: historyCheckout)
            case .api: APIPanelView(workspace: api, group: group, theme: theme, actions: apiActions)
            case .notes:
                NotesPanelView(model: notesVaults.model, theme: theme, actions: notesActions, vaults: notesVaults)
                    .id(ObjectIdentifier(notesVaults.model))
            case .database:
                DatabasePanelView(model: database, store: database.store, theme: theme, actions: databaseActions, checkout: store.selected?.checkoutSource?.root.path)
            case .docker:
                DockerPanelView(
                    panel: dockerPanel, docker: .shared, checkoutCompose: dockerPanel.checkoutCompose, updates: .shared, settings: .shared,
                    theme: theme, group: group,
                    actions: dockerActions,
                    openPage: dockerActions.openPage, show: dockerActions.showContainer)
            case .kubernetes:
                KubernetesPanelView(
                    panel: kubernetesPanel, kubernetes: .shared, forwards: .shared, settings: .shared, theme: theme, group: group,
                    openPage: openKubernetesPage, openFolder: worktreeActions.openFolder)
            case .terraform:
                TerraformPanelView(panel: terraformPanel, settings: .shared, theme: theme, group: group, actions: terraformActions)
            case .browser:
                BrowserPanelView(model: browserPanel, addresses: .shared, theme: theme, group: group, actions: browserActions)
            case .tabs: TabListView(store: store, worktrees: worktrees, theme: theme, open: openTab)
            }
        }
    }

    /// What History's "This Checkout" means: the selected tab's checkout,
    /// else the folder its terminal is in.
    private var historyCheckout: String? {
        guard let tab = store.selected else { return nil }
        return tab.checkoutSource?.root.path ?? tab.terminal.workingDirectory ?? tab.workingDirectory
    }

    /// The island the selected tab is in: what every panel here is about.
    private var group: TabGroup? { store.selected.flatMap { store.group(of: $0) } }

    @ViewBuilder private var files: some View {
        header
        // The home folder, outside any repository (onboarding 7.5): what
        // to open instead, from the read the window already made.
        if EmptyStates.showsHomeStrip(
            root: tree.root, home: EmptyStates.home, checked: diff.root, notARepository: diff.notARepository)
        {
            HomeFolderStrip(theme: theme, openFolder: worktreeActions.openFolder)
        }
        if tree.root == nil {
            Spacer()
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(tree.visibleRows) { row in
                            FileRowView(
                                row: row, mark: tree.marks.mark(for: row.entry.url, isDirectory: row.entry.isDirectory), tree: tree, opener: opener,
                                theme: theme, actions: actions, anchor: sidebar.keyAnchor
                            )
                            .id(row.id)
                        }
                    }
                    .padding(.vertical, 4)
                }
                // The row the keyboard picks is brought into view.
                .onChange(of: tree.selection) { _, picked in
                    guard let picked else { return }
                    proxy.scrollTo(picked)
                }
            }
        }
    }

    private var header: some View {
        PanelHeader(title: tree.root?.lastPathComponent ?? "Files", group: group, theme: theme, help: tree.root?.path) {
            // What git says changed, from the changes pane's own read.
            PanelHeaderButton(
                symbol: tree.changedOnly ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
                help: tree.changedOnly ? "Show All Files" : "Changed Only", action: { tree.changedOnly.toggle() }, theme: theme)
            PanelHeaderButton(symbol: "arrow.clockwise", help: "Reload", action: { tree.reload() }, theme: theme)
            PanelHeaderButton(
                symbol: "rectangle.compress.vertical", help: "Collapse All", action: { tree.collapseAll() }, theme: theme)
        }
    }
}

private struct FileRowView: View {
    let row: FileRow
    /// What git says of it: a file's own change, a folder's worst under it.
    let mark: FileMark?
    @ObservedObject var tree: FileTreeModel
    /// Observed for "Open in <the app picked>".
    @ObservedObject var opener: ExternalOpener
    @ObservedObject var theme: ChromeTheme
    let actions: FileTreeActions
    /// Where `m` opens the row's menu, while the keyboard stands here.
    let anchor: RowMenuAnchor.Holder
    @State private var hovering = false
    /// A row dragged over this folder's (EDIT-G7).
    @State private var dropTargeted = false

    private var isSelected: Bool { tree.selection == row.id }

    private var nameColor: Color {
        guard !row.entry.isDirectory, let mark else { return isSelected ? theme.text : theme.text2 }
        return color(of: mark)
    }

    private func color(of mark: FileMark) -> Color {
        switch mark {
        case .modified: theme.orangeText
        case .added, .untracked: DiffColors.added
        case .conflicted: DiffColors.removed
        }
    }

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: row.isExpanded ? "chevron.down" : "chevron.right")
                .font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                .frame(width: 10)
                .opacity(row.entry.isDirectory ? 1 : 0)
            Image(systemName: row.entry.isDirectory ? "folder" : "doc")
                .font(.system(size: ChromeMetrics.text(11)))
                .frame(width: 14)
            Text(row.entry.name)
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(nameColor)
            if row.entry.isDirectory, let mark {
                Circle().fill(color(of: mark)).frame(width: 5, height: 5).help("Has changes")
                    .accessibilityElement().accessibilityLabel(Text(verbatim: "Has changes"))
            }
            // A symbolic link says where it points, a missing target in orange.
            if let target = row.entry.linkTarget {
                Text(verbatim: "→ \(target)")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(row.entry.isBrokenLink ? theme.orangeText : theme.text3)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer(minLength: 0)
        }
        .foregroundStyle(isSelected ? theme.text : theme.text2)
        .opacity(row.isIgnored && !isSelected ? 0.45 : 1)
        .padding(.leading, 8 + CGFloat(row.depth) * 14)
        .padding(.trailing, 8)
        .frame(height: ChromeMetrics.row(26))
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(isSelected ? theme.rowSel : (hovering ? theme.rowHover : .clear))
                .padding(.horizontal, 4)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { press() }
        // Simultaneous, so a plain click isn't held back for the double-click
        // interval. A folder already toggled on the single clicks; a file
        // already opened in the editor, and double-click hands it to the app
        // picked for files.
        .simultaneousGesture(
            TapGesture(count: 2).onEnded {
                if !row.entry.isDirectory { actions.openExternally(row.entry.url) }
            }
        )
        // A drag carries the file, as Finder's does: onto a terminal (its
        // path), Finder, another app.
        .onDrag { FileTreeDrag.item(for: row.entry.url) }
        // Onto a folder's row it moves there, ⌥ copies (EDIT-G7); the
        // window refuses what is outside the checkout and asks before a
        // name already there.
        .onDrop(of: [.fileURL], isTargeted: row.entry.isDirectory ? $dropTargeted : nil) { providers in
            guard row.entry.isDirectory else { return false }
            let copy = NSEvent.modifierFlags.contains(.option)
            let folder = row.entry.url
            let transfer = actions.transfer
            FileTreeDrag.urls(providers) { urls in
                for url in urls { transfer(url, folder, copy) }
            }
            return true
        }
        .overlay { if dropTargeted { SidebarKeyRing(theme: theme) } }
        .contextMenu { menu }
        .background { if isSelected { RowMenuAnchor(anchor) } }
        .help(
            row.entry.linkTarget.map { "\(row.entry.url.path) → \($0)\(row.entry.isBrokenLink ? " (missing)" : "")" } ?? row.entry.url.path
        )
        // One element a row, said whole (EDIT-U1); its action a click's.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.accessibilityLabel(mark: mark)))
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { press() }
    }

    /// A click, and VoiceOver's press: the keyboard to the tree first
    /// (EDIT-U1) — a file then takes it on to the editor.
    private func press() {
        tree.clicked(row)
        activate()
    }

    /// A folder opened or closed, a file in the editor: a click's, ↩'s.
    private func activate() {
        if row.entry.isDirectory {
            // "Changed only" keeps every folder open.
            if !tree.changedOnly { tree.toggle(row) }
        } else {
            actions.openInEditor(row.entry.url)
        }
    }

    /// Its entries' own view: Open With's apps are read as the menu is
    /// built, not on every redraw of the row.
    private var menu: some View {
        RowMenuEntries(SidebarRowMenus.file(row.entry.url, isDirectory: row.entry.isDirectory, actions: actions, opener: opener))
    }

}

/// A file's Open With submenu — the editor ↗'s right-click menu in SwiftUI
/// (ExternalOpener.menu): the apps, the one in use ticked, then Other….
/// Its own view, so LaunchServices is asked when the menu is built, not on
/// every redraw of the row.
private struct OpenWithItems: View {
    let file: URL
    @ObservedObject var opener: ExternalOpener

    var body: some View {
        ForEach(Array(opener.entries(for: file).enumerated()), id: \.offset) { _, entry in
            switch entry {
            case .app(let app, let title, let isCurrent):
                Toggle(isOn: Binding(get: { isCurrent }, set: { _ in opener.open(file, with: app) })) {
                    Label {
                        Text(verbatim: title)
                    } icon: {
                        Image(nsImage: opener.icon(for: app))
                    }
                    .labelStyle(.titleAndIcon)
                }
            case .divider:
                Divider()
            case .other:
                Button(OpenWith.otherTitle) { opener.chooseApp(for: file) }
            }
        }
    }
}

/// The agents' conversations in this repository's worktrees, newest first,
/// filtered by the field over them (AGT-N5). A click goes to the tab it
/// runs in, or resumes it in a new tab; its transcript opens in the right
/// slot from its row's button or menu.
private struct SessionListView: View {
    @ObservedObject var model: SessionsModel
    @ObservedObject var worktrees: WorktreeModel
    @ObservedObject var sidebar: SidebarModel
    let group: TabGroup?
    @ObservedObject var theme: ChromeTheme
    let actions: SessionActions

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(title: "Sessions", group: group, theme: theme) {
                if model.loading { ProgressView().controlSize(.mini) }
                PanelHeaderButton(symbol: "arrow.clockwise", help: "Reload", action: actions.refresh, theme: theme)
            }
            if !model.sessions.isEmpty {
                SessionFilterField(text: $model.filter, theme: theme)
            }
            if model.sessions.isEmpty {
                Text(verbatim: model.loading ? "" : SessionsModel.empty(in: group?.name ?? "this folder"))
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                    .accessibilityIdentifier("sessions.empty")
                if !model.loading {
                    KeyHint(EmptyStates.sessions, command: Agent.claude.newTabCommand, unbound: EmptyStates.sessionsUnbound, color: theme.text3)
                        .padding(.horizontal, 12)
                        .accessibilityIdentifier("sessions.emptyHint")
                    Text(verbatim: SessionsModel.unread)
                        .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                        .padding(.horizontal, 12).padding(.top, 8)
                }
                Spacer()
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 2) {
                            let shown = model.shown
                            if shown.isEmpty {
                                Text(verbatim: SessionsModel.noMatch(model.filter))
                                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                            }
                            ForEach(shown) { session in
                                SessionRowView(
                                    session: session, running: model.running[session.id] != nil,
                                    worktree: Worktree.containing(session.directory, in: worktrees.worktrees),
                                    keyed: sidebar.sessionKey == session.id, theme: theme, actions: actions, anchor: sidebar.keyAnchor
                                )
                                .id(session.id)
                            }
                        }
                        .padding(.bottom, 4)
                        // The list came back full: older ones a page at a time.
                        if model.canShowOlder {
                            Button("Show older") {
                                model.showOlder()
                                actions.refresh()
                            }
                            .buttonStyle(.plain)
                            .font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(theme.dimText)
                            .padding(.horizontal, 12).padding(.bottom, 6)
                            .accessibilityIdentifier("sessions.showOlder")
                        }
                        // What isn't read, said once (D-24).
                        Text(verbatim: SessionsModel.unread)
                            .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                            .padding(.horizontal, 12).padding(.bottom, 8)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityIdentifier("sessions.unread")
                    }
                    // The row the keyboard picks is brought into view.
                    .onChange(of: sidebar.sessionKey) { _, picked in
                        guard let picked else { return }
                        proxy.scrollTo(picked)
                    }
                }
            }
        }
        .onAppear(perform: actions.refresh)
        .onChange(of: worktrees.worktrees) { _, _ in actions.refresh() }
    }
}

/// The Sessions panel's filter: words in a session's title, last prompt,
/// folder or agent (`AgentSessionFilter`); the Snippets panel's the same
/// way, over a snippet's name and command (EDIT-U11).
struct SessionFilterField: View {
    @Binding var text: String
    @ObservedObject var theme: ChromeTheme
    var prompt = "Filter sessions"
    var identifier = "sessions.filter"

    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
            TextField(prompt, text: $text)
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .accessibilityIdentifier(identifier)
            if !text.isEmpty {
                Button {
                    text = ""
                } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(theme.dimText)
                }
                .buttonStyle(.plain)
                .help("Clear the filter")
            }
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.hover))
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
    }
}

private struct SessionRowView: View {
    let session: AgentSession
    let running: Bool
    let worktree: Worktree?
    /// The keyboard stands here (A11Y-U2).
    var keyed = false
    @ObservedObject var theme: ChromeTheme
    let actions: SessionActions
    /// Where `m` opens the row's menu, while the keyboard stands here.
    let anchor: RowMenuAnchor.Holder
    @State private var hovering = false

    private var title: String {
        let text = session.title ?? session.lastPrompt ?? session.id
        return text.replacingOccurrences(of: "\n", with: " ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 5) {
                if running {
                    StatusDot(.good, color: TabStatusStyle.done, label: "Running in a tab", size: 6).help("Running in a tab")
                }
                if session.agent != .claude {
                    // Which agent's, where it isn't Claude Code's.
                    Image(systemName: session.agent.symbol).font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.dimText)
                        .help(session.agent.name)
                }
                Text(verbatim: title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1)
                Spacer(minLength: 0)
                if hovering || keyed {
                    Button {
                        actions.show(session)
                    } label: {
                        Image(systemName: "text.bubble").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                    }
                    .buttonStyle(.plain)
                    .help("Show Transcript")
                    .accessibilityLabel("Show Transcript")
                }
            }
            HStack(spacing: 4) {
                Text(verbatim: worktree?.displayName ?? (session.directory as NSString).lastPathComponent).lineLimit(1).truncationMode(.middle)
                Text("·")
                Text(session.updated, format: .relative(presentation: .named)).lineLimit(1)
            }
            .font(.system(size: ChromeMetrics.text(10)))
            .foregroundStyle(theme.dimText)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 5)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 5).fill(hovering || keyed ? theme.hover : .clear).padding(.horizontal, 4))
        .overlay { if keyed { SidebarKeyRing(theme: theme) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { actions.resume(session) }
        .help(session.lastPrompt.map { "You: \($0)" } ?? session.directory)
        .contextMenu { RowMenuEntries(SidebarRowMenus.session(session, running: running, actions: actions)) }
        .background { if keyed { RowMenuAnchor(anchor) } }
    }
}

private struct SnippetListView: View {
    @ObservedObject var store: SnippetStore
    @ObservedObject var repo: RepoSnippets
    let history: CommandHistory
    @ObservedObject var sidebar: SidebarModel
    let group: TabGroup?
    @ObservedObject var theme: ChromeTheme
    let actions: SnippetActions
    let historyActions: HistoryActions
    let checkout: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(title: "Snippets", group: group, theme: theme) {
                PanelHeaderButton(symbol: "plus", help: "New Snippet", action: { actions.edit(nil) }, theme: theme)
            }
            // The snippets, or what this folder has run (EDIT-N7).
            Picker("Show", selection: $sidebar.snippetsSection) {
                ForEach(SnippetsSection.allCases, id: \.self) { section in Text(section.title).tag(section) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.small)
            .padding(.horizontal, 8)
            .padding(.bottom, 6)
            .accessibilityIdentifier("snippets.section")

            if sidebar.snippetsSection == .history {
                HistoryListView(history: history, sidebar: sidebar, theme: theme, actions: historyActions, checkout: checkout)
            } else {
                snippetList
            }
        }
    }

    /// The repository's file holds snippets.
    private var repoHasSnippets: Bool { !repo.snippets.isEmpty }

    @ViewBuilder private var snippetList: some View {
        VStack(alignment: .leading, spacing: 0) {
            if store.snippets.isEmpty, repo.root == nil {
                emptyHint
                Spacer()
            } else {
                // By name and command (EDIT-U11), the repository's too.
                if !store.snippets.isEmpty || repoHasSnippets {
                    SessionFilterField(text: $store.filter, theme: theme, prompt: "Filter snippets", identifier: "snippets.filter")
                }
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(spacing: 0) {
                            if repo.root != nil { repoSection }
                            if repo.root != nil {
                                SnippetSectionTitle(title: "My Snippets", help: store.url.path, theme: theme, identifier: "snippets.mine")
                            }
                            if store.snippets.isEmpty {
                                emptyHint
                            } else {
                                mine
                            }
                        }
                        .padding(.bottom, 4)
                    }
                    .onChange(of: sidebar.snippetKey) { _, picked in
                        guard let picked else { return }
                        proxy.scrollTo(picked)
                    }
                }
            }
        }
    }

    /// The list is empty on a first run: say what a snippet is, rather
    /// than leave the panel blank.
    private var emptyHint: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("No snippets yet").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            Text("A command you keep running, saved by name. \u{007B}\u{007B}value\u{007D}\u{007D} in one is asked for when you use it.")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            KeyHint("%@ finds a snippet by name", command: "palette.show", color: theme.text3)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }

    /// The repository's own (EDIT-N6): its file's snippets under their
    /// groups, or why there are none.
    @ViewBuilder private var repoSection: some View {
        SnippetSectionTitle(
            title: repo.label ?? "Repository", help: repo.fileURL?.path ?? "", theme: theme, identifier: "snippets.repo",
            add: actions.addToRepository)
        switch repo.state {
        case .loaded(let contents):
            let groups = repo.groups(filter: store.filter)
            if contents.snippets.isEmpty {
                SnippetNote(text: "\(RepoSnippetFile.relativePath) lists no snippets.", theme: theme, identifier: "snippets.repoEmpty")
            } else if groups.isEmpty {
                SnippetNote(text: "No snippet here matches “\(store.filter)”.", theme: theme, identifier: "snippets.repoNoMatch")
            }
            ForEach(groups, id: \.group) { group in
                if let name = group.group {
                    Text(verbatim: name)
                        .font(.system(size: ChromeMetrics.text(10), weight: .medium)).foregroundStyle(theme.text3)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12).padding(.top, 4)
                }
                ForEach(group.snippets) { snippet in
                    SnippetRowView(
                        snippet: snippet, detail: repo.entry(for: snippet)?.description, keyed: sidebar.snippetKey == snippet.id, theme: theme,
                        actions: actions, menu: SidebarRowMenus.repoSnippet(snippet, actions: actions), anchor: sidebar.keyAnchor, drop: nil
                    )
                    .id(snippet.id)
                }
            }
            ForEach(contents.skipped, id: \.self) { note in
                SnippetNote(text: note, theme: theme, identifier: "snippets.repoSkipped")
            }
        case .broken(let problem):
            SnippetNote(
                text: "\(RepoSnippetFile.relativePath) doesn't read as JSON — \(problem.text)", theme: theme, identifier: "snippets.repoBroken",
                warning: true, open: actions.openRepositoryFile)
        case .refused(let why):
            SnippetNote(text: why, theme: theme, identifier: "snippets.repoRefused", warning: true)
        case .missing, .none:
            SnippetNote(
                text: "No \(RepoSnippetFile.relativePath) here. A snippet saved to this repository goes there, asked first.", theme: theme,
                identifier: "snippets.repoMissing")
        }
    }

    @ViewBuilder private var mine: some View {
        let shown = store.shown
        if shown.isEmpty {
            Text(verbatim: "No snippet matches “\(store.filter)”.")
                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityIdentifier("snippets.noMatch")
        }
        ForEach(shown) { snippet in
            let target = snippet.id
            SnippetRowView(
                snippet: snippet, keyed: sidebar.snippetKey == snippet.id, theme: theme, actions: actions,
                menu: SidebarRowMenus.snippet(snippet, actions: actions, repository: repo.label), anchor: sidebar.keyAnchor,
                // Dragged onto another row, it takes that row's place: the saved order is the list's.
                // The snippet is the one the drag names, and only if this list has it.
                drop: { [store] moving in
                    guard moving != target, store.snippets.contains(where: { $0.id == moving }) else { return }
                    store.move(moving, onto: target)
                }
            )
            .id(snippet.id)
        }
    }
}

/// A heading inside the Snippets list: the repository's, or yours.
private struct SnippetSectionTitle: View {
    let title: String
    let help: String
    @ObservedObject var theme: ChromeTheme
    let identifier: String
    var add: (() -> Void)?

    var body: some View {
        HStack(spacing: 4) {
            Text(verbatim: title)
                .font(.system(size: ChromeMetrics.text(10), weight: .semibold)).textCase(.uppercase)
                .foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
            Spacer()
            if let add {
                Button(action: add) { Image(systemName: "plus").font(.system(size: ChromeMetrics.text(10))) }
                    .buttonStyle(.plain).foregroundStyle(theme.text2)
                    .help("Add Snippet to This Repository…")
                    .accessibilityLabel("Add Snippet to This Repository…")
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .padding(.bottom, 2)
        .help(help)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }
}

/// One sentence in the list: none here, or what is wrong with the file.
private struct SnippetNote: View {
    let text: String
    @ObservedObject var theme: ChromeTheme
    let identifier: String
    var warning = false
    var open: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: text)
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(warning ? theme.orangeText : theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            if let open { Button("Open snippets.json", action: open).controlSize(.small) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
    }
}

private struct SnippetRowView: View {
    let snippet: Snippet
    /// Beside the command: a repository snippet's description.
    var detail: String?
    /// The keyboard stands here (A11Y-U2).
    var keyed = false
    @ObservedObject var theme: ChromeTheme
    let actions: SnippetActions
    /// Its right click's menu, the keyboard's `m` the same list.
    let menu: [RowMenuEntry]
    /// Where `m` opens the row's menu, while the keyboard stands here.
    let anchor: RowMenuAnchor.Holder
    /// A list drag dropped on this row: the snippet it carries. Nil: the
    /// row isn't reordered by a drag (the repository's, in its file's order).
    let drop: (@MainActor @Sendable (UUID) -> Void)?
    @State private var hovering = false
    @State private var targeted = false

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(snippet.name).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1)
            Text(snippet.command)
                .font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                .foregroundStyle(theme.dimText)
                .lineLimit(1)
                .truncationMode(.tail)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(34))
        .background(
            RoundedRectangle(cornerRadius: 5).fill(hovering || keyed ? theme.hover : .clear).padding(.horizontal, 4)
        )
        .overlay { if keyed || targeted { SidebarKeyRing(theme: theme) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        // A click types it in without running: Return stays your call.
        .onTapGesture { actions.use(snippet, false) }
        // The drag carries the command, as a file's carries its path: on a
        // terminal it is typed in; on another row it moves there.
        .onDrag { SnippetDrag.provider(for: snippet) }
        .onDrop(of: [.plainText], isTargeted: $targeted) { providers in
            guard let drop, let provider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(SnippetDrag.mark) }) else { return false }
            SnippetDrag.loadID(from: provider, then: drop)
            return true
        }
        .contextMenu { RowMenuEntries(menu) }
        .background { if keyed { RowMenuAnchor(anchor) } }
        .help(detail.map { "\($0)\n\(snippet.command)" } ?? snippet.command)
    }
}

/// A snippet row's drag (EDIT-U11): the command, as text, and a mark
/// holding the snippet's id — what a drop on another row moves.
enum SnippetDrag {
    /// The mark's type. A drop on a row moves a snippet only when the drag
    /// has it — never for text dragged in from elsewhere. On the drag
    /// pasteboard like any type (the drop's provider is made from it); it
    /// holds the snippet's id, nothing of its command.
    static let mark = "io.github.overcraft-hq.overterm.snippet-row"

    static func provider(for snippet: Snippet) -> NSItemProvider {
        let provider = NSItemProvider(object: snippet.command as NSString)
        let id = Data(snippet.id.uuidString.utf8)
        provider.registerDataRepresentation(forTypeIdentifier: mark, visibility: .all) { done in
            done(id, nil)
            return nil
        }
        return provider
    }

    /// The id a mark holds. Pure.
    static func id(from data: Data) -> UUID? {
        UUID(uuidString: String(decoding: data, as: UTF8.self))
    }

    /// The dropped drag's snippet, read from the drop's own provider —
    /// never what a drag that ended elsewhere left behind — and handed to
    /// `deliver` on the main actor. Nonisolated: the provider answers on a
    /// queue of its own, where a main-actor closure traps (CLAUDE.md).
    nonisolated static func loadID(from provider: NSItemProvider, then deliver: @escaping @MainActor @Sendable (UUID) -> Void) {
        _ = provider.loadDataRepresentation(forTypeIdentifier: mark) { data, _ in
            guard let data, let snippet = Self.id(from: data) else { return }
            Task { @MainActor in deliver(snippet) }
        }
    }
}

/// The ring round the row the keyboard stands on (A11Y-U2).
struct SidebarKeyRing: View {
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        RoundedRectangle(cornerRadius: 5).stroke(theme.accentText.opacity(0.8), lineWidth: 1.5).padding(.horizontal, 4)
            .accessibilityHidden(true)
    }
}

/// The sidebar's keyboard (A11Y-U2): a view behind the panel that takes
/// keys only when the window gives it the keyboard (Focus the Sidebar,
/// F6) — never on its own, never as the panel appears or changes.
private struct SidebarKeyCatcher: NSViewRepresentable {
    let onKey: (NSEvent) -> Bool
    let made: (NSView) -> Void

    func makeNSView(context: Context) -> SidebarKeyView {
        let view = SidebarKeyView()
        view.onKey = onKey
        made(view)
        return view
    }

    func updateNSView(_ view: SidebarKeyView, context: Context) { view.onKey = onKey }
}

package final class SidebarKeyView: NSView {
    var onKey: (NSEvent) -> Bool = { _ in false }

    package override var acceptsFirstResponder: Bool { true }
    // Clicks go to the panel's rows, not here.
    package override func hitTest(_ point: NSPoint) -> NSView? { nil }

    package override func keyDown(with event: NSEvent) {
        if !onKey(event) { super.keyDown(with: event) }
    }

    /// ⌘↩ (the API tree's Send) is a key equivalent: taken here while this
    /// view has the keyboard, before a request view's own ⌘↩ Send button
    /// elsewhere in the window could take it.
    package override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if window?.firstResponder === self, event.type == .keyDown, event.keyCode == 36 || event.keyCode == 76,
            event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command, onKey(event)
        {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    package override func accessibilityIdentifier() -> String { "sidebar.keyboard" }

    // MARK: Quick Look

    /// The window's preview, which the shared panel asks for while this view has the keyboard.
    private var quickLook: SidebarQuickLook? { (window?.windowController as? TerminalWindowController)?.quickLook }

    // AppKit asks these of the responder chain, on the main thread.
    package override nonisolated func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool {
        MainActor.assumeIsolated { quickLook?.item != nil }
    }
    package override nonisolated func beginPreviewPanelControl(_ panel: QLPreviewPanel!) {
        MainActor.assumeIsolated { quickLook?.begin() }
    }
    package override nonisolated func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
        MainActor.assumeIsolated { quickLook?.end() }
    }
}

/// The rows' menus of Files, Sessions and Snippets, one list each: the
/// right click's and the keyboard's `m` (docs/vocabulary.md, rule 16).
package enum SidebarRowMenus {
    @MainActor package static func file(_ url: URL, isDirectory: Bool, actions: FileTreeActions, opener: ExternalOpener) -> [RowMenuEntry] {
        // Into a folder, or beside a file.
        let folder = isDirectory ? url : url.deletingLastPathComponent()
        var entries: [RowMenuEntry] = [
            .item("New File…") { actions.newFile(folder) },
            .item("New Folder…") { actions.newFolder(folder) },
            .divider,
            .item("Quick Look") { actions.quickLook(url) },
            .item("Insert Path in Terminal") { actions.insertPath(url) },
        ]
        if isDirectory {
            entries.append(.item("New Tab Here") { actions.newTab(url) })
        } else {
            entries += [
                .item("Open in Editor") { actions.openInEditor(url) },
                // The checkout's targets and the file's snippets, typed not run (EDIT-N5).
                .item("Run…") { actions.run(url) },
                .item(OpenWith.openTitle(opener.current)) { actions.openExternally(url) },
                .drawn(OpenWith.submenuTitle, swiftUI: { AnyView(OpenWithItems(file: url, opener: opener)) }, appKit: { opener.menu(for: url) }),
                // Its commits in Overgit (GIT-G7).
                .item("File History") { actions.fileHistory(url) },
            ]
        }
        entries += [
            .item("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) },
            .divider,
            .item("Copy Path") { copy(url.path) },
            .item("Copy Relative Path") { copy(actions.relativePath(url)) },
            // Through every symlink — /private/tmp for /tmp, a worktree's target.
            .item("Copy Real Path") { copy(url.resolvingSymlinksInPath().path) },
            .divider,
            .item("Rename…") { actions.rename(url) },
            // Done at once, beside it, so no ellipsis (rule 9).
            .item("Duplicate") { actions.duplicate(url) },
            .item("Move to Trash…") { actions.trash(url) },
        ]
        return entries
    }

    @MainActor package static func session(_ session: AgentSession, running: Bool, actions: SessionActions) -> [RowMenuEntry] {
        var entries: [RowMenuEntry] = [
            .item(running ? "Go to Its Tab" : "Resume") { actions.resume(session) },
            .item("Resume in a New Tab") { actions.resumeInNewTab(session) },
            .item("Show Transcript") { actions.show(session) },
            .divider,
            .item("Copy Session ID") { copy(session.id) },
        ]
        if let file = session.file {
            entries.append(.item("Show Transcript in Finder") { NSWorkspace.shared.activateFileViewerSelecting([file]) })
        }
        return entries
    }

    /// `repository`: the selected tab's repository's name, when it has
    /// one — Save to and Move to it are offered (EDIT-N6), asked first.
    @MainActor package static func snippet(_ snippet: Snippet, actions: SnippetActions, repository: String? = nil) -> [RowMenuEntry] {
        var entries: [RowMenuEntry] = [
            .item("Run") { actions.use(snippet, true) },
            .item("Insert") { actions.use(snippet, false) },
            .divider,
            .item("Edit…") { actions.edit(snippet) },
        ]
        if repository != nil {
            entries += [
                .item("Save to This Repository…") { actions.toRepository(snippet, false) },
                .item("Move to This Repository…") { actions.toRepository(snippet, true) },
            ]
        }
        // Asked first, naming it: there is no undo (EDIT-U10).
        entries.append(.item("Delete…") { actions.delete(snippet) })
        return entries
    }

    /// A repository's snippet (EDIT-N6): run or typed in; changed in its
    /// file, which is the repository's.
    @MainActor package static func repoSnippet(_ snippet: Snippet, actions: SnippetActions) -> [RowMenuEntry] {
        [
            .item("Run") { actions.use(snippet, true) },
            .item("Insert") { actions.use(snippet, false) },
            .divider,
            .item("Open snippets.json") { actions.openRepositoryFile() },
            .item("Add Snippet to This Repository…") { actions.addToRepository() },
        ]
    }

    /// A History row's verbs (EDIT-N7): Forget is done at once, as ⌘K's is
    /// — the command is only Overterm's copy, the shell's own history keeps it.
    @MainActor package static func history(_ entry: HistoryEntry, actions: HistoryActions) -> [RowMenuEntry] {
        [
            .item("Run Again") { actions.use(entry, true) },
            .item("Insert") { actions.use(entry, false) },
            .divider,
            .item("Save as Snippet…") { actions.saveAsSnippet(entry) },
            .item("Copy Command") { copy(entry.command) },
            .divider,
            .item("Forget") { actions.forget(entry) },
        ]
    }

    private static func copy(_ string: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(string, forType: .string)
    }
}
