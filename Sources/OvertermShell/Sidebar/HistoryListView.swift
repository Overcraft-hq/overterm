import SwiftUI

/// The Snippets panel's History (EDIT-N7): what this folder has run, with
/// how it went, how long it took and how often — ⌘K showed only its top
/// twelve matches, and nothing could be browsed. The entries are already in
/// memory (`CommandHistory`); this view is the only one that observes them,
/// so the list is built only while it is on screen.
struct HistoryListView: View {
    @ObservedObject var history: CommandHistory
    @ObservedObject var sidebar: SidebarModel
    @ObservedObject var theme: ChromeTheme
    let actions: HistoryActions
    let checkout: String?

    var body: some View {
        let shown = CommandHistory.browse(history.entries, filter: sidebar.historyFilter, checkout: checkout)
        VStack(alignment: .leading, spacing: 0) {
            SessionFilterField(text: $sidebar.historyFilter.text, theme: theme, prompt: "Filter history", identifier: "history.filter")
            HStack(spacing: 6) {
                HistoryChip(title: "Failed", on: $sidebar.historyFilter.failedOnly, theme: theme, identifier: "history.failed")
                HistoryChip(
                    title: "This Checkout", on: $sidebar.historyFilter.thisCheckout, theme: theme, identifier: "history.thisCheckout",
                    help: checkout.map { "Only commands run in \(($0 as NSString).abbreviatingWithTildeInPath)" } ?? "No checkout here")
                Spacer(minLength: 0)
                Text(verbatim: "\(shown.count)")
                    .font(.system(size: ChromeMetrics.text(10)).monospacedDigit())
                    .foregroundStyle(theme.text3)
                    .accessibilityLabel(Text(verbatim: shown.count == 1 ? "1 command" : "\(shown.count) commands"))
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 4)

            if shown.isEmpty {
                Text(verbatim: emptyText)
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("history.empty")
                Spacer()
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(shown) { entry in
                                HistoryRowView(
                                    entry: entry, keyed: sidebar.historyKey == entry.id, theme: theme, actions: actions, anchor: sidebar.keyAnchor
                                )
                                .id(entry.id)
                            }
                        }
                        .padding(.bottom, 4)
                    }
                    .onChange(of: sidebar.historyKey) { _, picked in
                        guard let picked else { return }
                        proxy.scrollTo(picked)
                    }
                }
            }
        }
    }

    private var emptyText: String {
        let filter = sidebar.historyFilter
        if history.entries.isEmpty { return "Nothing run yet. A command you run in a terminal is listed here, with how it went." }
        if !filter.text.isEmpty { return "No command matches “\(filter.text)”." }
        if filter.failedOnly { return "Nothing has failed\(filter.thisCheckout && checkout != nil ? " in this checkout" : "")." }
        return "Nothing run in this checkout yet."
    }
}

/// A filter of History's, on or off.
private struct HistoryChip: View {
    let title: String
    @Binding var on: Bool
    @ObservedObject var theme: ChromeTheme
    let identifier: String
    var help: String?

    var body: some View {
        Button {
            on.toggle()
        } label: {
            Text(title)
                .font(.system(size: ChromeMetrics.text(10), weight: on ? .semibold : .regular))
                .foregroundStyle(on ? theme.accentText : theme.dimText)
                .padding(.horizontal, 7)
                .frame(height: ChromeMetrics.row(18))
                .background(Capsule().fill(on ? theme.accentText.opacity(0.15) : theme.hover))
        }
        .buttonStyle(.plain)
        .help(help ?? title)
        .accessibilityIdentifier(identifier)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

private struct HistoryRowView: View {
    let entry: HistoryEntry
    /// The keyboard stands here (A11Y-U2).
    var keyed = false
    @ObservedObject var theme: ChromeTheme
    let actions: HistoryActions
    let anchor: RowMenuAnchor.Holder
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 5) {
                if entry.exit != nil {
                    Image(systemName: entry.failed ? "xmark.circle.fill" : "checkmark.circle")
                        .font(.system(size: ChromeMetrics.text(9)))
                        .foregroundStyle(entry.failed ? TabStatusStyle.failed : theme.dimText)
                        .accessibilityLabel(entry.failed ? "Failed" : "Succeeded")
                }
                Text(verbatim: entry.command.replacingOccurrences(of: "\n", with: " "))
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            Text(verbatim: Self.facts(entry))
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.dimText)
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(34))
        .background(RoundedRectangle(cornerRadius: 5).fill(hovering || keyed ? theme.hover : .clear).padding(.horizontal, 4))
        .overlay { if keyed { SidebarKeyRing(theme: theme) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        // A click types it in without running, as a snippet's does.
        .onTapGesture { actions.use(entry, false) }
        .contextMenu { RowMenuEntries(SidebarRowMenus.history(entry, actions: actions)) }
        .background { if keyed { RowMenuAnchor(anchor) } }
        .help(entry.command)
    }

    /// "exit 1 · 4.2 s · ×3 · 2 h ago": what is known of it.
    static func facts(_ entry: HistoryEntry) -> String {
        var parts: [String] = []
        if let exit = entry.exit { parts.append("exit \(exit)") }
        if let duration = entry.duration { parts.append(duration) }
        if entry.runs > 1 { parts.append("×\(entry.runs)") }
        parts.append(entry.ago())
        return parts.joined(separator: " · ")
    }
}
