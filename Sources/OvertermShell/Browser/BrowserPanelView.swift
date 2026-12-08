import SwiftUI

/// The rail's Browser panel (`SidebarPanel.browser`, browser Stage 4): New
/// Page, New Private Page and an address field in its header — suggesting
/// pinned and recently visited addresses — then the window's pages, this
/// tab's, the checkout's other tabs', the tab's servers and the simulator,
/// the pinned addresses and the pages closed lately. Drawn only while the
/// panel shows; its rows are `BrowserPanelModel`'s.
struct BrowserPanelView: View {
    @ObservedObject var model: BrowserPanelModel
    @ObservedObject var addresses: BrowserAddressStore
    @ObservedObject var theme: ChromeTheme
    let group: TabGroup?
    let actions: BrowserPanelActions
    @State private var typed = ""
    @FocusState private var addressFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(title: "Browser", group: group, theme: theme) {
                PanelHeaderButton(symbol: "plus", help: "New Page", action: actions.newPage, theme: theme)
                PanelHeaderButton(symbol: "hand.raised", help: "New Private Page", action: actions.newPrivatePage, theme: theme)
            }
            addressField
            let suggestions = addressFocused ? addresses.book.suggestions(for: typed) : []
            if !suggestions.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(suggestions) { entry in
                        Button {
                            typed = ""
                            actions.openTyped(entry.url)
                        } label: {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(verbatim: entry.title.isEmpty ? entry.url : entry.title).lineLimit(1).foregroundStyle(theme.text)
                                Text(verbatim: entry.url).lineLimit(1).truncationMode(.middle).foregroundStyle(theme.text3)
                                    .font(.system(size: ChromeMetrics.text(10)))
                            }
                            .font(.system(size: ChromeMetrics.text(11)))
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 3)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("browser.panel.suggestion")
                    }
                }
                .padding(.bottom, 4)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(model.sections) { section in
                        Text(verbatim: section.title)
                            .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                            .textCase(.uppercase)
                            .foregroundStyle(theme.text3)
                            .padding(.horizontal, 12)
                            .padding(.top, 10)
                            .padding(.bottom, 2)
                            .accessibilityAddTraits(.isHeader)
                        if section.rows.isEmpty, let empty = section.id.empty {
                            Text(verbatim: empty)
                                .font(.system(size: ChromeMetrics.text(11)))
                                .foregroundStyle(theme.text3)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 2)
                        }
                        ForEach(section.rows) { row in
                            BrowserPanelRowView(row: row, section: section.id, theme: theme, actions: actions)
                        }
                    }
                }
                .padding(.bottom, 6)
            }
        }
        .accessibilityIdentifier("browser.panel")
    }

    private var addressField: some View {
        TextField("Address or search", text: $typed)
            .textFieldStyle(.roundedBorder)
            .font(.system(size: ChromeMetrics.text(12)))
            .focused($addressFocused)
            .onSubmit {
                let text = typed
                typed = ""
                actions.openTyped(text)
            }
            .padding(.horizontal, 10)
            .padding(.bottom, 4)
            .accessibilityIdentifier("browser.panel.address")
    }
}

/// One row: a press opens its place; its menu the rest.
private struct BrowserPanelRowView: View {
    let row: BrowserPanel.Row
    let section: BrowserPanel.SectionID
    @ObservedObject var theme: ChromeTheme
    let actions: BrowserPanelActions
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: row.symbol)
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(row.isPrivate ? theme.orangeText : theme.text2)
                .frame(width: 14)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: row.title)
                    .font(.system(size: ChromeMetrics.text(12), weight: row.isShowing ? .semibold : .regular))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if !row.subtitle.isEmpty {
                    Text(verbatim: row.subtitle)
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.text3)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            Spacer(minLength: 0)
            if row.problems > 0 {
                Text(verbatim: "✕ \(row.problems)")
                    .font(.system(size: ChromeMetrics.text(10), weight: .medium))
                    .foregroundStyle(theme.orangeText)
                    .help(BrowserPanel.problemsText(row.problems).map { "\($0) since you looked at its tab" } ?? "")
            }
            if row.isPinned, section != .pinned {
                Image(systemName: "pin.fill").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .background(RoundedRectangle(cornerRadius: 5).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { actions.open(row) }
        .contextMenu { menu }
        .help(row.url?.absoluteString ?? row.title)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.spoken))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default) { actions.open(row) }
        .accessibilityIdentifier("browser.panel.\(section.rawValue).\(row.id)")
    }

    @ViewBuilder private var menu: some View {
        Button("Open") { actions.open(row) }
        if let url = row.url {
            switch row.target {
            case .address, .closed:
                Button("Open in the Browser Page") { actions.openInBrowserPage(url) }
            default:
                EmptyView()
            }
            if BrowserOpenIn.canOpen(url) {
                Button("Open in Safari") { actions.openInSafari(url) }
            }
            if !row.isPrivate {
                Divider()
                if row.isPinned {
                    Button("Unpin") { actions.unpin(url) }
                } else {
                    Button("Pin") { actions.pin(url, row.title) }
                }
            }
        }
        switch row.target {
        case .windowPage, .tabPage:
            Divider()
            if let move = actions.moveTitle(row) {
                Button(move) { actions.move(row) }
            }
            Button("Close Page") { actions.close(row) }
        default:
            EmptyView()
        }
    }
}
