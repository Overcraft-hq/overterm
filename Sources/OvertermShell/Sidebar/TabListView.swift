import SwiftUI

/// The Tabs panel (`SidebarPanel.tabs`, `general.verticalTabs`): the
/// window's tabs down the sidebar by island, each row its title, its
/// agent's state, its branch and pull request, its ports and what it last
/// asked (`TabList`). A press goes to the tab; the strip is unchanged.
///
/// Drawn only while the panel shows, and it reads nothing of its own but
/// each row's checkout HEAD — the worktrees, pull requests, activity and
/// ports are what the window already holds.
struct TabListView: View {
    @ObservedObject var store: TabStore
    @ObservedObject var worktrees: WorktreeModel
    @ObservedObject var theme: ChromeTheme
    let open: (Tab) -> Void

    var body: some View {
        let strip = store.strip
        let byID = Dictionary(store.tabs.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let groups = Dictionary(store.groups.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let placed = strip.flatMap { entry -> [TabList.Placed] in
            switch entry {
            case .group(let group, let tabs): tabs.map { TabList.Placed(tab: $0.id, group: (group.id, group.name, group.color)) }
            case .loose(let tab): [TabList.Placed(tab: tab.id)]
            }
        }
        let sections = TabList.sections(placed)
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(title: "Tabs", group: nil, theme: theme) {
                Text(verbatim: "\(placed.count)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(sections) { section in
                        if let id = section.group, let group = groups[id] {
                            TabListGroupHeader(group: group, theme: theme)
                        } else if section.id != sections.first?.id {
                            Divider().padding(.horizontal, 12).padding(.vertical, 4)
                        }
                        ForEach(section.tabs, id: \.self) { id in
                            if let tab = byID[id] {
                                TabListRowView(
                                    tab: tab, worktrees: worktrees, theme: theme, selected: store.selectedID == id, open: { open(tab) })
                            }
                        }
                    }
                }
                .padding(.bottom, 4)
            }
            .accessibilityIdentifier("tabs.list")
        }
    }
}

/// An island's name over its rows — its own view so a rename reaches it.
private struct TabListGroupHeader: View {
    @ObservedObject var group: TabGroup
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: 5) {
            RoundedRectangle(cornerRadius: 2).fill(group.color.color).frame(width: 7, height: 7)
            Text(verbatim: group.name)
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                .foregroundStyle(theme.text2)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .padding(.bottom, 2)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("tabs.group.\(group.name)")
    }
}

/// Where a tab's checkout is and what its HEAD names, read off the main
/// thread when the tab's directories change.
private struct TabListPlace: Equatable {
    let root: String
    let head: String?
}

/// One tab. It observes its tab, so its activity, ports and title redraw
/// the row alone.
private struct TabListRowView: View {
    @ObservedObject var tab: Tab
    @ObservedObject var worktrees: WorktreeModel
    @ObservedObject var theme: ChromeTheme
    let selected: Bool
    let open: () -> Void
    @State private var place: TabListPlace?
    @State private var hovering = false

    private var row: TabList.Row {
        var facts = TabList.Facts(id: tab.id, title: tab.title, activity: tab.activity)
        facts.agent = tab.askableAgent?.agent
        facts.quiet = tab.quiet != nil
        facts.agentStatus = tab.agentStatus?.text
        facts.checkout = place?.root
        facts.headBranch = place?.head
        facts.ports = (tab.ports + tab.containerPorts + tab.forwardPorts).map(\.port)
        facts.isSelected = selected
        facts.isPinned = tab.isPinned
        facts.isMuted = tab.isMuted
        return TabList.row(facts, worktrees: worktrees.worktrees, pullRequests: worktrees.pullRequests)
    }

    /// What the row's place is read again for.
    private var placeKey: String {
        [tab.workingDirectory ?? "", tab.agentDirectory ?? "", tab.attachedCheckout?.path ?? ""].joined(separator: "\u{0}")
    }

    var body: some View {
        let row = row
        let question = tab.shownQuestion
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                if ChromeMetrics.tabIcons {
                    TabTilesView(tiles: tab.tiles, theme: theme, color: tab.kubeBadge?.alert == true ? ProductionColor.color : nil, selected: selected, size: 18) {
                        StatusBadge(activity: tab.activity, ring: selected ? theme.selected : theme.win, quiet: tab.quiet != nil)
                    }
                } else {
                    Circle().fill(TabStatusStyle.color(for: tab.activity, idle: theme.text3.opacity(0.5))).frame(width: 7, height: 7)
                }
                Text(verbatim: question ?? row.title)
                    .font(.system(size: ChromeMetrics.text(12), weight: selected ? .semibold : .regular))
                    .foregroundStyle(question == nil ? theme.text : theme.orangeText)
                    .lineLimit(question == nil ? 1 : 2)
                    .truncationMode(question == nil ? .middle : .tail)
                if row.isMuted { MutedGlyph(color: theme.text3) }
                Spacer(minLength: 4)
                // With the question here, the state is beside the title below.
                if question == nil { state(row) }
            }
            if row.branch != nil || row.pullRequest != nil || row.ports != nil {
                HStack(spacing: 6) {
                    if let branch = row.branch {
                        Label {
                            Text(verbatim: branch).lineLimit(1).truncationMode(.middle)
                        } icon: {
                            Image(systemName: "arrow.triangle.branch")
                        }
                    }
                    if let pull = row.pullRequest {
                        Text(verbatim: pull).foregroundStyle(pullColor(row.pullRequestState)).lineLimit(1)
                    }
                    if let ports = row.ports {
                        Text(verbatim: ports).font(.system(size: ChromeMetrics.text(10), design: .monospaced)).lineLimit(1)
                    }
                }
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.dimText)
                .padding(.leading, indent)
            }
            if question != nil {
                // The question took the title's place: which tab it is goes under it.
                // The tab's own name first: in a narrow panel the state gives
                // way, the mark and the question's colour say it already.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 6) {
                        name(row)
                        Spacer(minLength: 4)
                        state(row)
                    }
                    HStack(spacing: 0) {
                        name(row)
                        Spacer(minLength: 0)
                    }
                }
                .padding(.leading, indent)
            } else if let notice = row.notice, !SplitHostView.presenting {
                Text(verbatim: notice)
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(row.mark == .waiting ? TabStatusStyle.waiting : theme.text3)
                    .lineLimit(2)
                    .padding(.leading, indent)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 5)
        .background(
            RoundedRectangle(cornerRadius: 5).fill(selected ? theme.selected : hovering ? theme.hover : .clear).padding(.horizontal, 4)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: open)
        .help(row.spoken)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.spoken))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, open)
        .accessibilityIdentifier("tabs.row.\(row.title)")
        .task(id: placeKey) { place = await Self.place(of: tab) }
    }

    private func name(_ row: TabList.Row) -> some View {
        Text(verbatim: row.title)
            .font(.system(size: ChromeMetrics.text(10)))
            .foregroundStyle(theme.text3)
            .lineLimit(1)
            .truncationMode(.middle)
    }

    private func state(_ row: TabList.Row) -> some View {
        Text(verbatim: row.state).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(stateColor(row)).lineLimit(1)
    }

    /// Under the title: past the icon, or the dot.
    private var indent: CGFloat { ChromeMetrics.tabIcons ? 24 : 13 }

    private func stateColor(_ row: TabList.Row) -> Color {
        switch row.mark {
        case .waiting: TabStatusStyle.waiting
        case .failed: TabStatusStyle.failed
        case .done: TabStatusStyle.done
        case .none: row.isWorking ? TabStatusStyle.working : theme.text3
        }
    }

    private func pullColor(_ state: PullRequestSummary.State?) -> Color {
        switch state {
        case .merged: TabStatusStyle.merged
        case .closed: TabStatusStyle.failed
        default: theme.dimText
        }
    }

    /// Its checkout's root and HEAD's branch, read off the main thread: the
    /// root as the sidebar finds it (`Tab.checkoutSource`).
    private static func place(of tab: Tab) async -> TabListPlace? {
        let working = tab.workingDirectory
        let agentDirectory = tab.agentDirectory
        let attached = tab.attachedCheckout
        return await Task.detached(priority: .utility) { () -> TabListPlace? in
            let root: URL? =
                if let attached { attached } else if let agentDirectory { FileTreeModel.treeRoot(for: agentDirectory) } else {
                    working.map { FileTreeModel.treeRoot(for: $0) }
                }
            guard let root else { return nil }
            return TabListPlace(root: root.path, head: AgentOverviewModel.branch(in: root.path))
        }.value
    }
}
