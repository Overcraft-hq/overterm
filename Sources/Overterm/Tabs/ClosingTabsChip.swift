import SwiftUI

/// "1 closed · 0:24" in the strip while a closed tab still runs, and the
/// list behind it: Reopen gives it back, End Now ends it.
package struct ClosingTabsChip: View {
    @ObservedObject package var store: TabStore
    @ObservedObject package var theme: ChromeTheme
    package let reopen: (Tab.ID) -> Void
    package let end: (Tab.ID) -> Void
    @State private var showing = false

    package init(store: TabStore, theme: ChromeTheme, reopen: @escaping (Tab.ID) -> Void, end: @escaping (Tab.ID) -> Void) {
        self.store = store
        self.theme = theme
        self.reopen = reopen
        self.end = end
    }

    package var body: some View {
        if let first = store.closing.min(by: { $0.clock.deadline < $1.clock.deadline }) {
            Button {
                showing.toggle()
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "clock.arrow.circlepath").font(.system(size: ChromeMetrics.text(11)))
                    TimelineView(.periodic(from: .now, by: 1)) { _ in
                        Text(verbatim: "\(store.closing.count) closed · \(first.clock.words())")
                            .font(.system(size: ChromeMetrics.text(12), weight: .semibold)).monospacedDigit().lineLimit(1).fixedSize()
                    }
                }
                .foregroundStyle(theme.text)
                .padding(.horizontal, 8)
                .frame(height: ChromeMetrics.row(28))
                .background(Capsule().fill(theme.selected))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.trailing, 6)
            .help(KeyHints.help("Still running: Reopen Closed Tab brings it back", command: "tabs.reopenClosed"))
            .accessibilityIdentifier("strip.closing")
            .popover(isPresented: $showing, arrowEdge: .bottom) {
                ClosingTabsList(store: store, theme: theme, reopen: reopen, end: end) { showing = false }
            }
        }
    }
}

package struct ClosingTabsList: View {
    @ObservedObject package var store: TabStore
    @ObservedObject package var theme: ChromeTheme
    package let reopen: (Tab.ID) -> Void
    package let end: (Tab.ID) -> Void
    package let close: () -> Void

    package init(
        store: TabStore, theme: ChromeTheme, reopen: @escaping (Tab.ID) -> Void, end: @escaping (Tab.ID) -> Void, close: @escaping () -> Void
    ) {
        self.store = store
        self.theme = theme
        self.reopen = reopen
        self.end = end
        self.close = close
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Closed, still running").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                .padding(.horizontal, 8).padding(.vertical, 4)
            // Newest first, as Reopen Closed Tab takes them.
            ForEach(store.closing.reversed()) { entry in
                HStack(spacing: 8) {
                    Text(verbatim: entry.tab.title).font(.system(size: ChromeMetrics.text(13))).foregroundStyle(theme.text)
                        .lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 8)
                    TimelineView(.periodic(from: .now, by: 1)) { _ in
                        Text(verbatim: entry.clock.words()).font(.system(size: ChromeMetrics.text(11))).monospacedDigit().foregroundStyle(theme.text2)
                    }
                    Button("Reopen") {
                        close()
                        reopen(entry.id)
                    }
                    .accessibilityIdentifier("strip.closing.reopen")
                    Button("End Now") {
                        if store.closing.count == 1 { close() }
                        end(entry.id)
                    }
                    .accessibilityIdentifier("strip.closing.end")
                }
                .controlSize(.small)
                .padding(.horizontal, 8)
                .frame(height: ChromeMetrics.row(32))
            }
        }
        .padding(6)
        .frame(width: 340)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }
}
