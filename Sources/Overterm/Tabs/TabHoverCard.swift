import AppKit
import SwiftUI

/// What resting on a tab shows, in place of a plain tooltip: each pane's
/// program or agent, its folder and branch, its state and for how long,
/// then the question, the ports and the pull request.
///
/// Made from what the window already holds — the tab, its panes' ledgers
/// and ports, `WorktreeModel`'s worktrees and pull requests —, so hovering
/// reads nothing. Pure once its facts are plain values.
package struct TabHoverCard: Equatable {
    package struct Pane: Equatable, Identifiable {
        package let id: Int
        package let tile: TabTile
        package let name: String
        /// `~/src/shop`, cut in the middle where it doesn't fit.
        package let folder: String?
        package let branch: String?
        /// "Working · 3 min".
        package let state: String
        package let mark: TabActivity.Mark
    }

    package var title: String
    package var panes: [Pane]
    /// What it asks, while it waits; never while presenting.
    package var question: String?
    /// The strip's other words: its agent's line, a quiet agent, a pinned
    /// context, muted, suspended.
    package var notes: [String] = []
    package var ports: String?
    package var pullRequest: String?

    /// "<1 min", "4 min", "2 h 5 min", "3 d".
    package static func lasting(since: Date, now: Date) -> String {
        let minutes = Int(max(0, now.timeIntervalSince(since)) / 60)
        if minutes < 1 { return "<1 min" }
        if minutes < 60 { return "\(minutes) min" }
        let hours = minutes / 60
        return hours < 24 ? "\(hours) h \(minutes % 60) min" : "\(hours / 24) d"
    }

    /// A pane's state. `activity`: the tab's, for the pane it is about; nil
    /// for the others, which say only whether a command runs.
    package static func state(activity: TabActivity?, runningSince: Date?, isRunning: Bool, now: Date) -> String {
        func with(_ words: String, _ since: Date?) -> String { since.map { "\(words) · \(lasting(since: $0, now: now))" } ?? words }
        if let activity {
            switch activity.mark {
            case .waiting: return with("Waiting for you", activity.waitingSince)
            case .failed: return "Failed"
            case .done: return "Finished"
            case .none: break
            }
            if activity.isWorking { return with(activity.percent.map { "Working \($0)%" } ?? "Working", activity.workingSince) }
        }
        return isRunning ? with("Running", runningSince) : "Idle"
    }

    @MainActor package static func of(_ tab: Tab, worktrees: [Worktree], pullRequests: [String: PullRequestSummary], now: Date = Date()) -> TabHoverCard {
        // The mark's pane, else the one its agent works in.
        let about = tab.markedTerminal ?? (tab.activity.mark == .none ? tab.terminals.first { tab.shownAgent(of: $0) != nil } : nil) ?? tab.terminal
        let home = NSHomeDirectory()
        let panes = tab.terminals.enumerated().map { index, pane in
            let key = ObjectIdentifier(pane)
            let directory = tab.shownAgent(of: pane) != nil ? tab.agentDirectory ?? pane.workingDirectory : pane.workingDirectory
            let command = tab.programCommands[key]
            let tile = tab.tile(of: pane) ?? TabTile(.shell)
            // A program the table doesn't know is still named.
            let name = tile == TabTile(.shell) ? command.flatMap { ShellCommandLine.commands(in: $0).first?.tool } ?? tile.name : tile.name
            return Pane(
                id: index, tile: tile, name: name,
                folder: directory.map { $0 == home || $0.hasPrefix(home + "/") ? "~" + $0.dropFirst(home.count) : $0 },
                branch: directory.flatMap { TabList.worktree(containing: $0, in: worktrees)?.branch },
                state: state(activity: pane === about ? tab.activity : nil, runningSince: tab.commandsSince[key], isRunning: command != nil, now: now),
                mark: pane === about ? tab.activity.mark : .none)
        }
        var card = TabHoverCard(title: tab.title, panes: panes)
        let presenting = SplitHostView.presenting
        if tab.activity.mark == .waiting, !presenting, let note = tab.activity.note { card.question = TabQuestion.text(note, limit: 240) }
        if tab.activity.mark == .failed || tab.activity.mark == .done, let note = tab.activity.note { card.notes.append(note) }
        if !presenting, let status = tab.agentStatus { card.notes.append(status.shown(now: now)) }
        if let quiet = tab.quiet { card.notes.append(quiet.text(agent: tab.agent?.name, now: now)) }
        if let badge = tab.kubeBadge { card.notes.append(badge.help) }
        if let why = tab.kubeNotWatched { card.notes.append(why) }
        if tab.isSuspended { card.notes.append("Suspended: right-click to resume") }
        if tab.isMuted { card.notes.append("Muted: no notification, sound or Dock count") }
        card.ports = TabList.portsLine((tab.ports + tab.containerPorts + tab.forwardPorts).map(\.port), limit: 6)
        let checkout = tab.agentDirectory ?? tab.workingDirectory
        if let branch = checkout.flatMap({ TabList.worktree(containing: $0, in: worktrees)?.branch }) {
            card.pullRequest = pullRequests[branch].map(TabList.pullRequestLine)
        }
        return card
    }
}

package struct TabHoverCardView: View {
    package let card: TabHoverCard
    @ObservedObject package var theme: ChromeTheme

    package init(card: TabHoverCard, theme: ChromeTheme) {
        self.card = card
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package static let width: CGFloat = 320

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: card.title)
                .font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                .foregroundStyle(theme.text)
                .lineLimit(2)
            if let question = card.question {
                Text(verbatim: question)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.orangeText)
                    .lineLimit(4)
                    .fixedSize(horizontal: false, vertical: true)
            }
            ForEach(card.panes) { pane in row(pane) }
            if card.ports != nil || card.pullRequest != nil {
                HStack(spacing: 12) {
                    if let ports = card.ports {
                        Text(verbatim: ports).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    }
                    if let pull = card.pullRequest { Text(verbatim: "Pull request \(pull)").font(.system(size: ChromeMetrics.text(11))) }
                }
                .foregroundStyle(theme.text2)
                .lineLimit(1)
            }
            ForEach(card.notes, id: \.self) { note in
                Text(verbatim: note)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text2)
                    .lineLimit(3)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(12)
        .frame(width: Self.width, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.tabSel))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(theme.text3.opacity(0.4), lineWidth: 1))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    private func row(_ pane: TabHoverCard.Pane) -> some View {
        HStack(alignment: .top, spacing: 8) {
            TabTilesView(tiles: [pane.tile], theme: theme, selected: true) { EmptyView() }
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    Text(verbatim: pane.name).foregroundStyle(theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                    Text(verbatim: pane.state).foregroundStyle(pane.mark == .waiting ? theme.orangeText : theme.text2).lineLimit(1).layoutPriority(1)
                }
                .font(.system(size: ChromeMetrics.text(12)))
                if pane.folder != nil || pane.branch != nil {
                    HStack(spacing: 8) {
                        if let folder = pane.folder { Text(verbatim: folder).lineLimit(1).truncationMode(.middle) }
                        if let branch = pane.branch {
                            Label {
                                Text(verbatim: branch).lineLimit(1).truncationMode(.middle)
                            } icon: {
                                Image(systemName: "arrow.triangle.branch")
                            }
                            .labelStyle(.titleAndIcon)
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text2)
                }
            }
        }
    }
}
