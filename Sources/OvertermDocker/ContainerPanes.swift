import AppKit
import SwiftUI

/// The detail's tabs.
package enum ContainerTab: String, CaseIterable, Identifiable {
    case overview, logs, files, inspect, stats

    package var id: String { rawValue }
    package var title: String { rawValue.capitalized }
}

/// The Files tab: a folder at a time, a file to the editor (saved back
/// into the container), or to the Mac (`DockerFolderList`); or what
/// changed since it started.
package struct DockerFilesPane: View {
    package let container: ContainerSummary
    @ObservedObject package var session: ContainerSession
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions
    @State private var showingChanges = false

    package var body: some View {
        Group {
            if showingChanges {
                VStack(spacing: 0) {
                    HStack(spacing: 2) {
                        picker
                        Spacer(minLength: 6)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: ChromeMetrics.row(28))
                    Rectangle().fill(theme.border).frame(height: 1)
                    changes
                }
            } else {
                DockerFolderList(browser: session, source: .of(container), theme: theme, actions: actions, leading: AnyView(picker))
            }
        }
        .onChange(of: showingChanges) { _, on in if on { session.loadChanges() } }
    }

    private var picker: some View {
        Picker("", selection: $showingChanges) {
            Text("Folders").tag(false)
            Text("Changes").tag(true)
        }
        .pickerStyle(.segmented).labelsHidden().fixedSize().controlSize(.small)
        .help("What it wrote, added and deleted since it started")
    }

    /// Since it started: added, modified, deleted — a file a click from
    /// the editor.
    private var changes: some View {
        List {
            if let changes = session.changes {
                if changes.isEmpty { Text("Nothing changed since it started.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3) }
                ForEach(changes, id: \.Path) { change in
                    let (mark, color): (String, Color) =
                        switch change.Kind {
                        case .added: ("A", TabStatusStyle.done)
                        case .modified: ("M", TabStatusStyle.waiting)
                        case .deleted: ("D", TabStatusStyle.failed)
                        }
                    Button {
                        if change.Kind != .deleted { actions.openFile(.of(container), change.Path) }
                    } label: {
                        HStack(spacing: 8) {
                            Text(verbatim: mark).font(.system(size: ChromeMetrics.text(11), weight: .bold, design: .monospaced)).foregroundStyle(color).frame(width: 14)
                            Text(verbatim: change.Path).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text).lineLimit(1)
                                .truncationMode(.head)
                            Spacer()
                        }
                        .frame(height: ChromeMetrics.row(20))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            } else {
                ProgressView().controlSize(.small)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .accessibilityIdentifier("docker.changes")
    }
}

/// The Inspect tab: the engine's JSON, secrets taken out.
package struct DockerInspectPane: View {
    @ObservedObject package var session: ContainerSession
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions

    package var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("As the engine says it, secrets hidden").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                Spacer()
                Button("Copy") { if let json = session.json { actions.copy(json) } }.font(.system(size: ChromeMetrics.text(11.5))).disabled(session.json == nil)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            Rectangle().fill(theme.border).frame(height: 1)
            if let json = session.json {
                let lines = json.split(separator: "\n", omittingEmptySubsequences: false)
                LogTextView(
                    count: lines.count, revision: json.hashValue, render: { range in lines[range].map { Self.line(String($0), theme: theme) } },
                    wrap: false, follow: false, identifier: "docker.text")
            } else {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .onAppear { session.loadJSON() }
    }

    /// A key in the text colour, its value dimmer.
    package static func line(_ text: String, theme: ChromeTheme) -> NSAttributedString {
        let out = NSMutableAttributedString(string: text, attributes: [.font: LogStyle.font, .foregroundColor: theme.textNS.withAlphaComponent(0.7)])
        if let range = text.range(of: #"^\s*"[^"]+"(?= :)"#, options: .regularExpression) {
            out.addAttribute(.foregroundColor, value: theme.textNS, range: NSRange(range, in: text))
        }
        return out
    }
}

/// The Stats tab: a sample a second while it is open, the last 15 minutes
/// of them drawn by the app's time charts (DOCK-U12) — CPU, memory against
/// its limit, network and disk as rates — sharing one cursor.
package struct DockerStatsPane: View {
    package let container: ContainerSummary
    @ObservedObject package var session: ContainerSession
    @ObservedObject package var theme: ChromeTheme
    @StateObject private var cursor = TimeChartCursor()

    package var body: some View {
        ScrollView {
            if container.state != .running {
                Text("Stats are read while it runs.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(20)
            } else if let usage = session.usage {
                VStack(spacing: 12) {
                    let charts = session.stats.charts(id: container.Id)
                    ForEach(charts, id: \.id) { data in
                        TimeChartView(
                            data: data, cursor: cursor, headline: Self.headline(data.id, usage: usage), span: Self.span(session.stats),
                            height: data.id.hasSuffix(".cpu") || data.id.hasSuffix(".memory") ? 90 : 70,
                            copy: { text in
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(text, forType: .string)
                            }, theme: theme)
                    }
                    HStack(alignment: .top, spacing: 12) {
                        tile("Network", "↓ \(Self.bytes(usage.networkIn))", detail: "↑ \(Self.bytes(usage.networkOut)) since it started")
                        tile("Disk", "R \(Self.bytes(usage.diskRead))", detail: "W \(Self.bytes(usage.diskWrite)) since it started")
                        tile("Processes", "\(usage.processes)", detail: " ")
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    if let top = session.processes { processes(top) }
                }
                .padding(16)
            } else {
                ProgressView().controlSize(.small).padding(20)
            }
        }
        .accessibilityIdentifier("docker.stats")
    }

    /// What a chart's header says: the latest value, as the tiles said it.
    package static func headline(_ id: String, usage: DockerUsage) -> String? {
        if id.hasSuffix(".cpu") { return String(format: "%.1f%% of one core", usage.cpuPercent) }
        if id.hasSuffix(".memory") {
            return usage.memoryLimit > 0
                ? String(format: "%@ of %@ — %.1f%%", bytes(usage.memoryBytes), bytes(usage.memoryLimit), usage.memoryPercent) : bytes(usage.memoryBytes)
        }
        return nil
    }

    /// "last 15 min", or as much as it has.
    package static func span(_ stats: DockerStatsHistory) -> String {
        guard let window = stats.window else { return "no samples yet" }
        let minutes = Int((window.end.timeIntervalSince(window.start) / 60).rounded())
        return minutes >= 15 ? "last 15 min" : "last \(max(minutes, 1)) min"
    }

    package static func bytes(_ count: Int) -> String { DockerBytes.string(count, memory: true) }

    /// `top`'s table: its own columns, its command last and widest.
    private func processes(_ top: (titles: [String], rows: [[String]])) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Processes").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 3) {
                GridRow {
                    ForEach(Array(top.titles.enumerated()), id: \.offset) { _, title in
                        Text(verbatim: title).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).foregroundStyle(theme.text3)
                    }
                }
                ForEach(Array(top.rows.prefix(100).enumerated()), id: \.offset) { _, row in
                    GridRow {
                        ForEach(Array(row.enumerated()), id: \.offset) { index, cell in
                            Text(verbatim: cell).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text)
                                .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                                .frame(maxWidth: index == row.count - 1 ? .infinity : nil, alignment: .leading)
                        }
                    }
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.rowHover.opacity(0.6)))
        .accessibilityIdentifier("docker.processes")
    }

    private func tile(_ title: String, _ value: String, detail: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            Text(verbatim: value).font(.system(size: ChromeMetrics.text(15), weight: .medium, design: .rounded)).foregroundStyle(theme.text).monospacedDigit()
            if !detail.isEmpty { Text(verbatim: detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2) }
        }
        .padding(12)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.rowHover.opacity(0.6)))
        .accessibilityElement(children: .combine)
    }
}
