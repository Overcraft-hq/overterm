import AppKit
import SwiftUI

/// The rail's Browser panel (`SidebarPanel.browser`, browser Stage 4; the
/// browser UX's servers first): New Page and a ⋯ menu (Browser Opens ▸ Full
/// Size / Beside the Terminal, New Private Page, Browser Settings…) in its header, an address field suggesting saved and
/// recently visited addresses, then the tab's servers and the simulator,
/// this tab's pages, the window's, the checkout's other tabs', the saved
/// addresses and — folded — the pages closed lately. An empty section is
/// left out. Drawn only while the panel shows; its rows are `BrowserPanelModel`'s.
struct BrowserPanelView: View {
    @ObservedObject var model: BrowserPanelModel
    @ObservedObject var addresses: BrowserAddressStore
    @ObservedObject var theme: ChromeTheme
    let group: TabGroup?
    let actions: BrowserPanelActions
    @ObservedObject var profileState = BrowserProfileState.shared
    @ObservedObject var settings = Settings.shared
    @State private var typed = ""
    @FocusState private var addressFocused: Bool
    /// The folded sections the person opened (Recently Closed starts folded).
    @State private var unfolded: Set<BrowserPanel.SectionID> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(title: "Browser", group: group, theme: theme) {
                let profiles = settings.browserProfiles
                if BrowserProfiles.showsProfiles(profiles) {
                    BrowserProfileMenu(profiles: profiles, state: profileState, theme: theme, choose: actions.chooseProfile)
                }
                PanelHeaderButton(
                    symbol: model.showingHistory ? "clock.fill" : "clock", help: KeyHints.help("History", command: "browser.history"),
                    action: { model.showingHistory.toggle() }, theme: theme
                )
                .accessibilityIdentifier("browser.panel.history")
                PanelHeaderButton(symbol: "plus", help: BrowserPanelHints.other("New Page"), action: { actions.newPage(BrowserPanelHints.optionHeld) }, theme: theme)
                Menu {
                    // A pair, ticked: where pages open (`browser.opensIn`), and the browser showing with it.
                    Section("Browser Opens") {
                        let opens = BrowserOpening.Size(settings.browserOpensIn)
                        ForEach(BrowserOpening.Size.allCases, id: \.self) { size in
                            Toggle(size.choiceTitle, isOn: Binding(get: { opens == size }, set: { _ in actions.chooseSize(size) }))
                                .accessibilityIdentifier(size == .full ? "browser.panel.showFull" : "browser.panel.showBeside")
                        }
                    }
                    Divider()
                    Button("New Private Page", action: actions.newPrivatePage)
                    Divider()
                    Button("Browser Settings…", action: actions.openSettings)
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: ChromeMetrics.text(11)))
                        .frame(width: 22, height: 22)
                        .contentShape(Rectangle())
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .foregroundStyle(theme.text2)
                .help("More")
                .accessibilityIdentifier("browser.panel.more")
            }
            if model.showingHistory {
                BrowserHistoryView(history: .shared, profiles: profileState, theme: theme, actions: actions)
            } else {
                sectionsList
            }
        }
        .accessibilityIdentifier("browser.panel")
    }

    @ViewBuilder private var sectionsList: some View {
        VStack(alignment: .leading, spacing: 0) {
            addressField
            let suggestions =
                addressFocused ? addresses.book.suggestions(for: typed, profile: profileState.currentFilter ?? profileState.currentNewPageProfile) : []
            if !suggestions.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(suggestions) { entry in
                        Button {
                            typed = ""
                            actions.openTyped(entry.url, BrowserPanelHints.optionHeld)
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
                    if model.sections.isEmpty {
                        Text(verbatim: BrowserPanel.emptyLine)
                            .font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(theme.text3)
                            .padding(.horizontal, 12)
                            .padding(.top, ChromeSpace.regular)
                            .accessibilityIdentifier("browser.panel.empty")
                    }
                    ForEach(model.sections) { section in
                        let folded = section.id.startsFolded && !unfolded.contains(section.id)
                        if section.id.startsFolded {
                            Button {
                                if folded { unfolded.insert(section.id) } else { unfolded.remove(section.id) }
                            } label: {
                                HStack(spacing: 4) {
                                    Image(systemName: folded ? "chevron.right" : "chevron.down")
                                        .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                                    Text(verbatim: section.foldedTitle)
                                        .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                                        .textCase(.uppercase)
                                }
                                .foregroundStyle(theme.text3)
                                .padding(.horizontal, ChromeSpace.wide)
                                .padding(.top, ChromeSpace.regular)
                                .padding(.bottom, ChromeSpace.hair)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("browser.panel.fold.\(section.id.rawValue)")
                        } else {
                            Text(verbatim: section.title)
                                .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                                .textCase(.uppercase)
                                .foregroundStyle(theme.text3)
                                .padding(.horizontal, 12)
                                .padding(.top, 10)
                                .padding(.bottom, 2)
                                .accessibilityAddTraits(.isHeader)
                        }
                        if !folded, section.id == .tabs {
                            BrowserVerticalTabsView(
                                rows: section.rows, model: model, theme: theme, actions: actions,
                                profiles: BrowserProfiles.showsProfiles(settings.browserProfiles) ? settings.browserProfiles : [])
                        } else if !folded {
                            ForEach(section.rows) { row in
                                BrowserPanelRowView(
                                    row: row, section: section.id, theme: theme, actions: actions,
                                    profiles: BrowserProfiles.showsProfiles(settings.browserProfiles) ? settings.browserProfiles : [])
                            }
                        }
                    }
                }
                .padding(.bottom, 6)
            }
        }
    }

    private var addressField: some View {
        TextField("Address, server or search", text: $typed)
            .textFieldStyle(.roundedBorder)
            .font(.system(size: ChromeMetrics.text(12)))
            .focused($addressFocused)
            .onSubmit {
                let text = typed
                typed = ""
                actions.openTyped(text, BrowserPanelHints.optionHeld)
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
    /// The profiles, when there are two or more: its menu's Open in <profile>.
    var profiles: [BrowserProfile] = []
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
                Image(systemName: "bookmark.fill").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .background(RoundedRectangle(cornerRadius: 5).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { actions.open(row, BrowserPanelHints.optionHeld) }
        .contextMenu { menu }
        .help(BrowserPanelHints.rowHelp(row))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.spoken))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default) { actions.open(row, false) }
        .accessibilityIdentifier("browser.panel.\(section.rawValue).\(row.id)")
    }

    @ViewBuilder private var menu: some View {
        Button("Open") { actions.open(row, false) }
        if row.opensInEitherSize {
            ForEach(BrowserOpening.Size.allCases, id: \.self) { size in
                Button(size.openTitle) { actions.openIn(row, size) }
            }
        }
        if let url = row.url {
            if row.opensInEitherSize, !row.isPrivate {
                ForEach(profiles.filter { $0.id != row.profile }) { profile in
                    Button("Open in \(profile.name)" as String) { actions.openInProfile(row, profile.id) }
                }
            }
            if BrowserOpenIn.canOpen(url) {
                Button("Open in Safari") { actions.openInSafari(url) }
            }
            if !row.isPrivate {
                Divider()
                if row.isPinned {
                    Button("Remove from Saved") { actions.unpin(url, row.profile) }
                } else {
                    Button("Save Address") { actions.pin(url, row.title, row.profile) }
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

/// The header's profile menu, shown with two or more profiles: the
/// profile's dot and name; picking one sets where new pages open and lists
/// its own, All Profiles lists everyone's.
private struct BrowserProfileMenu: View {
    let profiles: [BrowserProfile]
    @ObservedObject var state: BrowserProfileState
    @ObservedObject var theme: ChromeTheme
    let choose: (String?) -> Void

    var body: some View {
        let current = BrowserProfiles.profile(state.currentNewPageProfile, in: profiles)
        Menu {
            ForEach(profiles) { profile in
                Toggle(
                    isOn: Binding(get: { state.currentFilter == profile.id }, set: { _ in choose(profile.id) })
                ) { Text(verbatim: profile.name) }
            }
            Divider()
            Toggle("All Profiles", isOn: Binding(get: { state.currentFilter == nil }, set: { _ in choose(nil) }))
        } label: {
            HStack(spacing: 4) {
                Circle().fill(Color(.sRGB, red: current.color.rgb.0, green: current.color.rgb.1, blue: current.color.rgb.2)).frame(width: 8, height: 8)
                Text(verbatim: state.currentFilter == nil ? "All" : current.name)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .lineLimit(1)
            }
            .frame(height: 22)
            .contentShape(Rectangle())
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .foregroundStyle(theme.text2)
        .help("Profile: where new pages open, and whose pages and addresses are listed")
        .accessibilityIdentifier("browser.panel.profile")
    }
}

/// What the panel's rows and buttons say of ⌥ (browser UX): the other size.
@MainActor
enum BrowserPanelHints {
    /// ⌥ held as the press lands.
    static var optionHeld: Bool { NSEvent.modifierFlags.contains(.option) }

    /// "New Page — ⌥-click: the other size".
    static func other(_ title: String) -> String { "\(title)\n\(KeyHints.click(option: true)): \(otherSize)" }

    /// A row's tooltip: its address, and what ⌥-click does.
    static func rowHelp(_ row: BrowserPanel.Row) -> String {
        let place = row.url?.absoluteString ?? row.title
        guard row.opensInEitherSize else { return place }
        return "\(place)\n\(KeyHints.click(option: true)): \(otherSize)"
    }

    /// The size ⌥ opens now, in words.
    private static var otherSize: String {
        Settings.shared.browserOpenSize(for: .panel, fullOpen: false, other: true) == .full ? "open full size" : "open beside the terminal"
    }
}
