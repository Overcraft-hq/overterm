import Combine
import SwiftUI

/// The tabs that need you, kept up as any tab's mark changes. The strip
/// observes the store, which says nothing when one tab's activity does: a
/// mark cleared by looking at the tab left the chip saying "1 need you",
/// and its list, read afresh when opened, empty.
@MainActor
package final class AttentionWatch: ObservableObject {
    /// Blocked first — the longest waiting first —, then failed, then
    /// finished: the order you want to deal with them in.
    @Published package private(set) var waiting: [Tab] = []
    private var marks: [TabActivity.Mark] = []
    private var subscription: AnyCancellable?

    package init(store: TabStore) {
        waiting = Self.waiting(in: store.tabs)
        marks = waiting.map(\.activity.mark)
        subscription = store.$tabs
            .map { tabs in Publishers.MergeMany(tabs.map { $0.$activity.map { _ in () } }).prepend(()) }
            .switchToLatest()
            // `@Published` emits before the change: read the tabs after it.
            .receive(on: DispatchQueue.main)
            .sink { [weak self, weak store] in
                guard let self, let store else { return }
                let now = Self.waiting(in: store.tabs)
                // The marks too: a tab whose mark changed kind left the chip
                // saying "1 finished" of one that now waits.
                let marks = now.map(\.activity.mark)
                if marks != self.marks || now.map(\.id) != self.waiting.map(\.id) {
                    self.marks = marks
                    self.waiting = now
                }
            }
    }

    /// The longest waiting first among the waiting (AGT-U7), tab order otherwise.
    package static func waiting(in tabs: [Tab]) -> [Tab] {
        tabs.filter(\.activity.needsAttention).enumerated().sorted {
            TabActivity.comesFirst($0.element.activity, $1.element.activity) ?? ($0.offset < $1.offset)
        }.map(\.element)
    }
}

/// "3 need you" in the strip, and the list behind it.
///
/// A mark on a tab says *that* tab wants you; with four islands and twenty
/// tabs it does not say how much is waiting in total, and the ones that are
/// collapsed or scrolled out of the strip say nothing at all. This counts
/// them in one place and takes you to any of them — the strip's answer to
/// "what is outstanding", next to the Dock badge's.
package struct AttentionChip: View {
    @ObservedObject package var store: TabStore
    @StateObject private var attention: AttentionWatch
    @ObservedObject package var theme: ChromeTheme
    /// The next-one key as bound now, in the tooltip and the list's foot.
    @ObservedObject private var keys: Keybindings
    package let select: (Tab) -> Void
    @State private var showing = false

    package init(store: TabStore, theme: ChromeTheme, keys: Keybindings = .shared, select: @escaping (Tab) -> Void) {
        self.store = store
        self.theme = theme
        self._keys = ObservedObject(wrappedValue: keys)
        self.select = select
        _attention = StateObject(wrappedValue: AttentionWatch(store: store))
    }

    private var waiting: [Tab] { attention.waiting }
    /// "2 waiting · 1 failed": the Inbox's and the overview's words (AGT-U5).
    private var summary: String { AttentionSummary(marks: waiting.map(\.activity.mark)).text }

    package var body: some View {
        if !waiting.isEmpty {
            Button {
                showing.toggle()
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "exclamationmark.circle.fill").font(.system(size: ChromeMetrics.text(11)))
                    Text(verbatim: summary)
                        .font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                }
                .foregroundStyle(theme.orangeText)
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(28))
                .background(Capsule().fill(theme.attnBg))
                .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            // A11Y-G2: a chip says what it counts, and how many.
            .accessibilityLabel(Text(verbatim: StripElement.chip("Tabs that need you", count: waiting.count).label))
            .accessibilityValue(Text(verbatim: summary))
            .accessibilityIdentifier("strip.attention")
            .help(KeyHints.text("Tabs that need you — %@ for the next one", command: "tabs.nextAttention", keys: keys) ?? "Tabs that need you")
            .popover(isPresented: $showing, arrowEdge: .bottom) {
                AttentionList(
                    tabs: waiting, summary: summary, store: store, theme: theme, next: KeyHints.key("tabs.nextAttention", keys: keys),
                    select: { tab in
                        showing = false
                        select(tab)
                    })
            }
        }
    }
}

private struct AttentionList: View {
    let tabs: [Tab]
    let summary: String
    @ObservedObject var store: TabStore
    @ObservedObject var theme: ChromeTheme
    /// Next Failure or Tab That Needs You's key now; nil while unbound.
    let next: String?
    let select: (Tab) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: summary)
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                .foregroundStyle(theme.text2)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
            ForEach(tabs) { tab in
                AttentionRow(tab: tab, group: store.group(of: tab), theme: theme, select: { select(tab) })
            }
            if let next {
                Divider().padding(.horizontal, 10).padding(.vertical, 5)
                HStack {
                    Text("Jump to next").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                    Spacer()
                    Text(verbatim: next).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                }
                .padding(.horizontal, 10)
                .padding(.bottom, 6)
            }
        }
        .padding(5)
        .frame(width: 340)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }
}

private struct AttentionRow: View {
    @ObservedObject var tab: Tab
    let group: TabGroup?
    @ObservedObject var theme: ChromeTheme
    let select: () -> Void
    @State private var hovering = false

    private var detail: String {
        tab.activity.note ?? GroupFocus.describe(tab.activity.mark)
    }

    var body: some View {
        Button(action: select) {
            HStack(spacing: 8) {
                Circle()
                    .fill(TabStatusStyle.color(for: tab.activity, idle: theme.segIdle))
                    .frame(width: 8, height: 8)
                VStack(alignment: .leading, spacing: 1) {
                    Text(tab.title).font(.system(size: ChromeMetrics.text(13))).foregroundStyle(theme.text).lineLimit(1)
                    HStack(spacing: 6) {
                        Text(detail)
                            .font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(tab.activity.mark == .waiting ? theme.orangeText : theme.text3)
                            .lineLimit(1)
                        // How long it has waited (AGT-U7), read again every half minute.
                        if tab.activity.mark == .waiting, let since = tab.activity.waitingSince {
                            TimelineView(.periodic(from: .now, by: 30)) { context in
                                Text(verbatim: TabActivity.waited(since: since, now: context.date))
                                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                                    .fixedSize()
                            }
                        }
                    }
                }
                Spacer(minLength: 8)
                if let group {
                    HStack(spacing: 5) {
                        RoundedRectangle(cornerRadius: 2).fill(group.color.color).frame(width: 8, height: 8)
                        Text(verbatim: group.name).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                    }
                }
            }
            .padding(.horizontal, 10)
            .frame(height: ChromeMetrics.row(40))
            .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.rowSel : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        // A11Y (AGT-U11): the dot's colour in words, on the row's one element.
        .accessibilityValue(Text(verbatim: StatusWords.state(tab.activity)))
    }
}
