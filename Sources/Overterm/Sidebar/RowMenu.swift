import AppKit
import SwiftUI

/// One entry of a sidebar row's menu, drawn by SwiftUI for the right click
/// and by AppKit for the keyboard's `m` (⇧F10 too) — the same list, never
/// two (docs/vocabulary.md, rule 16). Overgit's rows were first
/// (`OvergitMenuEntry`); Files, Sessions, Snippets and Terraform's roots
/// draw theirs the same way.
package indirect enum RowMenuEntry {
    case item(String, destructive: Bool = false, action: @MainActor () -> Void)
    case divider
    case submenu(String, [RowMenuEntry])
    /// Listed, greyed: it can't be done now.
    case unavailable(String)
    /// A submenu each side draws its own way, from the same source: Open
    /// With's apps, with their icons and the one in use ticked — read only
    /// as the menu is built.
    case drawn(String, swiftUI: @MainActor () -> AnyView, appKit: @MainActor () -> NSMenu)

    package var title: String? {
        switch self {
        case .item(let title, _, _), .submenu(let title, _), .unavailable(let title), .drawn(let title, _, _): title
        case .divider: nil
        }
    }

    /// The titles, depth first — what the tests read. A greyed one is
    /// "(title)"; a drawn submenu its title alone.
    package static func titles(_ entries: [RowMenuEntry]) -> [String] {
        entries.flatMap { entry -> [String] in
            switch entry {
            case .item(let title, _, _), .drawn(let title, _, _): [title]
            case .unavailable(let title): ["(\(title))"]
            case .divider: ["—"]
            case .submenu(let title, let children): [title] + titles(children).map { "\(title) ▸ \($0)" }
            }
        }
    }

    @MainActor package static func menu(_ entries: [RowMenuEntry]) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        for entry in entries {
            switch entry {
            case .item(let title, _, let action): menu.addItem(ClosureMenuItem(title) { MainActor.assumeIsolated { action() } })
            case .unavailable(let title):
                let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
                item.isEnabled = false
                menu.addItem(item)
            case .divider: menu.addItem(.separator())
            case .submenu(let title, let children):
                let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
                item.submenu = Self.menu(children)
                menu.addItem(item)
            case .drawn(let title, _, let appKit):
                let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
                item.submenu = appKit()
                menu.addItem(item)
            }
        }
        return menu
    }

    /// Every item, depth first, a submenu's named "Submenu ▸ Item" — a
    /// row's menu as VoiceOver's Actions rotor offers it (GIT-U15). A
    /// greyed one, and a drawn submenu, offer none.
    package static func actions(_ entries: [RowMenuEntry]) -> [(title: String, action: @MainActor () -> Void)] {
        entries.flatMap { entry -> [(title: String, action: @MainActor () -> Void)] in
            switch entry {
            case .item(let title, _, let action): [(title, action)]
            case .divider, .unavailable, .drawn: []
            case .submenu(let title, let children): actions(children).map { ("\(title) ▸ \($0.title)", $0.action) }
            }
        }
    }
}

extension View {
    /// A row's menu entries as its named accessibility actions.
    package func rowMenuActions(_ entries: [RowMenuEntry]) -> some View {
        // SwiftUI hands the actions to AppKit last first: built backwards,
        // the Actions rotor lists them in the menu's order.
        let items = Array(RowMenuEntry.actions(entries).reversed())
        return accessibilityActions {
            ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                Button(item.title as String, action: item.action)
            }
        }
    }
}

/// The entries as SwiftUI menu content.
package struct RowMenuEntries: View {
    package let entries: [RowMenuEntry]

    package init(_ entries: [RowMenuEntry]) { self.entries = entries }

    package var body: some View {
        ForEach(Array(entries.enumerated()), id: \.offset) { _, entry in
            switch entry {
            case .item(let title, let destructive, let action):
                Button(title, role: destructive ? .destructive : nil, action: action)
            case .unavailable(let title):
                Button(title) {}.disabled(true)
            case .divider:
                Divider()
            case .submenu(let title, let children):
                Menu(title) { RowMenuEntries(children) }
            case .drawn(let title, let swiftUI, _):
                Menu(title) { swiftUI() }
            }
        }
    }
}

/// Where a row's keyboard menu opens: the view behind the row the keyboard
/// stands on, kept by its panel (`RowMenuAnchor.Holder`).
package struct RowMenuAnchor: NSViewRepresentable {
    /// The view, weakly: gone with its row.
    @MainActor package final class Holder {
        package weak var view: NSView?
        package init() {}
    }

    package let holder: Holder

    package init(_ holder: Holder) { self.holder = holder }

    package func makeNSView(context: Context) -> NSView { NSView() }

    package func updateNSView(_ view: NSView, context: Context) { holder.view = view }
}
