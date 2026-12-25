import AppKit
import SwiftUI

/// What the strip asks its window to do. Closures rather than a reference to
/// the controller, so the hosting view does not retain it.
package struct TabBarActions {
    package var select: (Tab) -> Void
    package var close: (Tab) -> Void
    package var newTab: () -> Void
    package var newAgentTab: (Agent) -> Void
    package var newTask: () -> Void
    /// The ± badge: open the changes pane on the scope the badge counts,
    /// or hide it.
    package var toggleDiff: () -> Void
    /// The PR chip: the right pane on the checkout's pull request.
    package var showPullRequest: () -> Void
    /// The gauge: the right pane on what the agents have spent.
    package var showUsage: () -> Void
    /// The update chip: Settings ▸ About.
    package var showUpdate: () -> Void
    /// A page's tab (Settings, Docker): show it, close it.
    package var showOverlay: (WorkspaceOverlay) -> Void
    package var closeOverlay: (WorkspaceOverlay) -> Void
    /// A review's tab: show it, close it.
    package var showReview: (ReviewModel) -> Void = { _ in }
    package var closeReview: (ReviewModel) -> Void = { _ in }
    /// Editing a name ended (committed or cancelled): give the keyboard back
    /// to the terminal.
    package var renameEnded: () -> Void
    package var setPinned: (Tab, Bool) -> Void
    /// The globe: the browser column, shown or hidden.
    package var toggleBrowser: () -> Void = {}
    /// The phone beside it: the same column, showing the simulator.
    package var toggleSimulator: () -> Void = {}
    /// The suspended chip: one tab, or every one, carried on.
    package var resume: (Tab) -> Void = { _ in }
    package var resumeAll: () -> Void = {}
    /// The closed chip's list: a tab still running brought back, or ended.
    package var reopenClosing: (Tab.ID) -> Void = { _ in }
    package var endClosing: (Tab.ID) -> Void = { _ in }
    /// A press, drag or release on a tab (`StripPressView`).
    package var press: (StripPressSubject, NSEvent, StripPressPhase) -> Void = { _, _, _ in }
    /// The "What's new" chip: Settings ▸ About at the changelog; its ×, put away.
    package var showWhatsNew: () -> Void = {}
    package var dismissWhatsNew: () -> Void = {}

    package func with(showWhatsNew: @escaping () -> Void, dismissWhatsNew: @escaping () -> Void) -> TabBarActions {
        var actions = self
        actions.showWhatsNew = showWhatsNew
        actions.dismissWhatsNew = dismissWhatsNew
        return actions
    }

    package init(
        select: @escaping (Tab) -> Void, close: @escaping (Tab) -> Void, newTab: @escaping () -> Void, newAgentTab: @escaping (Agent) -> Void, newTask: @escaping () -> Void,
        toggleDiff: @escaping () -> Void, showPullRequest: @escaping () -> Void, showUsage: @escaping () -> Void, showUpdate: @escaping () -> Void, showOverlay: @escaping (WorkspaceOverlay) -> Void,
        closeOverlay: @escaping (WorkspaceOverlay) -> Void, showReview: @escaping (ReviewModel) -> Void = { _ in }, closeReview: @escaping (ReviewModel) -> Void = { _ in },
        renameEnded: @escaping () -> Void, setPinned: @escaping (Tab, Bool) -> Void, toggleBrowser: @escaping () -> Void = {}, toggleSimulator: @escaping () -> Void = {},
        resume: @escaping (Tab) -> Void = { _ in }, resumeAll: @escaping () -> Void = {},
        reopenClosing: @escaping (Tab.ID) -> Void = { _ in }, endClosing: @escaping (Tab.ID) -> Void = { _ in },
        press: @escaping (StripPressSubject, NSEvent, StripPressPhase) -> Void = { _, _, _ in }
    ) {
        self.select = select
        self.close = close
        self.newTab = newTab
        self.newAgentTab = newAgentTab
        self.newTask = newTask
        self.toggleDiff = toggleDiff
        self.showPullRequest = showPullRequest
        self.showUsage = showUsage
        self.showUpdate = showUpdate
        self.showOverlay = showOverlay
        self.closeOverlay = closeOverlay
        self.showReview = showReview
        self.closeReview = closeReview
        self.renameEnded = renameEnded
        self.setPinned = setPinned
        self.toggleBrowser = toggleBrowser
        self.toggleSimulator = toggleSimulator
        self.resume = resume
        self.resumeAll = resumeAll
        self.reopenClosing = reopenClosing
        self.endClosing = endClosing
        self.press = press
    }
}

/// What the title bar's globe shows: whether there is a browser (Settings
/// ▸ Browser) and whether its column is open.
@MainActor
package final class BrowserButtonState: ObservableObject {
    package init() {}

    @Published package var isEnabled = true
    /// The phone beside it (Settings ▸ Browser ▸ Simulator): each has its own switch.
    @Published package var isSimulatorEnabled = true
    /// The column is open — on the browser, or on the simulator.
    @Published package var isOpen = false
    /// What it is open on: the simulator rather than the browser.
    @Published package var isSimulator = false
}

/// Chrome-style tab strip, living in the window's title bar.
package struct TabBarView: View {
    @ObservedObject package var store: TabStore
    @ObservedObject package var diff: DiffModel
    /// For the checkout's pull request, next to the ± badge.
    @ObservedObject package var worktrees: WorktreeModel
    /// A newer release, as a chip.
    @ObservedObject package var updates: UpdateChecker
    /// The agents' spend at the strip's end (`UsageChip`, the usage
    /// module's), made by the window with the action it is given.
    package let usageChip: (@escaping () -> Void) -> AnyView
    @ObservedObject package var theme: ChromeTheme
    /// The globe beside the ± badge.
    @ObservedObject package var browser: BrowserButtonState
    /// The keys its tooltips name, as bound now.
    @ObservedObject private var keys = Keybindings.shared
    /// The selected tab's branch note, from the vault's loaded index (NOTE-N1).
    @ObservedObject private var branchNotes = BranchNotes.shared
    /// Which of the buttons at its end are shown (`StripButton`).
    @ObservedObject private var settings = Settings.shared
    package let actions: TabBarActions
    package let groupActions: TabGroupActions

    package init(
        store: TabStore, diff: DiffModel, worktrees: WorktreeModel, updates: UpdateChecker, usageChip: @escaping (@escaping () -> Void) -> AnyView, theme: ChromeTheme, browser: BrowserButtonState,
        actions: TabBarActions,
        groupActions: TabGroupActions
    ) {
        self._store = ObservedObject(wrappedValue: store)
        self._diff = ObservedObject(wrappedValue: diff)
        self._worktrees = ObservedObject(wrappedValue: worktrees)
        self._updates = ObservedObject(wrappedValue: updates)
        self.usageChip = usageChip
        self._theme = ObservedObject(wrappedValue: theme)
        self._browser = ObservedObject(wrappedValue: browser)
        self.actions = actions
        self.groupActions = groupActions
    }

    /// The branch of the checkout the selected tab works in.
    private var selectedBranch: String? {
        guard let tab = store.selected else { return nil }
        guard let directory = tab.attachedCheckout?.path ?? tab.agentDirectory ?? tab.workingDirectory else { return nil }
        return Worktree.containing(directory, in: worktrees.worktrees)?.branch
    }

    package var body: some View {
        HStack(spacing: 0) {
            // The tabs scroll in what is left over. Laid out plainly, a
            // strip of eight tabs is wider than the window and SwiftUI
            // overflows it both ways: tabs ended up under the traffic
            // lights and the chips at the right were pushed off the edge.
            ScrollView(.horizontal) {
                tabs
            }
            .scrollIndicators(.hidden)
            // No ground of its own: the strip's colour shows through, and
            // the empty space to the right of the tabs still drags the
            // window as the title bar should.
            .scrollContentBackground(.hidden)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            // Where the tabs scroll: the host's hit test hands what is in
            // here but off the tabs' row to the drag area.
            .background(StripExtent(role: .scroller))
            chips
        }
        .padding(.trailing, 8)
        .frame(maxHeight: .infinity)
        // The drag area in front of the colour, not behind it: a later
        // `.background` goes further back, and a Color takes the clicks of
        // anything under it — the title bar stopped dragging, and
        // double-clicking it stopped zooming the window.
        .background(WindowDragArea())
        // The strip is a panel like the sidebar, and reads as one: the
        // title bar would otherwise be the window's own ground, a step
        // darker than every panel under it.
        .background(theme.card)
        // The dragged tab, following the pointer.
        .overlay(alignment: .topLeading) { draggedTab }
        .coordinateSpace(name: TabFramesKey.space)
        .onPreferenceChange(TabFramesKey.self) { frames in
            MainActor.assumeIsolated { store.tabFrames = frames }
        }
        .onPreferenceChange(GroupChipFramesKey.self) { frames in
            MainActor.assumeIsolated { store.groupChipFrames = frames }
        }
        .onPreferenceChange(OverlayChipFramesKey.self) { frames in
            MainActor.assumeIsolated { store.overlayFrames = frames }
        }
        .onPreferenceChange(StripEndFramesKey.self) { frames in
            MainActor.assumeIsolated { store.stripEndFrames = frames }
        }
    }

    /// The dragged tab's copy where the pointer has it, over its empty place.
    @ViewBuilder private var draggedTab: some View {
        if let id = store.draggingID, let x = store.dragX, let tab = store.tabs.first(where: { $0.id == id }),
            let frame = store.tabFrames[id]
        {
            TabItemView(branch: selectedBranch, tab: tab, store: store, theme: theme, actions: actions, ghost: true)
                .frame(width: frame.width, height: frame.height)
                .offset(x: x, y: frame.minY)
                .shadow(color: .black.opacity(0.25), radius: 6, y: 2)
                .allowsHitTesting(false)
        }
    }

    /// The tabs themselves, as wide as they want to be; the scroll view
    /// around them decides what is on screen.
    private var tabs: some View {
        HStack(spacing: 0) {
            ForEach(Array(store.focusedStrip.enumerated()), id: \.offset) { _, item in
                switch item {
                case .loose(let tab):
                    TabItemView(branch: selectedBranch, tab: tab, store: store, theme: theme, actions: actions)
                case .group(let group, let tabs):
                    GroupIslandView(
                        branch: selectedBranch, group: group, tabs: tabs, store: store, theme: theme, actions: actions,
                        groupActions: groupActions)
                }
            }
            ForEach(store.reviews) { review in
                ReviewTabItem(
                    review: review, selected: store.reviewShowing == review.id, theme: theme, select: { actions.showReview(review) },
                    close: { actions.closeReview(review) })
            }
            ForEach(store.openOverlays, id: \.self) { overlay in
                OverlayTabItem(
                    overlay: overlay, selected: store.showingOverlay == overlay, theme: theme,
                    select: { actions.showOverlay(overlay) }, close: { actions.closeOverlay(overlay) })
            }
        }
        .frame(maxHeight: .infinity)
        // The row's own extent, for the host's hit test: inside it is the
        // tabs' (a review's or a page's tab is SwiftUI's own gesture, the
        // island's + a SwiftUI button), beside it is empty title bar.
        .background(StripExtent(role: .row))
    }

    /// What sits at the right end, whatever the tabs do: these keep their
    /// width and the tabs scroll behind them.
    private var chips: some View {
        HStack(spacing: 0) {
            // Click: a plain tab. The arrow: an agent tab.
            Menu {
                Button("New Tab") { actions.newTab() }
                Divider()
                ForEach(Agent.allCases) { agent in
                    Button {
                        actions.newAgentTab(agent)
                    } label: {
                        Label("New \(agent.name) Tab" as String, systemImage: agent.symbol)
                    }
                }
                Divider()
                Button("New Task…") { actions.newTask() }
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
            } primaryAction: {
                actions.newTab()
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.visible)
            .fixedSize()
            .foregroundStyle(theme.dimText)
            .help(KeyHints.help("New Tab", command: "tabs.new", keys: keys) + " — arrow for an agent: " + Agent.allCases.map(\.name).joined(separator: ", "))
            .accessibilityLabel("New Tab")
            .padding(.leading, 6)
            ClosingTabsChip(store: store, theme: theme, reopen: actions.reopenClosing, end: actions.endClosing)
            QuitWaitChip(theme: theme)
            if updates.installed != nil {
                // In the update chip's place: the update is here already.
                InstalledUpdateChip(updates: updates, theme: theme)
                    .padding(.trailing, 6)
            } else if let release = updates.available {
                Button(action: actions.showUpdate) {
                    // Image and text, not a Label: in the toolbar a Label is drawn icon-only.
                    HStack(spacing: 4) {
                        Image(systemName: "arrow.down.circle.fill")
                        Text(verbatim: "Update \(release.version)")
                    }
                    .font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    .padding(.horizontal, 8)
                    .frame(height: ChromeMetrics.row(22))
                    .background(Capsule().fill(TabStatusStyle.signal.opacity(0.22)))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(TabStatusStyle.signal)
                .help("Overterm \(release.version) is out — Settings ▸ About" as String)
                .accessibilityIdentifier("strip.update")
                .onAppear { WhatsNewChip.updateDrawn = release.version }
                .onDisappear { WhatsNewChip.updateDrawn = nil }
                .padding(.trailing, 6)
            } else if let version = updates.whatsNew {
                // The update chip's place (onboarding 7.9): never two chips
                // there; the update wins, and What's New is back once it goes.
                WhatsNewChip(version: version, theme: theme, open: actions.showWhatsNew, dismiss: actions.dismissWhatsNew)
                    .padding(.trailing, 6)
            }
            AttentionChip(store: store, theme: theme, select: actions.select)
                .padding(.trailing, 6)
            SuspendedChip(store: store, theme: theme, select: actions.select, resume: actions.resume, resumeAll: actions.resumeAll)
                .padding(.trailing, 6)
            StashedGroupsChip(store: store, theme: theme, restore: groupActions.restore)
                .padding(.trailing, 4)
            if settings.bool(StripButton.pullRequest.key), let pr = diff.branch.flatMap({ worktrees.pullRequests[$0] }) {
                PullRequestChip(pr: pr, theme: theme, action: actions.showPullRequest)
                    .stripEnd(.button(.pullRequest))
                    .padding(.trailing, 6)
            }
            if settings.bool(StripButton.branchNote.key), let path = branchNotes.note(repo: worktrees.main.map { BranchNotes.repoName(main: $0.path) }, branch: diff.branch) {
                BranchNoteChip(open: branchNotes.openTasks(path).count, theme: theme) { BranchNotes.shared.open?(path) }
                    .stripEnd(.button(.branchNote))
                    .padding(.trailing, 6)
            }
            if browser.isEnabled, settings.bool(StripButton.browser.key) {
                BrowserButton(isOpen: browser.isOpen && !browser.isSimulator, theme: theme, action: actions.toggleBrowser)
                    .stripEnd(.button(.browser))
                    .padding(.trailing, browser.isSimulatorEnabled ? 4 : 6)
            }
            if browser.isSimulatorEnabled, settings.bool(StripButton.simulator.key) {
                SimulatorButton(isOpen: browser.isOpen && browser.isSimulator, theme: theme, action: actions.toggleSimulator)
                    .stripEnd(.button(.simulator))
                    .padding(.trailing, 6)
            }
            if settings.bool(StripButton.changes.key), let badge = diff.badge {
                DiffBadge(badge: badge, theme: theme, action: actions.toggleDiff)
                    .stripEnd(.button(.changes))
                    .padding(.trailing, 6)
            }
            usageChip(actions.showUsage)
                .stripEnd(.button(.usage))
        }
        .fixedSize()
        .frame(maxHeight: .infinity)
        .stripEnd(.whole)
    }
}

/// Each island chip's frame in the strip, top-left origin — so the
/// window's event monitor can tell which chip a context click landed on.
/// The strip is in the title bar, which eats right-clicks before SwiftUI
/// sees them, so `.contextMenu` there does nothing (docs/debugging.md).
package struct GroupChipFramesKey: PreferenceKey {
    package static let defaultValue: [TabGroup.ID: CGRect] = [:]

    package static func reduce(value: inout [TabGroup.ID: CGRect], nextValue: () -> [TabGroup.ID: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

/// The same for the pages' tabs (Settings, Docker, the Browser Page…).
package struct OverlayChipFramesKey: PreferenceKey {
    package static let defaultValue: [WorkspaceOverlay: CGRect] = [:]

    package static func reduce(value: inout [WorkspaceOverlay: CGRect], nextValue: () -> [WorkspaceOverlay: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

/// How big a card in the strip is.
///
/// Four numbers that have to agree, so they live together. Anything
/// sitting directly in the strip is `height` tall — a loose tab, the
/// Settings tab, a group's island — and an island comes to exactly that
/// because its `inset` twice over plus a `nested` tab inside it do. The
/// radii follow from the inset the way nested corners have to: the
/// island's is the tab's plus the gap between them, or the ring and the
/// card it holds are not concentric.
///
/// They were 36, 30 and 28 picked separately, which is why a group sat
/// taller than the tab beside it.
package enum TabCard {
    /// Settings ▸ Appearance ▸ Density moves it (ChromeMetrics).
    package static var height: CGFloat { ChromeMetrics.tabHeight }
    package static let inset: CGFloat = 3
    package static var nested: CGFloat { height - inset * 2 }
    package static let radius: CGFloat = 11
    package static let nestedRadius: CGFloat = 8
}

/// Each tab's frame in the strip, top-left origin.
package struct TabFramesKey: PreferenceKey {
    package static let space = "tabStrip"
    package static let defaultValue: [Tab.ID: CGRect] = [:]

    package static func reduce(value: inout [Tab.ID: CGRect], nextValue: () -> [Tab.ID: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

/// One tab in the strip. Not private: the group islands draw their
/// members with it too (Groups/TabGroupViews).
package struct TabItemView: View {
    /// The checkout the *selected* tab is in. Only it shows a branch — it is
    /// what you need while you are in the tab, and on the others it would
    /// crowd out the title — so the strip resolves one and passes it down.
    package var branch: String?

    @ObservedObject package var tab: Tab
    @ObservedObject package var store: TabStore
    @ObservedObject package var theme: ChromeTheme
    package let actions: TabBarActions
    /// Inside a group's island, which is inset around it: the tab is
    /// then the island's height less that inset, so the two cards end
    /// up the same size as a loose tab beside them.
    package var nested = false
    /// The copy that follows the pointer while the tab is dragged: drawn
    /// only — no frame reported, no press taken.
    package var ghost = false
    @State private var hovering = false

    /// Not while a page (Settings, Docker, a review) shows: it covers this one.
    private var isSelected: Bool { tab.id == store.selectedID && !store.pageShowing }
    private var isRenaming: Bool { tab.id == store.renamingID }

    private var symbol: String { tab.agent?.symbol ?? "terminal" }

    /// Its name as VoiceOver says it: `Announcer`'s, masked and short.
    private var spokenName: String { Announcer.tabName(custom: tab.customTitle, shellTitle: tab.shellTitle) }

    /// The tab as a screen reader finds it (A11Y-G2): its press view is the
    /// element, the drawn content hidden behind it so nothing is said twice.
    private var element: StripElement {
        let badge = tab.kubeBadge
        return .tab(
            id: tab.id, name: spokenName, group: store.group(of: tab)?.name, agent: tab.agent?.name, kind: tab.kind,
            working: tab.activity.isWorking, mark: tab.activity.mark, suspended: tab.isSuspended, pinned: tab.isPinned,
            kubeContext: badge?.text, production: badge?.alert == true, selected: isSelected)
    }

    private var elementActions: [StripAction] {
        tab.isPinned ? [] : [StripAction("Close Tab") { actions.close(tab) }]
    }

    /// What a quiet agent's moon says (AGT-N8): its waiting mark's words
    /// with how long, or how long nothing new came.
    private var quietText: String? {
        guard let quiet = tab.quiet else { return nil }
        let text = quiet.text(agent: tab.agent?.name, now: Date())
        guard quiet.kind == .waiting, let note = tab.activity.note else { return text }
        return "\(note) — \(text.prefix(1).lowercased() + text.dropFirst())"
    }

    /// Done / failed / waiting — the mark in front of the name.
    @ViewBuilder private var mark: some View {
        switch tab.activity.mark {
        case .waiting: WaitingDot().help(quietText ?? tab.activity.note ?? "Waiting for you")
        case .failed: ResultMark(failed: true).help(tab.activity.note ?? "Failed")
        case .done: ResultMark(failed: false).help(tab.activity.note ?? "Finished")
        case .none:
            if let quietText { QuietMark().help(quietText) }
        }
    }

    /// A pinned tab is just its icon — the agent's, or a terminal — in the
    /// tab's colour (breathing yellow while it works); the name is in the
    /// tooltip; a mark sits in the corner.
    private var pinnedContent: some View {
        Group {
            if tab.activity.isWorking {
                WorkingGlyph(symbol: symbol, size: 12)
            } else {
                Image(systemName: symbol)
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(tab.color?.color ?? (isSelected ? theme.text : theme.dimText))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay(alignment: .topTrailing) {
            Group {
                if tab.isSuspended {
                    SuspendedBadge(ring: theme.win, color: theme.text2, size: 8)
                } else {
                    switch tab.activity.mark {
                    case .waiting: WaitingDot(size: 5)
                    case .failed: ResultMark(failed: true, size: 7)
                    case .done: ResultMark(failed: false, size: 7)
                    case .none:
                        if tab.quiet != nil { QuietMark(size: 7) }
                    }
                }
            }
            .padding(2)
        }
    }

    /// What the tab is, in a tile, with what it wants from you stuck to its
    /// corner. The tile gives the glyph a ground of its own, so a badge can
    /// overlap it without landing on the title.
    private var icon: some View {
        let kind = tab.kind
        // Pinned to production: the page's red, whatever the tab's colour.
        let production = tab.kubeBadge?.alert == true
        return Image(systemName: tab.agent?.symbol ?? kind.symbol)
            .font(.system(size: ChromeMetrics.text(11), weight: kind == .shell || production ? .bold : .regular))
            .foregroundStyle(production ? ProductionColor.color : tab.color?.color ?? (isSelected ? theme.text : theme.text2))
            .frame(width: 20, height: 20)
            .background(RoundedRectangle(cornerRadius: 5).fill(theme.iconBg))
            .overlay(alignment: .bottomTrailing) {
                Group {
                    if tab.isSuspended {
                        SuspendedBadge(ring: isSelected ? theme.tabSel : theme.win, color: theme.text2)
                    } else {
                        StatusBadge(activity: tab.activity, ring: isSelected ? theme.tabSel : theme.win, quiet: tab.quiet != nil)
                    }
                }
                .offset(x: 4, y: 4)
            }
            .help(tab.isSuspended ? "Suspended — right-click to resume" : quietText ?? tab.agent?.name ?? tab.kubeBadge?.help ?? kind.name)
    }

    /// Icons off (Settings ▸ Appearance ▸ Tab icons): the badge alone, and
    /// only when it has something to say.
    @ViewBuilder private var badgeOnly: some View {
        if tab.isSuspended {
            SuspendedBadge(ring: isSelected ? theme.tabSel : theme.win, color: theme.text2)
        } else if tab.activity.needsAttention || tab.activity.isWorking || tab.quiet != nil {
            StatusBadge(activity: tab.activity, ring: isSelected ? theme.tabSel : theme.win, quiet: tab.quiet != nil)
        }
    }

    private var fullContent: some View {
        HStack(spacing: 7) {
            if ChromeMetrics.tabIcons { icon } else { badgeOnly }
            if isRenaming {
                TabRenameField(tab: tab, store: store, theme: theme, onEnd: actions.renameEnded)
            } else {
                Text(tab.title)
                    .font(.system(size: ChromeMetrics.text(12), weight: isSelected ? .medium : .regular))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .foregroundStyle(tab.isSuspended ? theme.text3 : isSelected ? theme.text : theme.text2)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            // The context a plain kubectl here reaches (Terminal in this
            // context), on every tab: it is the guard, so it never hides —
            // the title gives way first (capped, an ARN truncated in the middle).
            if let badge = tab.kubeBadge {
                Text(verbatim: badge.text)
                    .font(.system(size: ChromeMetrics.text(10.5), weight: badge.alert ? .semibold : .regular, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .foregroundStyle(badge.alert ? ProductionColor.color : theme.text3)
                    .help(badge.help)
                    .frame(maxWidth: 150)
                    .layoutPriority(1)
                    .accessibilityIdentifier("tab.kubeContext")
            }
            // Its checkout's failures won't mark it now (3.13): said, so a
            // quiet tab isn't read as a healthy deploy.
            if let why = tab.kubeNotWatched {
                Text(verbatim: "⎈ not watched")
                    .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    .lineLimit(1)
                    .foregroundStyle(theme.text3)
                    .help(why)
                    .layoutPriority(1)
                    .accessibilityIdentifier("tab.kubeNotWatched")
            }
            // The branch only on the selected tab: it is what you need while
            // you are in it, and on the others it would crowd out the title.
            if isSelected, let branch {
                Text(branch)
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.head)
                    .foregroundStyle(theme.text3)
                    .layoutPriority(-1)
            }
            // Room for the ×, which is drawn over the tab's press view
            // (`closeButton`).
            Color.clear.frame(width: 16, height: 16)
        }
        .padding(.leading, 5)
        .padding(.trailing, 6)
    }

    /// The ×: AppKit's, in front of the press view — a SwiftUI Button
    /// under it never got its click.
    @ViewBuilder private var closeButton: some View {
        if !tab.isPinned && !ghost {
            CloseTabButton(color: theme.text3, visible: isSelected || hovering || ChromeMetrics.tabCloseAlways, label: "Close \(spokenName)") { actions.close(tab) }
                .frame(width: 16, height: 16)
                .padding(.trailing, 6)
        }
    }

    private var height: CGFloat { nested ? TabCard.nested : TabCard.height }
    private var radius: CGFloat { nested ? TabCard.nestedRadius : TabCard.radius }

    package var body: some View {
        Group {
            if tab.isPinned { pinnedContent } else { fullContent }
        }
        // Said by the press view in front instead; the name field, while
        // renaming, is the one thing here to reach.
        .accessibilityHidden(!isRenaming)
        // Pinned: a fixed icon-sized square, as in Chrome. The rest as wide
        // as their name, between the least and the most Settings ▸
        // Appearance ▸ Tab width allows: given one ideal width, every tab
        // took it in the strip's scroll view, and a short name sat in a tab
        // half empty.
        .frame(
            minWidth: tab.isPinned ? 38 : ChromeMetrics.tabWidth.range.min, maxWidth: tab.isPinned ? 38 : ChromeMetrics.tabWidth.range.max,
            minHeight: height, maxHeight: height
        )
        .fixedSize(horizontal: tab.isPinned, vertical: false)
        .background(
            RoundedRectangle(cornerRadius: radius)
                .fill(isSelected ? theme.tabSel : (hovering ? theme.rowHover : .clear))
                // The selected tab sits proud of the strip.
                .shadow(color: isSelected ? theme.tabSelShadow : .clear, radius: 1.5, y: 1)
        )
        .background(
            // A coloured tab carries a faint wash of its colour, so it is
            // findable in a full strip even when not selected.
            RoundedRectangle(cornerRadius: radius)
                .fill(tab.color?.color.opacity(isSelected ? 0.0 : 0.14) ?? .clear)
        )
        .overlay {
            if isSelected {
                RoundedRectangle(cornerRadius: radius).strokeBorder(theme.tabSelEdge, lineWidth: 0.5)
                    .allowsHitTesting(false)
            }
        }
        .overlay(alignment: .bottom) {
            if tab.activity.isWorking {
                WorkingBar().padding(.horizontal, 6).padding(.bottom, 1)
            } else if isSelected, let color = tab.color {
                Capsule().fill(color.color).frame(height: 2).padding(.horizontal, 8)
            }
        }
        .contentShape(Rectangle())
        // Click, double-click (rename) and drag (reorder) are the press
        // view's: SwiftUI's own view under a tab told AppKit it moves the
        // window, and a real drag dragged the window (StripPressView).
        // In front: SwiftUI hit-tests the host, and an AppKit view behind
        // the tab's content was never reached. Not while renaming: the name
        // field takes the clicks then.
        .overlay {
            if !ghost && !isRenaming {
                StripPressView(help: Self.tooltip(tab), element: element, onAccessibilityPress: { actions.select(tab) }, actions: elementActions) { event, phase in
                    actions.press(.tab(tab), event, phase)
                }
            }
        }
        .overlay(alignment: .trailing) { closeButton }
        // ⌘-click marks a tab for a group command. It is handled by the
        // window's mouse monitor, not here: a SwiftUI
        // `TapGesture().modifiers(.command)` in the strip swallowed every
        // ⌘ shortcut in the app — ⌘B stopped hiding the sidebar.
        .overlay {
            if store.isMarked(tab) {
                RoundedRectangle(cornerRadius: radius).strokeBorder(TabStatusStyle.signal.opacity(0.9), lineWidth: 1.5)
                    .allowsHitTesting(false)
            }
        }
        .onHover { hovering = $0 }
        // Dragged, its place stays empty and its copy follows the pointer
        // (the strip's overlay): with the tab standing still until the
        // pointer passed its neighbour's middle, nothing seemed to happen.
        .opacity(store.draggingID == tab.id && !ghost ? (store.dragX == nil ? 0.75 : 0) : 1)
        // Where this tab is, for the window's right-click and drag handling:
        // the title bar swallows both before they reach SwiftUI.
        .background(
            GeometryReader { proxy in
                if !ghost {
                    Color.clear.preference(key: TabFramesKey.self, value: [tab.id: proxy.frame(in: .named(TabFramesKey.space))])
                }
            }
        )
        .help(tab.title)
        .padding(.horizontal, 2)
    }
}

/// A review's tab: what it is of and its name, closable as any tab.
private struct ReviewTabItem: View {
    @ObservedObject var review: ReviewModel
    @ObservedObject var keys = Keybindings.shared
    let selected: Bool
    @ObservedObject var theme: ChromeTheme
    let select: () -> Void
    let close: () -> Void
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: review.source.symbol).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(selected ? theme.text : theme.dimText)
            Text(verbatim: review.title)
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(selected ? theme.text : theme.dimText)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(action: close) {
                Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .bold)).frame(width: 16, height: 16).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .opacity(selected || hovering ? 1 : 0)
            .help(KeyHints.help("Close Review", command: "tabs.close", keys: keys))
        }
        .padding(.horizontal, 10)
        .frame(minWidth: 60, idealWidth: 180, maxWidth: 220, minHeight: TabCard.height, maxHeight: TabCard.height)
        .background(RoundedRectangle(cornerRadius: 7).fill(selected ? theme.selected : (hovering ? theme.hover : .clear)))
        .contentShape(Rectangle())
        .onTapGesture(perform: select)
        .onHover { hovering = $0 }
        .padding(.horizontal, 2)
        .help("Review: \(review.source.subtitle)" as String)
        .accessibilityIdentifier("review.tab")
    }
}

/// A page's tab in the strip (Settings): its symbol and its name,
/// closable as any tab.
private struct OverlayTabItem: View {
    let overlay: WorkspaceOverlay
    let selected: Bool
    @ObservedObject var theme: ChromeTheme
    @ObservedObject var keys = Keybindings.shared
    let select: () -> Void
    let close: () -> Void
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: overlay.symbol).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(selected ? theme.text : theme.dimText)
            Text(overlay.title)
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1)
                .foregroundStyle(selected ? theme.text : theme.dimText)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(action: close) {
                Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .bold)).frame(width: 16, height: 16).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .opacity(selected || hovering ? 1 : 0)
            .help(KeyHints.help("Close \(overlay.title)" as String, command: "tabs.close", keys: keys))
        }
        .padding(.horizontal, 10)
        .frame(
            minWidth: 60, idealWidth: 160, maxWidth: 180, minHeight: TabCard.height,
            maxHeight: TabCard.height
        )
        .background(RoundedRectangle(cornerRadius: 7).fill(selected ? theme.selected : (hovering ? theme.hover : .clear)))
        .contentShape(Rectangle())
        .onTapGesture(perform: select)
        .onHover { hovering = $0 }
        // No .contextMenu: the title bar takes right-clicks first. The
        // window's monitor finds the page's tab by this frame (`overlay(at:)`).
        .background {
            GeometryReader { proxy in
                Color.clear.preference(key: OverlayChipFramesKey.self, value: [overlay: proxy.frame(in: .named(TabFramesKey.space))])
            }
        }
        .padding(.horizontal, 2)
        .accessibilityIdentifier("\(overlay.rawValue).tab")
    }
}

/// In-place name editor. Return commits, Escape cancels, an empty name goes
/// back to following the shell title.
private struct TabRenameField: View {
    @ObservedObject var tab: Tab
    @ObservedObject var store: TabStore
    @ObservedObject var theme: ChromeTheme
    let onEnd: () -> Void
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $draft)
            .textFieldStyle(.plain)
            .font(.system(size: ChromeMetrics.text(12)))
            .foregroundStyle(theme.text)
            .focused($focused)
            .onAppear {
                draft = tab.title
                focused = true
            }
            .onSubmit(commit)
            .onExitCommand(perform: finish)
            .onChange(of: focused) { _, isFocused in
                // Clicking elsewhere commits, as in Chrome.
                if !isFocused, store.renamingID == tab.id { commit() }
            }
    }

    private func commit() {
        tab.customTitle = TabRename.customTitle(draft: draft, shellTitle: tab.shellTitle)
        finish()
    }

    private func finish() {
        guard store.renamingID == tab.id else { return }
        store.renamingID = nil
        onEnd()
    }
}

/// Where the tabs are, for the strip's hit test
/// (`TabStripHostingView.hitTest`): the scroll view's frame and the tabs'
/// row in it, measured by AppKit views SwiftUI lays out with them. They
/// answer no hit themselves.
///
/// What SwiftUI puts under the pointer can't say it: on macOS 27 the
/// scroll view's content is one plain container
/// (`HostingScrollView.PlatformGroupContainer`) as wide as the clip view,
/// answering alike for a review's tab, the island's + and the empty space
/// after the last tab — where macOS 26 had the clip view answer for the
/// space alone.
package final class StripExtentNSView: NSView {
    package enum Role { case scroller, row }
    package var role: Role = .row
    package override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

package struct StripExtent: NSViewRepresentable {
    package let role: StripExtentNSView.Role

    package func makeNSView(context: Context) -> StripExtentNSView {
        let view = StripExtentNSView()
        view.role = role
        return view
    }

    package func updateNSView(_ view: StripExtentNSView, context: Context) { view.role = role }
}

/// Empty strip space drags the window, as a title bar should.
private struct WindowDragArea: NSViewRepresentable {
    typealias DragView = WindowDragView

    func makeNSView(context: Context) -> NSView { DragView() }
    func updateNSView(_ nsView: NSView, context: Context) {}
}

/// Warp's "± +N −M": the selected tab's uncommitted change totals — or,
/// with nothing uncommitted, its branch's; in a repository with neither, a
/// plain ±. A click opens the changes pane on the scope it counts.
private struct DiffBadge: View {
    let badge: DiffModel.Badge
    @ObservedObject var theme: ChromeTheme
    @ObservedObject var keys = Keybindings.shared
    let action: () -> Void
    @State private var hovering = false

    /// None for the plain ±.
    private var totals: (added: Int, removed: Int)? {
        switch badge {
        case .uncommitted(let added, let removed), .branch(let added, let removed): (added, removed)
        case .plain: nil
        }
    }

    private var help: String {
        let title =
            switch badge {
            case .uncommitted: "Uncommitted changes"
            case .branch: "Changes on this branch, all committed"
            case .plain: "Changes"
            }
        return KeyHints.help(title, command: "changes.toggle", keys: keys)
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                Image(systemName: "plusminus").font(.system(size: ChromeMetrics.text(11), weight: .medium)).foregroundStyle(theme.text)
                if let totals {
                    Text(verbatim: "+\(totals.added)").foregroundStyle(DiffColors.added)
                    Text(verbatim: "−\(totals.removed)").foregroundStyle(DiffColors.removed)
                }
            }
            .font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .monospaced))
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(24))
            .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.selected : theme.hover))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(help)
    }
}

/// The browser column's switch in the title bar, beside the ± badge: lit
/// while the column is open.
package struct BrowserButton: View {
    package let isOpen: Bool
    @ObservedObject package var theme: ChromeTheme
    @ObservedObject var keys = Keybindings.shared
    package let action: () -> Void
    @State private var hovering = false

    package var body: some View {
        Button(action: action) {
            // The icon alone, as the phone beside it: the word took room
            // the tabs wanted, and said nothing the globe doesn't.
            Image(systemName: "globe").font(.system(size: ChromeMetrics.text(12), weight: .medium))
                .foregroundStyle(isOpen ? theme.text : theme.text2)
                .padding(.horizontal, 7)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 6).fill(isOpen || hovering ? theme.selected : theme.hover))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(KeyHints.help(isOpen ? "Hide the browser" : "Browser", command: "browser.toggle", keys: keys))
        .accessibilityIdentifier("browserButton")
    }
}

/// The simulator's switch, beside the browser's: the same column, showing
/// the booted simulator's screen. Lit while that is what it shows.
package struct SimulatorButton: View {
    package let isOpen: Bool
    @ObservedObject package var theme: ChromeTheme
    @ObservedObject var keys = Keybindings.shared
    package let action: () -> Void
    @State private var hovering = false

    package var body: some View {
        Button(action: action) {
            Image(systemName: "iphone").font(.system(size: ChromeMetrics.text(12), weight: .medium))
                .foregroundStyle(isOpen ? theme.text : theme.text2)
                .padding(.horizontal, 7)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 6).fill(isOpen || hovering ? theme.selected : theme.hover))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(KeyHints.help(isOpen ? "Hide the simulator" : "Simulator", command: "simulator.toggle", keys: keys))
        .accessibilityIdentifier("simulatorButton")
    }
}

/// The checkout's pull request in the title bar: number in its state's
/// colour, CI at a glance.
private struct PullRequestChip: View {
    let pr: PullRequestSummary
    @ObservedObject var theme: ChromeTheme
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                Image(systemName: "arrow.triangle.pull").font(.system(size: ChromeMetrics.text(11), weight: .medium)).foregroundStyle(StatePill.color(pr.state))
                Text(verbatim: "#\(pr.number)").foregroundStyle(theme.text)
                CIGlyph(overall: pr.checks.overall).font(.system(size: ChromeMetrics.text(10), weight: .bold))
            }
            .font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .monospaced))
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(24))
            .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.selected : theme.hover))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help("#\(pr.number) \(pr.title)" as String)
    }
}

/// The selected tab's branch has a note (NOTE-N1): the note's glyph and
/// its open tasks; a press opens it.
private struct BranchNoteChip: View {
    let open: Int
    @ObservedObject var theme: ChromeTheme
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: "note.text").font(.system(size: ChromeMetrics.text(11), weight: .medium))
                if open > 0 { Text(verbatim: "\(open)").font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .monospaced)) }
            }
            .foregroundStyle(theme.text)
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(24))
            .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.selected : theme.hover))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(BranchNoteMark.help(open: open))
        .accessibilityLabel(BranchNoteMark.help(open: open))
        .accessibilityIdentifier("strip.branchNote")
    }
}

/// The strip's host. Its clicks must never start a window drag — the empty
/// part of the strip does that itself (WindowDragArea) — or dragging a tab
/// would move the window instead of the tab.
/// The tab strip, which lives in the title bar.
/// Under the title bar, beside the strip: the strip's colour, so the
/// traffic lights stand on the same panel as the tabs.
package struct TitleBand: View {
    @ObservedObject package var theme: ChromeTheme

    package init(theme: ChromeTheme) {
        self._theme = ObservedObject(wrappedValue: theme)
    }
    package var body: some View { theme.card.ignoresSafeArea() }
}

/// The strip's host, whatever its SwiftUI content: the window sets the
/// width the title bar leaves it.
@MainActor
package protocol TitleBarStrip: AnyObject {
    var barWidth: CGFloat { get set }
}

package final class TabStripHostingView<Content: View>: NSHostingView<Content>, TitleBarStrip {
    /// How tall the strip is.
    ///
    /// The unified toolbar's title bar measures 66 pt, but AppKit does not
    /// centre the traffic lights in all of it: it puts them 19 pt from the
    /// top, centred in the top 52. The strip is that row, so a tab lines up
    /// with the lights; the 14 pt below is title bar the cards take.
    package static var height: CGFloat { 52 }

    package override var mouseDownCanMoveWindow: Bool { false }

    /// The width the title bar leaves it (the window sets it); its item's
    /// constraints stretch it to that.
    package var barWidth: CGFloat = 600

    /// Small and fixed, never its tabs' width: the toolbar places an item
    /// by this. Every tab's width, wider than the bar, put the strip in the
    /// overflow menu — a lone »; no width, or the bar's whole width, and
    /// the bar didn't place it at all. The item's constraints then stretch
    /// it across the bar (`TerminalWindowController.installToolbar`).
    package override var intrinsicContentSize: NSSize { NSSize(width: 200, height: Self.height) }

    /// The strip IS the title bar. With the title bar's inset (which
    /// `.ignoresSafeArea()` doesn't undo here) SwiftUI laid it out in the top
    /// 28 pt of its 38, leaving an empty band under the tabs.
    package override var safeAreaInsets: NSEdgeInsets { NSEdgeInsetsZero }

    /// The empty strip belongs to the drag area, whatever is over it.
    ///
    /// The tabs scroll now, and the scroll view answers for the space beside
    /// them — on macOS 26 its clip view, on 27 a plain container inside it.
    /// That space still moved the window (their `mouseDownCanMoveWindow`),
    /// but AppKit zooms no window for a background drag, so double-clicking
    /// the title bar stopped zooming it — the one half of the behaviour a
    /// check that calls the drag area itself can't see. Which view answers
    /// is SwiftUI's business and changes, so it is asked by place: in the
    /// scroll view but off the tabs' row (`StripExtent`). A tab or a chip
    /// answers with its own press view (`StripPressView`), a chip from this
    /// host.
    package override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        let extents = self.extents()
        guard Self.isEmptyStrip(hit, at: point, scroller: extents.scroller, row: extents.row) else { return hit }
        if dragArea == nil { dragArea = Self.find(WindowDragView.self, in: self) }
        return dragArea ?? hit
    }

    /// Whether `view`, answering at `point` (the superview's coordinates,
    /// as `hitTest` takes it), has nothing of the strip's own under it:
    /// the scroll machinery itself, or anything but a press view or a
    /// control inside the scroll view (`scroller`) and off the tabs' row.
    package static func isEmptyStrip(_ view: NSView?, at point: NSPoint = .zero, scroller: NSRect? = nil, row: NSRect? = nil) -> Bool {
        guard let view, !(view is WindowDragView), !(view is StripPressNSView), !(view is NSControl) else { return false }
        if view is NSClipView || view is NSScrollView { return true }
        guard let scroller, let row else { return false }
        return scroller.contains(point) && !row.contains(point)
    }

    private weak var dragArea: WindowDragView?

    /// The scroll view's frame and the tabs' row, in the superview's
    /// coordinates. Looked up each time: SwiftUI remakes the row's view
    /// when the strip changes.
    private func extents() -> (scroller: NSRect?, row: NSRect?) {
        guard let superview else { return (nil, nil) }
        var scroller: NSRect?
        var row: NSRect?
        func walk(_ view: NSView) {
            if let extent = view as? StripExtentNSView {
                let frame = extent.convert(extent.bounds, to: superview)
                switch extent.role {
                case .scroller: scroller = frame
                case .row: row = frame
                }
            }
            view.subviews.forEach(walk)
        }
        walk(self)
        return (scroller, row)
    }

    private static func find<T: NSView>(_ type: T.Type, in view: NSView) -> T? {
        if let found = view as? T { return found }
        for subview in view.subviews {
            if let found = find(type, in: subview) { return found }
        }
        return nil
    }
}

/// Behind the tab strip: pressing empty strip space drags (or, double-clicked,
/// zooms) the window.
package final class WindowDragView: NSView {
    package override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 {
            window?.performZoom(nil)
        } else {
            window?.performDrag(with: event)
        }
    }
}

/// After an update (SET-G2, onboarding 7.9): what changed, one press away —
/// quiet, in the update chip's place, never a sheet, the keyboard left where
/// it is. Its × puts it away.
package struct WhatsNewChip: View {
    package let version: String
    @ObservedObject package var theme: ChromeTheme
    package let open: () -> Void
    package let dismiss: () -> Void

    package var body: some View {
        HStack(spacing: 4) {
            Button(action: open) {
                // Not a Label: in the toolbar a Label is drawn icon-only,
                // and the chip said nothing but ✨.
                HStack(spacing: 4) {
                    Image(systemName: "sparkles")
                    Text(verbatim: "What’s new in \(version)")
                }
                .font(.system(size: ChromeMetrics.text(11), weight: .medium))
                .contentShape(Rectangle())
            }
            .accessibilityLabel(Text(verbatim: "What’s new in \(version)"))
            .buttonStyle(.plain)
            .help("What changed in Overterm \(version), and in any version skipped — Settings ▸ About" as String)
            .accessibilityIdentifier("strip.whatsNew")
            Button(action: dismiss) {
                Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Put it away — Help ▸ What's New opens it again")
            .accessibilityIdentifier("strip.whatsNew.dismiss")
        }
        .foregroundStyle(theme.dimText)
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(22))
        .background(Capsule().fill(theme.dimText.opacity(0.12)))
        .fixedSize()
        // What the strip drew, for the scenarios: SwiftUI's accessibility
        // tree in the toolbar is built lazily and never showed the chip.
        .background(
            GeometryReader { proxy in
                Color.clear
                    .onAppear { Self.drawn = (version, proxy.frame(in: .global)) }
                    .onChange(of: proxy.frame(in: .global)) { Self.drawn = (version, $1) }
            }
        )
        .onDisappear { Self.drawn = nil }
    }

    /// The version the chip on screen names, and its frame in the strip's window.
    @MainActor package static var drawn: (version: String, frame: CGRect)?
    /// The update chip's version while it is drawn in the same place: the
    /// scenarios' check that only one of the two shows.
    @MainActor package static var updateDrawn: String?
}

extension TabItemView {
    /// The tab's tooltip: its title, and under it the line its agent set
    /// (`set_status`, ERA-N8), labelled as the agent's words.
    package static func tooltip(_ tab: Tab, now: Date = Date()) -> String {
        guard let status = tab.agentStatus else { return tab.title }
        return tab.title + "\n" + status.shown(now: now)
    }
}
