import SwiftUI

/// What an island asks its window to do. Closures, as `TabBarActions` is,
/// so the hosting view never retains the controller.
package struct TabGroupActions {
    package var select: (TabGroup) -> Void
    package var toggleCollapsed: (TabGroup) -> Void
    package var rename: (TabGroup) -> Void
    package var setColor: (TabGroup, TabColor) -> Void
    package var newTab: (TabGroup) -> Void
    package var broadcast: (TabGroup) -> Void
    package var closeIdle: (TabGroup) -> Void
    package var focus: (TabGroup) -> Void
    package var stash: (TabGroup) -> Void
    package var restore: (TabGroup) -> Void
    package var ungroup: (TabGroup) -> Void
    package var close: (TabGroup) -> Void
    package var setRestoresOnLaunch: (TabGroup, Bool) -> Void
    /// Hovering a collapsed chip peeks into it; nil ends the peek.
    package var peek: (TabGroup?) -> Void
    /// A rename in the chip ended: the keyboard back to the terminal.
    package var renameEnded: () -> Void = {}
    /// A press, drag or release on the chip (`StripPressView`).
    package var press: (StripPressSubject, NSEvent, StripPressPhase) -> Void = { _, _, _ in }

    package init(
        select: @escaping (TabGroup) -> Void, toggleCollapsed: @escaping (TabGroup) -> Void, rename: @escaping (TabGroup) -> Void, setColor: @escaping (TabGroup, TabColor) -> Void,
        newTab: @escaping (TabGroup) -> Void, broadcast: @escaping (TabGroup) -> Void, closeIdle: @escaping (TabGroup) -> Void, focus: @escaping (TabGroup) -> Void,
        stash: @escaping (TabGroup) -> Void, restore: @escaping (TabGroup) -> Void, ungroup: @escaping (TabGroup) -> Void, close: @escaping (TabGroup) -> Void,
        setRestoresOnLaunch: @escaping (TabGroup, Bool) -> Void, peek: @escaping (TabGroup?) -> Void, renameEnded: @escaping () -> Void = {},
        press: @escaping (StripPressSubject, NSEvent, StripPressPhase) -> Void = { _, _, _ in }
    ) {
        self.select = select
        self.toggleCollapsed = toggleCollapsed
        self.rename = rename
        self.setColor = setColor
        self.newTab = newTab
        self.broadcast = broadcast
        self.closeIdle = closeIdle
        self.focus = focus
        self.stash = stash
        self.restore = restore
        self.ungroup = ungroup
        self.close = close
        self.setRestoresOnLaunch = setRestoresOnLaunch
        self.peek = peek
        self.renameEnded = renameEnded
        self.press = press
    }
}

/// One island: a chip with the group's name, then its tabs, all on a tint
/// of the group's colour so the run reads as one thing.
package struct GroupIslandView: View {
    /// The selected tab's branch, shown only on it (`TabItemView.branch`).
    package var branch: String?
    @ObservedObject package var group: TabGroup
    package let tabs: [Tab]
    @ObservedObject package var store: TabStore
    @ObservedObject package var theme: ChromeTheme
    package let actions: TabBarActions
    package let groupActions: TabGroupActions

    private var tint: Color { group.color.color }
    private var holdsSelection: Bool { tabs.contains { $0.id == store.selectedID } }
    /// The tab being dragged would land here: say so before it is dropped.
    private var isDropTarget: Bool { store.draggingID != nil && store.dropGroupID == group.id }

    package var body: some View {
        HStack(spacing: 0) {
            GroupChip(
                group: group, tabs: tabs, store: store, theme: theme,
                actions: groupActions, holdsSelection: holdsSelection)
            if !group.isCollapsed {
                ForEach(tabs) { tab in
                    TabItemView(
                        branch: branch, tab: tab, store: store, theme: theme, actions: actions, nested: true)
                }
                // The island's own +. The strip's + opens a loose tab now
                // (NewTabGroup), so "another one in here" needs a button of
                // its own — and this is the one place that says it outright.
                Button {
                    groupActions.newTab(group)
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        .frame(width: 20, height: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(tint)
                .help("New Tab in \(group.name)" as String)
            }
        }
        .padding(TabCard.inset)
        .background(
            // The island you are in is the brighter one, and the only one
            // ringed: with four islands in the strip, "which am I in" has to
            // be answerable without reading a single name.
            RoundedRectangle(cornerRadius: TabCard.radius)
                .fill(tint.opacity(isDropTarget ? 0.26 : (holdsSelection ? 0.16 : 0.09)))
                .overlay(
                    RoundedRectangle(cornerRadius: TabCard.radius)
                        .strokeBorder(
                            isDropTarget ? tint : (holdsSelection ? tint.opacity(0.5) : .clear),
                            lineWidth: isDropTarget ? 2 : 1))
        )
        .padding(.horizontal, 3)
    }
}

/// The island's handle: colour, name, and — collapsed — how many tabs it
/// holds and whether any of them needs you.
private struct GroupChip: View {
    @ObservedObject var group: TabGroup
    let tabs: [Tab]
    @ObservedObject var store: TabStore
    @ObservedObject var theme: ChromeTheme
    let actions: TabGroupActions
    let holdsSelection: Bool
    @State private var hovering = false

    private var isRenaming: Bool { store.renamingGroupID == group.id }
    private var needing: Int { tabs.filter(\.activity.needsAttention).count }

    /// What its processes come to, from the census's latest snapshot
    /// (ACT-N5): a line under the tooltip, none while nothing was read.
    private var processesLine: String {
        guard Settings.shared.activityEnabled, let snapshot = ActivityMonitor.shared.snapshot,
            let summary = ActivityCheckoutSummary.of(tabs: tabs.map(\.id), in: snapshot)
        else { return "" }
        return "\n" + ActivityCheckoutSummary.text(summary)
    }
    private var working: Int { tabs.filter(\.activity.isWorking).count }

    /// Filled with the group's colour while you are in it, a wash of it
    /// otherwise — the chip is the island's handle and its label at once.
    private var chipBackground: Color {
        holdsSelection ? group.color.color : group.color.color.opacity(hovering ? 0.30 : 0.20)
    }

    private var chipForeground: Color {
        // The palette is bright by construction, so an active chip takes
        // dark text; an inactive one is the colour itself on the window.
        holdsSelection ? Color(white: 0.08) : group.color.color
    }

    /// One segment per tab along the chip's foot, in its state's colour: a
    /// collapsed island still says what is going on inside it.
    private var segments: some View {
        HStack(spacing: 2) {
            ForEach(tabs) { tab in
                Capsule().fill(TabStatusStyle.color(for: tab.activity, idle: theme.segIdle)).frame(height: 3)
            }
        }
        .padding(.horizontal, 8)
        .padding(.bottom, 3)
    }

    /// Up to three of the tabs inside, overlapping, as a stack of cards —
    /// how many, and of what sort, before you expand it.
    private var stack: some View {
        HStack(spacing: -5) {
            ForEach(tabs.prefix(3)) { tab in
                Image(systemName: tab.agent?.symbol ?? tab.kind.symbol)
                    .font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                    .foregroundStyle(theme.text2)
                    .frame(width: 18, height: 18)
                    .background(Circle().fill(theme.stackBg).overlay(Circle().strokeBorder(theme.win, lineWidth: 1.5)))
            }
        }
    }

    /// The chip as a screen reader finds it (A11Y-G2): a button that folds
    /// the island, its value whether it is folded.
    private var element: StripElement {
        .group(
            id: group.id, name: group.name, tabs: tabs.count, needing: needing, working: working, collapsed: group.isCollapsed,
            current: holdsSelection)
    }

    var body: some View {
        HStack(spacing: 6) {
            if isRenaming {
                GroupNameField(group: group, store: store, onEnd: actions.renameEnded)
            } else {
                Text(verbatim: group.name)
                    .font(.system(size: ChromeMetrics.text(12), weight: .bold))
                    .foregroundStyle(chipForeground)
                    .lineLimit(1)
            }
            if group.isCollapsed {
                stack
                if needing > 0 {
                    WaitingDot(size: 6).help("\(needing) tab\(needing == 1 ? "" : "s") in \(group.name) need you" as String)
                } else if working > 0 {
                    WorkingSpinner(size: 11).help("\(working) working in \(group.name)" as String)
                }
            }
        }
        // Said by the press view in front instead, but the name field.
        .accessibilityHidden(!isRenaming)
        .padding(.horizontal, 10)
        // The chip is a card inside the island, like the tabs beside it.
        .frame(height: TabCard.nested)
        .background(RoundedRectangle(cornerRadius: TabCard.nestedRadius).fill(chipBackground))
        .overlay(alignment: .bottom) { if group.isCollapsed { segments } }
        .contentShape(Rectangle())
        // Click, double-click and drag are the press view's: the chip is in
        // the title bar, where a press on SwiftUI's own view moved the
        // window (StripPressView). Under the name field while renaming.
        .overlay {
            if !isRenaming {
                StripPressView(
                    help: nil, element: element, onAccessibilityPress: { actions.toggleCollapsed(group) },
                    actions: [StripAction("Go to Group") { actions.select(group) }, StripAction("Rename Group") { actions.rename(group) }]
                ) { event, phase in actions.press(.group(group), event, phase) }
            }
        }
        .onHover { inside in
            hovering = inside
            // Only a collapsed island peeks: an open one is already there.
            actions.peek(inside && group.isCollapsed ? group : nil)
        }
        .help((group.isCollapsed ? "Expand \(group.name) — hover to peek inside" : "Collapse \(group.name)") + processesLine)
        // No .contextMenu: the strip is in the title bar, which takes
        // right-clicks before SwiftUI sees them. The window's monitor finds
        // the chip by this frame instead (TerminalWindowController).
        .background {
            GeometryReader { proxy in
                Color.clear.preference(
                    key: GroupChipFramesKey.self,
                    value: [group.id: proxy.frame(in: .named(TabFramesKey.space))])
            }
        }
    }
}

/// Renaming inside the chip, as a tab's own rename works: the field takes
/// the keyboard as it appears — without that, Rename Group… and a
/// double-click showed a field the keys never reached (they went on to
/// the terminal); ↩ or a click elsewhere confirms, Esc cancels, and the
/// keyboard goes back to the terminal either way.
private struct GroupNameField: View {
    @ObservedObject var group: TabGroup
    @ObservedObject var store: TabStore
    let onEnd: () -> Void
    @State private var draft: String = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $draft)
            .textFieldStyle(.plain)
            .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
            .frame(width: max(60, CGFloat(draft.count) * 7 + 12))
            .focused($focused)
            .onAppear {
                draft = group.name
                // A turn later: from a menu, its closing took the keyboard
                // back after a focus given at once.
                focused = true
                DispatchQueue.main.async { focused = true }
            }
            .onSubmit(commit)
            .onExitCommand(perform: finish)
            .onChange(of: focused) { _, isFocused in
                if !isFocused, store.renamingGroupID == group.id { commit() }
            }
    }

    private func commit() {
        let trimmed = draft.trimmingCharacters(in: .whitespaces)
        if !trimmed.isEmpty { group.name = trimmed }
        finish()
    }

    private func finish() {
        guard store.renamingGroupID == group.id else { return }
        store.renamingGroupID = nil
        onEnd()
    }
}
