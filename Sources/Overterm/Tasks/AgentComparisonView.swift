import SwiftUI

/// The siblings of one Try with… (ERA-N9), in the right slot: their state
/// and time from the records and tabs the window has, re-read every few
/// seconds while shown; their changes since the base counted as the
/// changes pane counts them, every 15 s while shown; their cost from the
/// agents' own logs, when it opens and on Refresh. Never read while the
/// slot shows something else.
@MainActor
package final class AgentComparisonModel: ObservableObject {
    package init() {}

    package enum Action: Sendable {
        case goToTab, review, keep, closeTabs, remove
    }

    @Published package private(set) var comparison: String?
    @Published package private(set) var entries: [AgentComparison.Entry] = []
    @Published package private(set) var now = Date()
    private var counts: [String: AgentComparison.Count] = [:]
    private var costs: [String: SessionNote.Cost] = [:]
    private var countsRead: Date?
    private var reading = false

    /// The comparison's siblings as the window knows them now.
    package var read: (String, [String: AgentComparison.Count], [String: SessionNote.Cost]) -> [AgentComparison.Entry] = { _, _, _ in [] }
    /// Each sibling's changes since its base.
    package var readCounts: ([AgentComparison.Entry]) async -> [String: AgentComparison.Count] = { _ in [:] }
    /// Each sibling's cost, from its agent's own log.
    package var readCosts: ([AgentComparison.Entry]) async -> [String: SessionNote.Cost] = { _ in [:] }
    package var perform: (Action, AgentComparison.Entry) -> Void = { _, _ in }
    /// `b`'s head against `a`'s, in a review tab.
    package var compare: (AgentComparison.Entry, AgentComparison.Entry) -> Void = { _, _ in }

    package func open(_ comparison: String) {
        if self.comparison != comparison {
            counts = [:]
            costs = [:]
            countsRead = nil
        }
        self.comparison = comparison
        refresh()
        Task { await reload(costs: true) }
    }

    /// The state and time again, from what the window holds: no read.
    package func refresh(now: Date = Date()) {
        guard let comparison else { return }
        self.now = now
        let fresh = read(comparison, counts, costs)
        if fresh != entries { entries = fresh }
    }

    /// The changes again — and the costs, when asked.
    package func reload(costs alsoCosts: Bool) async {
        guard !reading, comparison != nil else { return }
        reading = true
        defer { reading = false }
        let listed = entries
        counts = await readCounts(listed)
        countsRead = Date()
        if alsoCosts { costs = await readCosts(listed) }
        refresh()
    }

    /// The view's clock while shown: state every 5 s, changes every 15.
    package func tick() async {
        refresh()
        if countsRead.map({ Date().timeIntervalSince($0) >= 15 }) ?? true { await reload(costs: false) }
    }

    package func act(_ action: Action, _ entry: AgentComparison.Entry) { perform(action, entry) }
}

package struct AgentComparisonView: View {
    @ObservedObject package var model: AgentComparisonModel
    @ObservedObject package var theme: ChromeTheme

    package init(model: AgentComparisonModel, theme: ChromeTheme) {
        self.model = model
        self.theme = theme
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if model.entries.isEmpty {
                Text(verbatim: "New Task’s Try with… gives one task to two or three agents; they are compared here.")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer()
            } else {
                header
                Divider()
                ScrollView {
                    VStack(alignment: .leading, spacing: 10) {
                        ForEach(model.entries) { card($0) }
                        Text(verbatim: "Compare with… reads the branches’ commits: what isn’t committed yet isn’t in it. Review shows a sibling’s whole change, committed or not.")
                            .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(12)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .task(id: model.comparison) {
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 5_000_000_000)
                guard !Task.isCancelled else { return }
                await model.tick()
            }
        }
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: "square.split.3x1").foregroundStyle(theme.dimText)
            Text(verbatim: "Try with… “\(AgentComparison.title(model.entries))”").font(.system(size: ChromeMetrics.text(13), weight: .semibold))
                .foregroundStyle(theme.text).lineLimit(1)
            Spacer()
            Button {
                Task { await model.reload(costs: true) }
            } label: {
                Image(systemName: "arrow.clockwise")
            }
            .buttonStyle(.borderless).help("Read the changes and costs again")
        }
        .padding(12)
    }

    private func card(_ entry: AgentComparison.Entry) -> some View {
        let kept = AgentComparison.kept(model.entries)
        let others = model.entries.filter { $0.worktree != entry.worktree }
        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(verbatim: entry.agent?.name ?? "Shell").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                Text(verbatim: entry.branch).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
                    .lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 6)
                Text(verbatim: entry.kept ? "Kept" : AgentComparison.stateText(entry))
                    .font(.system(size: ChromeMetrics.text(10), weight: .medium))
                    .foregroundStyle(entry.kept ? Color.green : entry.state == .needsYou ? Color.orange : theme.dimText)
            }
            Text(verbatim: "\(AgentComparison.duration(AgentComparison.elapsed(entry, now: model.now))) · \(AgentComparison.countText(entry))")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
            Text(verbatim: AgentComparison.costText(entry.cost)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            if let kept, !entry.kept {
                Text(verbatim: AgentComparison.windDownText(AgentComparison.windDown(entry))).font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 6) {
                    switch AgentComparison.windDown(entry) {
                    case .closeTabs(let count):
                        Button(count == 1 ? "Close Tab…" : "Close \(count) Tabs…" as String) { model.act(.closeTabs, entry) }
                            .accessibilityIdentifier("comparison.closeTabs.\(entry.branch)")
                    case .remove:
                        Button("Remove Worktree…") { model.act(.remove, entry) }
                            .accessibilityIdentifier("comparison.remove.\(entry.branch)")
                    }
                    Button("Review") { model.act(.review, entry) }
                }
                .controlSize(.small)
                .help("Not \(kept.agent?.name ?? "the one") kept: wound down here, each step asked" as String)
            } else {
                HStack(spacing: 6) {
                    if entry.tab != nil { Button("Go to Tab") { model.act(.goToTab, entry) } }
                    Button("Review") { model.act(.review, entry) }
                        .help("Its whole change since \(entry.base.isEmpty ? "its base" : entry.base), committed or not, in a review tab" as String)
                    if !others.isEmpty {
                        Menu("Compare with…") {
                            ForEach(others) { other in
                                Button("\(other.agent?.name ?? other.branch) — what \(entry.agent?.name ?? entry.branch) has that it hasn’t" as String) {
                                    model.compare(other, entry)
                                }
                            }
                        }
                        .menuStyle(.borderlessButton).fixedSize()
                    }
                    if kept == nil {
                        Button("Keep This One…") { model.act(.keep, entry) }
                            .help("Keeps this one; the others are then offered for removal, each asked")
                            .accessibilityIdentifier("comparison.keep.\(entry.branch)")
                    }
                }
                .controlSize(.small)
            }
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 6).fill(entry.kept ? theme.hover : theme.panelGround))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(theme.dimText.opacity(0.25)))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("comparison.entry.\(entry.branch)")
    }
}
