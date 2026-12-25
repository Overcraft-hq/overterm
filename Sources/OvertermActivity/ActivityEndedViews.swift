import SwiftUI

/// Processes' "Ended in the last 15 min" group under the list (ACT-N6):
/// the tabs' processes that ended while the page read, the filter's own
/// (`is:ended`, `exit:>0`), folded by its header and kept so. A row: name,
/// pid, its tab, how long it ran, how it ended, its CPU and memory strips
/// from the ring; a press shows its detail beside the list. Every number
/// through `Text(verbatim:)`.
package struct ActivityEndedList: View {
    package let ended: [ActivityEndedProcess]
    /// All of them, before the filter: "3 of 5".
    package let total: Int
    @Binding package var folded: Bool
    package let selected: String?
    @ObservedObject package var theme: ChromeTheme
    package let select: (String) -> Void

    /// The rows shown before it scrolls.
    package nonisolated static let visibleRows = 4

    package init(
        ended: [ActivityEndedProcess], total: Int, folded: Binding<Bool>, selected: String?, theme: ChromeTheme, select: @escaping (String) -> Void
    ) {
        self.ended = ended
        self.total = total
        self._folded = folded
        self.selected = selected
        self._theme = ObservedObject(wrappedValue: theme)
        self.select = select
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button {
                folded.toggle()
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: folded ? "chevron.right" : "chevron.down").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        .foregroundStyle(theme.text3).frame(width: 10)
                    Text("Ended in the last 15 min").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                    Text(verbatim: Self.count(shown: ended.count, total: total)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                        .accessibilityIdentifier("activity.ended.count")
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 12)
                .frame(height: ChromeMetrics.row(24))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(
                "Your tabs' processes that ended in the last 15 minutes while the page read: how long each ran, how it ended where that can be known, its CPU and memory. Kept in memory only; is:ended lists only them"
            )
            .accessibilityIdentifier("activity.ended.header")
            if !folded {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(ended) { item in row(item) }
                    }
                }
                .frame(height: CGFloat(min(ended.count, Self.visibleRows)) * ResourceListMetrics.tallRowHeight)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.ended")
    }

    private func row(_ item: ActivityEndedProcess) -> some View {
        Button {
            select(item.id)
        } label: {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(verbatim: item.process.name).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text).lineLimit(1)
                        Text(verbatim: "pid \(item.process.identity.pid)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                        if let title = item.process.tabTitle {
                            Text(verbatim: "“\(title)”").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                        }
                    }
                    Text(verbatim: Self.line(item)).font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(item.ending?.isFailure == true ? theme.orangeText : theme.text2).lineLimit(1).truncationMode(.tail)
                }
                Spacer(minLength: 8)
                if let cpu = item.cpuStrip {
                    CPUStripView(percents: cpu, dark: theme.isDark, track: theme.text3, identifier: "activity.ended.cpuStrip")
                }
                if let memory = item.memoryStrip {
                    MemoryStripView(bytes: memory, dark: theme.isDark, track: theme.text3, identifier: "activity.ended.memoryStrip")
                }
            }
            .padding(.horizontal, 12)
            .frame(height: ResourceListMetrics.tallRowHeight)
            .background(selected == item.id ? theme.selected : Color.clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(item.summary)
        .accessibilityIdentifier("activity.ended.\(item.id)")
    }

    /// "(5)", or "(3 of 5)" when the filter leaves some out. Pure.
    package nonisolated static func count(shown: Int, total: Int) -> String {
        shown == total ? "(\(total))" : "(\(shown) of \(total))"
    }

    /// "ran 3 min 20 s · exited with code 2". Pure.
    package nonisolated static func line(_ item: ActivityEndedProcess) -> String {
        "ran \(ActivityEndedProcess.duration(item.lifetime)) · \(item.ending?.words ?? ActivityEnding.waiting)"
    }
}

/// An ended process's detail beside the list (ACT-N6): what it was, how
/// long it ran, how it ended — or why that isn't known —, its peaks, and
/// its CPU and memory over what the ring still keeps of it.
package struct ActivityEndedDetailView: View {
    package let detail: ActivityEndedDetail?
    @ObservedObject package var theme: ChromeTheme
    package var copy: ((String) -> Void)?
    package let goTo: (UUID) -> Void
    @StateObject private var cursor = TimeChartCursor()

    package init(detail: ActivityEndedDetail?, theme: ChromeTheme, copy: ((String) -> Void)? = nil, goTo: @escaping (UUID) -> Void) {
        self.detail = detail
        self._theme = ObservedObject(wrappedValue: theme)
        self.copy = copy
        self.goTo = goTo
    }

    package var body: some View {
        ScrollView {
            if let detail {
                let item = detail.item
                VStack(alignment: .leading, spacing: 12) {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text(verbatim: item.process.name).font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text)
                            Text("ended").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                                .padding(.horizontal, 6).padding(.vertical, 1)
                                .overlay(Capsule().stroke(theme.border))
                        }
                        Text(verbatim: "pid \(item.process.identity.pid)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    }
                    block("How it ended") {
                        Text(verbatim: item.ending?.words ?? ActivityEnding.waiting).font(.system(size: ChromeMetrics.text(12)))
                            .foregroundStyle(item.ending?.isFailure == true ? theme.orangeText : theme.text)
                            .fixedSize(horizontal: false, vertical: true)
                            .accessibilityIdentifier("activity.ended.detail.ending")
                        Text(verbatim: Self.lifeWords(item)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                            .accessibilityIdentifier("activity.ended.detail.life")
                    }
                    block("Where") {
                        if let title = item.process.tabTitle {
                            HStack(spacing: 8) {
                                Text(verbatim: "Tab “\(title)”").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                                if let tab = item.process.tab {
                                    Button("Go to Tab") { goTo(tab) }.controlSize(.small)
                                }
                            }
                        }
                        if let parent = item.process.parentName {
                            Text(verbatim: "Its parent: \(parent)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                        }
                    }
                    block("Its last 15 minutes") {
                        if detail.charts.isEmpty {
                            Text("Nothing of it is kept: the history keeps an ended process 15 minutes, and only what was read while the page or its tab showed")
                                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
                        } else {
                            ForEach(detail.charts, id: \.id) { data in
                                TimeChartView(data: data, cursor: cursor, span: "last 15 min", height: data.id.hasSuffix(".cpu") ? 80 : 56, copy: copy, theme: theme)
                            }
                        }
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                Text("Reading…").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).padding(12)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.ended.detail")
    }

    /// "Started 14:02:10, ran 3 min 20 s, gone by 14:05:31 · CPU at most
    /// 98.0% · memory at most 1.2 GB". Pure.
    package nonisolated static func lifeWords(_ item: ActivityEndedProcess) -> String {
        var words = ["started \(ActivityRows.clock(item.process.started)), ran \(ActivityEndedProcess.duration(item.lifetime)), gone by \(ActivityRows.clock(item.ended))"]
        if let cpu = item.process.peakCPU { words.append("CPU at most \(ActivityRows.percent(cpu))%") }
        if let memory = item.process.peakMemory { words.append("memory at most \(ActivityRows.bytes(memory))") }
        return words.joined(separator: " · ")
    }

    private func block<Content: View>(_ title: String, @ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            content()
        }
    }
}
