import AppKit
import SwiftUI

/// The Browser panel's History (⌘Y): the pages visited, by day, newest
/// first, searchable, with their icons — the profile chosen in the panel's
/// menu, or every profile's. Read only while it shows, off the main thread.
struct BrowserHistoryView: View {
    @ObservedObject var history: BrowserHistoryService
    @ObservedObject var profiles: BrowserProfileState
    @ObservedObject var theme: ChromeTheme
    let actions: BrowserPanelActions
    @State private var search = ""
    @State private var entries: [BrowserHistory.Entry] = []
    @FocusState private var searchFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: ChromeSpace.small) {
                TextField("Search History", text: $search)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .focused($searchFocused)
                    .accessibilityIdentifier("browser.history.search")
                Menu {
                    ForEach(BrowserHistory.Range.allCases, id: \.self) { range in
                        Button(range.title) { ask(clear: range) }
                    }
                } label: {
                    Text("Clear").font(.system(size: ChromeMetrics.text(11)))
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .help("Clear History…")
                .accessibilityIdentifier("browser.history.clear")
            }
            .padding(.horizontal, ChromeSpace.regular)
            .padding(.bottom, ChromeSpace.tight)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if entries.isEmpty {
                        Text(search.isEmpty ? "Pages you visit are listed here." : "No page in history matches.")
                            .font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(theme.text3)
                            .padding(.horizontal, ChromeSpace.wide)
                            .padding(.top, ChromeSpace.regular)
                            .accessibilityIdentifier("browser.history.empty")
                    }
                    ForEach(BrowserHistory.days(entries), id: \.day) { day in
                        Text(verbatim: BrowserHistory.dayTitle(day.day, now: Date()))
                            .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                            .textCase(.uppercase)
                            .foregroundStyle(theme.text3)
                            .padding(.horizontal, ChromeSpace.wide)
                            .padding(.top, ChromeSpace.regular)
                            .padding(.bottom, ChromeSpace.hair)
                            .accessibilityAddTraits(.isHeader)
                        ForEach(day.entries) { entry in
                            BrowserHistoryRow(entry: entry, theme: theme, actions: actions, delete: { delete(entry) })
                        }
                    }
                }
                .padding(.bottom, ChromeSpace.small)
            }
        }
        .accessibilityIdentifier("browser.history")
        .onAppear {
            read()
            searchFocused = true
        }
        .onChange(of: search) { _, _ in read() }
        .onChange(of: history.revision) { _, _ in read() }
        .onChange(of: profiles.panelFilter) { _, _ in read() }
    }

    private func read() {
        let wanted = search
        history.recent(profile: profiles.currentFilter, search: wanted) { found in
            guard wanted == search else { return }
            entries = found
        }
    }

    private func delete(_ entry: BrowserHistory.Entry) {
        entries.removeAll { $0.id == entry.id }
        history.delete(entry.id)
    }

    private func ask(clear range: BrowserHistory.Range) {
        let profile = profiles.currentFilter
        let whose = profile.map { id in " of the profile “\(BrowserProfiles.profile(id, in: profiles.profiles).name)”" } ?? ""
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Clear \(range.title)\(whose)?"
        alert.informativeText = "The pages visited go from history, the address field's suggestions and the command palette. Cookies and saved addresses stay."
        alert.addButton(withTitle: "Clear History").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        history.clear(range, profile: profile)
    }
}

/// One page in History: ↩ or a click opens it, ⌥ the other size; its menu the rest.
private struct BrowserHistoryRow: View {
    let entry: BrowserHistory.Entry
    @ObservedObject var theme: ChromeTheme
    let actions: BrowserPanelActions
    let delete: () -> Void
    @State private var icon: NSImage?
    @State private var hovering = false

    var body: some View {
        HStack(spacing: ChromeSpace.small) {
            Group {
                if let icon {
                    Image(nsImage: icon).resizable()
                } else {
                    Image(systemName: "globe").foregroundStyle(theme.text2)
                }
            }
            .frame(width: 14, height: 14)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: entry.title.isEmpty ? entry.bare : entry.title)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                Text(verbatim: entry.bare)
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(theme.text3)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer(minLength: 0)
            Text(verbatim: entry.lastVisit.formatted(date: .omitted, time: .shortened))
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.text3)
        }
        .padding(.horizontal, ChromeSpace.wide)
        .padding(.vertical, ChromeSpace.tight)
        .background(RoundedRectangle(cornerRadius: ChromeRadius.control).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, ChromeSpace.tight))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { open(nil, other: BrowserPanelHints.optionHeld) }
        .contextMenu {
            Button("Open Full Size") { open(.full) }
            Button("Open Beside") { open(.beside) }
            Divider()
            Button("Copy Address") {
                let board = NSPasteboard.general
                board.clearContents()
                board.setString(entry.url, forType: .string)
            }
            Divider()
            Button("Delete from History", action: delete)
            if !entry.host.isEmpty {
                Button("Delete All from \(entry.host)" as String) { actions.deleteHistorySite(entry.host, entry.profile) }
            }
        }
        .help(entry.url)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "\(entry.title), \(entry.bare)"))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default) { open(nil) }
        .accessibilityIdentifier("browser.history.row")
        .onAppear { if !entry.host.isEmpty { BrowserFavicons.image(host: entry.host) { icon = $0 } } }
    }

    private func open(_ size: BrowserOpening.Size?, other: Bool = false) {
        guard let url = URL(string: entry.url) else { return }
        actions.openHistory(url, entry.profile, size, other)
    }
}
