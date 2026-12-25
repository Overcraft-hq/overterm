import SwiftUI

/// What the rail holds under the panels: the buttons that are about the
/// sidebar itself rather than about one panel of it.
///
/// A type rather than two buttons written into the view, so what sits at
/// the foot of the rail can be read (and checked) without drawing it.
package enum SidebarRailAction: String, CaseIterable, Identifiable {
    /// The Activity page (⌥⌘A): a page over the body like Settings, so its
    /// button sits beside the gear rather than among the panels — there is
    /// no Activity panel to switch the sidebar to.
    case activity
    /// The Settings tab, where VS Code keeps its gear.
    case settings
    /// Put the sidebar away — what the ✕ in the old icon bar did.
    case hide

    package var id: String { rawValue }

    package var symbol: String {
        switch self {
        case .activity: "cpu"
        case .settings: "gearshape"
        case .hide: "sidebar.leading"
        }
    }

    package var title: String {
        switch self {
        case .activity: "Activity"
        case .settings: "Settings"
        case .hide: "Hide Sidebar"
        }
    }

    /// The command that does the same thing: the tooltip says its key as
    /// it is bound now (DISC-U4).
    package var commandID: String {
        switch self {
        case .activity: "activity.page"
        case .settings: "app.settings"
        case .hide: "sidebar.toggle"
        }
    }

    @MainActor package func help(keys: Keybindings = .shared) -> String { KeyHints.help(title, command: commandID, keys: keys) }

    /// The buttons the rail draws: Activity's only while Settings has it on.
    @MainActor package static var shown: [SidebarRailAction] {
        allCases.filter { $0 != .activity || Settings.shared.activityEnabled }
    }
}

/// The sidebar's activity rail: the panels down its left edge, the way VS
/// Code's activity bar does it, and the sidebar's own buttons at the foot.
///
/// The icons were a row across the top before, which cost the panel a
/// band of its height and left the choice reading as part of whichever
/// panel was open. Down the side they are a fixture: the panel below the
/// header is all panel, and the foot is somewhere for the things that
/// belong to no panel to live.
package struct SidebarRail: View {
    /// Settings' "Rail icons" is Compact: smaller icons, a narrower rail.
    @MainActor package static var isCompact: Bool { Settings.shared.string("general.sidebarRail") == "compact" }

    /// The rail is a fixed width at every sidebar width: it is chrome, not
    /// content.
    @MainActor package static var width: CGFloat { isCompact ? 36 : 44 }
    /// What the panel beside the rail must keep — a file name is unreadable
    /// much under this.
    package static let minimumPanelWidth: CGFloat = 176
    /// So the sidebar column's minimum is the two of them, not the panel's
    /// alone: a rail taking its width out of the old minimum truncated
    /// every row.
    @MainActor package static var minimumSidebarWidth: CGFloat { width + minimumPanelWidth }

    @ObservedObject package var sidebar: SidebarModel
    @ObservedObject package var theme: ChromeTheme
    /// So the tooltips follow a rebound key.
    @ObservedObject var keybindings = Keybindings.shared
    /// The low-disk guard: a dot on Activity's button while it says so.
    @ObservedObject var space = DiskSpaceGuard.shared
    /// What a button at the foot does: the window's
    /// (`TerminalWindowController.performRailAction`).
    package let perform: (SidebarRailAction) -> Void

    package var body: some View {
        VStack(spacing: 2) {
            let shown = SidebarPanel.shown
            ForEach(shown) { item in
                // The panel put away by its icon is shown as no panel's:
                // nothing lit says it is there.
                let onScreen = sidebar.panel == item && !sidebar.panelHidden
                RailButton(
                    selected: onScreen, help: KeyHints.help(item.title, command: item.commandID, keys: keybindings), identifier: "sidebar.rail.\(item.rawValue)",
                    value: onScreen ? "shown" : "hidden", theme: theme
                ) {
                    sidebar.press(item)
                } label: {
                    item.icon(selected: onScreen, compact: Self.isCompact)
                }
                .contextMenu {
                    Button("Move Up") { SidebarPanel.move(item, by: -1) }.disabled(item == shown.first)
                    Button("Move Down") { SidebarPanel.move(item, by: 1) }.disabled(item == shown.last)
                    if let key = item.toggleKey {
                        Divider()
                        Button("Hide \(item.title)" as String) { Settings.shared.set(key, .bool(false), by: .sidebar) }
                    }
                    Divider()
                    Button("Customize Sidebar…") { perform(.settings) }
                }
            }
            Spacer(minLength: 8)
            ForEach(SidebarRailAction.shown) { action in
                let low = action == .activity ? space.warning : nil
                RailButton(
                    selected: false, help: [action.help(keys: keybindings), low].compactMap { $0 }.joined(separator: " — "), identifier: "sidebar.rail.\(action.rawValue)",
                    theme: theme
                ) {
                    perform(action)
                } label: {
                    Image(systemName: action.symbol).font(.system(size: Self.isCompact ? 12 : 14))
                        .overlay(alignment: .topTrailing) {
                            if low != nil {
                                Circle().fill(TabStatusStyle.signal).frame(width: 6, height: 6).offset(x: 4, y: -3)
                                    .accessibilityIdentifier("sidebar.rail.activity.lowDisk")
                            }
                        }
                }
            }
        }
        .padding(.vertical, 8)
        .frame(width: Self.width)
        .frame(maxHeight: .infinity)
        .background(theme.panelGround)
        .overlay(alignment: .trailing) { Rectangle().fill(theme.border).frame(width: 1) }
    }
}

/// One square in the rail: the glyph, what it does when it is the panel
/// showing, and the bar down its leading edge that says so.
private struct RailButton<Label: View>: View {
    let selected: Bool
    let help: String
    /// `sidebar.rail.<panel or action>`: what the scenarios read its tooltip by.
    let identifier: String
    /// A panel's: "shown" or "hidden", for VoiceOver; nil for the foot's.
    var value: String? = nil
    @ObservedObject var theme: ChromeTheme
    let action: () -> Void
    @ViewBuilder var label: Label
    @State private var hovering = false

    var body: some View {
        let side: CGFloat = SidebarRail.isCompact ? 26 : 32
        Button(action: action) {
            label
                .frame(width: side, height: side)
                .background(
                    RoundedRectangle(cornerRadius: 7)
                        .fill(selected ? theme.rowSel : (hovering ? theme.rowHover : .clear))
                )
                .overlay(alignment: .leading) {
                    // VS Code's mark for the open panel: a short bar on the
                    // edge of the rail, not a tint that a theme could lose.
                    // Two points in from the card's edge, which is also the
                    // rail's — sitting on it, the card's rounded corner cut
                    // the bar in half.
                    RoundedRectangle(cornerRadius: 1)
                        .fill(theme.accentText)
                        .frame(width: 2, height: side * 0.56)
                        .offset(x: -4)
                        .opacity(selected ? 1 : 0)
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(selected ? theme.text : theme.text2)
        .onHover { hovering = $0 }
        .help(help)
        .accessibilityIdentifier(identifier)
        .accessibilityValue(value ?? "")
    }
}
