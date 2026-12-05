import SwiftUI

/// The overview's Tasks (ERA-N1): one row a worktree, in the column its
/// state puts it — Needs You, Working, In Review, Open, No Tab, Done. A
/// row's press goes to its tab, or opens its task again with its own
/// conversation.
package struct TaskBoardView: View {
    package let rows: [TaskBoard.Row]
    package let highlighted: String?
    @ObservedObject package var theme: ChromeTheme
    package let onTask: (TaskBoard.Row) -> Void
    package var onForget: ((TaskBoard.Row) -> Void)?
    /// Archive Task… (#61), for a task whose worktree is there.
    package var onArchive: ((TaskBoard.Row) -> Void)?

    package var body: some View {
        if rows.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("No tasks yet").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
                Text("New Task makes a worktree on its own branch with an agent in it; each is a row here, kept after its tab is closed.")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
            }
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .accessibilityIdentifier("overview.board.empty")
        } else {
            ScrollViewReader { scroller in
                ScrollView([.horizontal, .vertical]) {
                    HStack(alignment: .top, spacing: 12) {
                        ForEach(Self.columns(rows), id: \.column) { group in
                            VStack(alignment: .leading, spacing: 8) {
                                HStack(spacing: 6) {
                                    Text(verbatim: group.column.title).font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                                        .foregroundStyle(group.column == .needsYou ? TabStatusStyle.signal : theme.text)
                                    Text(verbatim: "\(group.rows.count)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                                }
                                .accessibilityElement(children: .combine)
                                .accessibilityIdentifier("overview.board.column.\(group.column.rawValue)")
                                ForEach(group.rows) { row in
                                    TaskTile(
                                        row: row, theme: theme, highlighted: row.id == highlighted, onOpen: { onTask(row) },
                                        onForget: row.record == nil ? nil : onForget.map { forget in { forget(row) } },
                                        onArchive: row.column == .archived ? nil : onArchive.map { archive in { archive(row) } }
                                    )
                                    .id(row.id)
                                }
                            }
                            .frame(width: 240, alignment: .topLeading)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                }
                .onChange(of: highlighted) { _, id in
                    guard let id else { return }
                    withAnimation(.easeOut(duration: 0.15)) { scroller.scrollTo(id) }
                }
            }
        }
    }

    /// The rows by column, in the columns' order, only those with a row.
    package static func columns(_ rows: [TaskBoard.Row]) -> [(column: TaskBoard.Column, rows: [TaskBoard.Row])] {
        TaskBoard.Column.allCases.compactMap { column in
            let these = rows.filter { $0.column == column }
            return these.isEmpty ? nil : (column, these)
        }
    }

    /// The header's line in Tasks: "2 tasks · 1 needs you · 1 without a tab".
    package static func summary(_ rows: [TaskBoard.Row]) -> String {
        var parts = [rows.count == 1 ? "1 task" : "\(rows.count) tasks"]
        let needs = rows.count { $0.column == .needsYou }
        if needs > 0 { parts.append(needs == 1 ? "1 needs you" : "\(needs) need you") }
        let closed = rows.count { $0.tab == nil && $0.column != .archived }
        if closed > 0 { parts.append("\(closed) without a tab") }
        let archived = rows.count { $0.column == .archived }
        if archived > 0 { parts.append("\(archived) archived") }
        return parts.joined(separator: " · ")
    }
}

/// One task: its text, branch, agent, pull request, and its tab or Open.
package struct TaskTile: View {
    package let row: TaskBoard.Row
    @ObservedObject package var theme: ChromeTheme
    package var highlighted = false
    package let onOpen: () -> Void
    package var onForget: (() -> Void)?
    package var onArchive: (() -> Void)?
    @State private var hovering = false

    package var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(verbatim: row.title).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(2)
            HStack(spacing: 5) {
                Image(systemName: "arrow.triangle.branch").font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: row.branch).lineLimit(1).truncationMode(.middle)
                if let pr = row.pullRequest { Text(verbatim: "#\(pr.number)").foregroundStyle(Self.color(pr.state)) }
            }
            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            HStack(spacing: 6) {
                if let agent = row.agent {
                    Label(agent.name, systemImage: agent.symbol).labelStyle(.titleAndIcon)
                }
                Spacer(minLength: 4)
                if row.column == .archived {
                    Button("Restore") { onOpen() }
                        .buttonStyle(.borderless).foregroundStyle(theme.text)
                        .help("Its worktree made again from its branch, the repository's setup run, its tab opened — its agent resumed if you say so")
                        .accessibilityIdentifier("overview.task.restore")
                } else if row.tab == nil {
                    Button(row.record?.agent != nil ? "Open Again" : "Open") { onOpen() }
                        .buttonStyle(.borderless).foregroundStyle(theme.text)
                        .help(row.record?.session != nil ? "A tab in its worktree, its agent back in its own conversation" : "A tab in its worktree")
                        .accessibilityIdentifier("overview.task.open")
                } else if row.tabs > 1 {
                    Text(verbatim: "\(row.tabs) tabs")
                }
            }
            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .background(RoundedRectangle(cornerRadius: 8).fill(hovering ? theme.selected : theme.selected.opacity(0.55)))
        .overlay(
            RoundedRectangle(cornerRadius: 8).strokeBorder(
                highlighted ? theme.text.opacity(0.85) : row.column == .needsYou ? TabStatusStyle.signal.opacity(0.8) : theme.dimText.opacity(0.18),
                lineWidth: highlighted ? 2 : 1)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: onOpen)
        .help(row.task.isEmpty ? row.worktree : row.task + "\n\n" + row.worktree)
        .contextMenu {
            Button(
                row.column == .archived ? "Restore" : row.tab != nil ? "Go to Tab" : row.record?.agent != nil ? "Open Again" : "Open", action: onOpen)
            if let onArchive { Button("Archive Task…", action: onArchive) }
            if let onForget { Button("Forget Task", action: onForget) }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: Self.spoken(row)))
        .accessibilityAddTraits(highlighted ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, onOpen)
        .accessibilityIdentifier("overview.task.\(row.worktree)")
    }

    static func color(_ state: TaskRecord.PullRequestRef.State) -> Color {
        switch state {
        case .open: TabStatusStyle.done
        case .draft: .secondary
        case .merged: .purple
        case .closed: TabStatusStyle.failed
        }
    }

    /// A row in words: its task, column, branch, agent, pull request, tab.
    package static func spoken(_ row: TaskBoard.Row) -> String {
        var parts = [row.title, row.column.title, "on \(row.branch)"]
        if let agent = row.agent { parts.append(agent.name) }
        if let pr = row.pullRequest { parts.append("pull request \(pr.number), \(pr.state.rawValue)") }
        if row.column != .archived { parts.append(row.tab == nil ? "no tab open" : row.tabs > 1 ? "\(row.tabs) tabs" : "a tab open") }
        return parts.joined(separator: ", ")
    }
}
