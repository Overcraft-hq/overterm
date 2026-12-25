import AppKit
import SwiftUI

/// The rail's vertical tabs (daily driver, `browser.tabLayout`): the full
/// size's pages in the row's own order — the pinned first —, each with its
/// favicon, title, ✦ / 🔒 and profile dot; the one showing highlighted, ×
/// on hover, dragged to reorder (within its run), middle-click closes, the
/// right click the row's page-tab menu. The keyboard's ↑↓ ↩ ⌫ are the
/// window's (`browserPanelKey`), its row ringed here.
struct BrowserVerticalTabsView: View {
    let rows: [BrowserPanel.Row]
    @ObservedObject var model: BrowserPanelModel
    @ObservedObject var theme: ChromeTheme
    let actions: BrowserPanelActions
    /// The profiles, when there are two or more: each row's dot.
    var profiles: [BrowserProfile] = []
    @State private var dragging: String?

    var body: some View {
        ForEach(rows) { row in
            BrowserVerticalTabRow(
                row: row, keyed: model.tabKey == row.id, theme: theme, actions: actions,
                profile: profiles.isEmpty ? nil : BrowserProfiles.profile(row.profile, in: profiles)
            )
            .onDrag {
                dragging = row.id
                return NSItemProvider(object: row.id as NSString)
            }
            .onDrop(of: [.plainText], delegate: BrowserTabDrop(target: row, rows: rows, dragging: $dragging, move: actions.moveTab))
        }
    }
}

/// A vertical tab dropped on another: the dragged one takes its place.
private struct BrowserTabDrop: DropDelegate {
    let target: BrowserPanel.Row
    let rows: [BrowserPanel.Row]
    @Binding var dragging: String?
    let move: (BrowserPanel.Row, Int) -> Void

    func performDrop(info: DropInfo) -> Bool {
        defer { dragging = nil }
        guard let id = dragging, id != target.id, let moving = rows.first(where: { $0.id == id }), case .tabPage(_, let index) = target.target else {
            return false
        }
        move(moving, index)
        return true
    }

    func dropUpdated(info: DropInfo) -> DropProposal? { DropProposal(operation: .move) }
}

private struct BrowserVerticalTabRow: View {
    let row: BrowserPanel.Row
    let keyed: Bool
    @ObservedObject var theme: ChromeTheme
    let actions: BrowserPanelActions
    let profile: BrowserProfile?
    @State private var hovering = false
    @State private var icon: NSImage?

    var body: some View {
        HStack(spacing: 6) {
            favicon
            Text(verbatim: row.title)
                .font(.system(size: ChromeMetrics.text(12), weight: row.isShowing ? .semibold : .regular))
                .foregroundStyle(row.isSuspended ? theme.text3 : theme.text)
                .lineLimit(1)
                .truncationMode(.tail)
            Spacer(minLength: 0)
            if row.problems > 0 {
                Text(verbatim: "✕ \(row.problems)")
                    .font(.system(size: ChromeMetrics.text(10), weight: .medium))
                    .foregroundStyle(theme.orangeText)
            }
            if let profile {
                Circle().fill(Color(.sRGB, red: profile.color.rgb.0, green: profile.color.rgb.1, blue: profile.color.rgb.2)).frame(width: 7, height: 7)
                    .help(profile.name)
            }
            if !row.isPrivate {
                Button(action: { actions.toggleLock(row) }) {
                    Image(systemName: row.isLocked ? BrowserPanel.lockedSymbol : "sparkles")
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(row.isLocked ? theme.text2 : theme.text3)
                        .frame(width: 16, height: 16)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(row.isLocked ? "Locked: no agent can see it — click to let this tab's agents see it" : "This tab's agents can see it — click to lock it")
                .accessibilityIdentifier("browser.tabs.lock.\(row.id)")
            }
            if row.isTabPinned {
                Image(systemName: "pin.fill").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                    .accessibilityHidden(true)
            } else {
                Button(action: { actions.closeTab(row) }) {
                    Image(systemName: "xmark")
                        .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        .foregroundStyle(theme.text2)
                        .frame(width: 16, height: 16)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .opacity(hovering ? 1 : 0)
                .help("Close Tab")
                .accessibilityIdentifier("browser.tabs.close.\(row.id)")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, ChromeSpace.small)
        .background(
            RoundedRectangle(cornerRadius: ChromeRadius.control).fill(row.isShowing ? theme.selected : hovering ? theme.rowHover : .clear).padding(.horizontal, 4)
        )
        .overlay { if keyed { SidebarKeyRing(theme: theme) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { actions.open(row, false) }
        .overlay(BrowserTabMouseCatcher(menu: { actions.tabMenu(row) }, middle: { actions.closeTab(row) }))
        .help(row.url?.absoluteString ?? row.title)
        .task(id: row.host) { loadIcon() }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.spoken))
        .accessibilityAddTraits(row.isShowing ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default) { actions.open(row, false) }
        .accessibilityAction(named: Text("Close Tab")) { actions.closeTab(row) }
        .accessibilityIdentifier("browser.panel.tabs.\(row.id)")
    }

    @ViewBuilder private var favicon: some View {
        Group {
            if let icon, !row.isPrivate {
                Image(nsImage: icon).resizable().interpolation(.high)
            } else {
                Image(systemName: row.isPrivate ? BrowserPanel.privateSymbol : "globe")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(row.isPrivate ? theme.orangeText : theme.text2)
            }
        }
        .frame(width: 14, height: 14)
        .opacity(row.isSuspended ? 0.5 : 1)
    }

    private func loadIcon() {
        icon = nil
        guard !row.host.isEmpty, !row.isPrivate else { return }
        BrowserFavicons.image(host: row.host) { icon = $0 }
    }
}

/// An AppKit view over a vertical tab that takes only its right click
/// (the page-tab menu) and its middle click (close): every other press
/// passes to the row under it — the tap, the drag, the buttons.
private struct BrowserTabMouseCatcher: NSViewRepresentable {
    let menu: () -> NSMenu?
    let middle: () -> Void

    func makeNSView(context: Context) -> CatcherView { CatcherView() }

    func updateNSView(_ view: CatcherView, context: Context) {
        view.menuFor = menu
        view.middle = middle
    }

    final class CatcherView: NSView {
        var menuFor: (() -> NSMenu?)?
        var middle: (() -> Void)?

        override func hitTest(_ point: NSPoint) -> NSView? {
            guard let event = NSApp.currentEvent else { return nil }
            switch event.type {
            case .rightMouseDown, .rightMouseUp, .otherMouseDown, .otherMouseUp: return super.hitTest(point)
            case .leftMouseDown where event.modifierFlags.contains(.control): return super.hitTest(point)
            default: return nil
            }
        }

        override func menu(for event: NSEvent) -> NSMenu? { menuFor?() }

        override func mouseDown(with event: NSEvent) {
            // ⌃-click: the menu, as a right click.
            guard let menu = menuFor?() else { return }
            NSMenu.popUpContextMenu(menu, with: event, for: self)
        }

        override func otherMouseDown(with event: NSEvent) {}

        override func otherMouseUp(with event: NSEvent) {
            if event.buttonNumber == 2 { middle?() }
        }
    }
}
