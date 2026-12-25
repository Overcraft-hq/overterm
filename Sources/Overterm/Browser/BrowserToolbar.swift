import Foundation

/// The browser's one row of chrome (browser UX, stage 2): which of its
/// actions show as buttons and which wait in its two menus — ✦▾ (what an
/// agent is handed) and ⋯ (Develop, Safari's menu). Every action is always
/// in its menu; a ticked one shows as a button too, in the person's order
/// (`browser.toolbarOrder`, each with its own switch, as the rail's
/// panels are). Pure.
package enum BrowserToolbar {
    /// The two menus at the row's end.
    package enum Menu: String, Sendable {
        /// ✦▾: Ask an Agent About This Page…, Pick an Element, Ask Why, Capture All Sizes.
        case agent
        /// ⋯: Web Inspector, Device Mode, Site Data, Open in Safari… — View ▸ Develop's.
        case develop
    }

    /// An action that may show as a button.
    package enum Action: String, CaseIterable, Sendable {
        case askAgent, pickElement, screenshot, inspector, deviceMode, siteData, openExternally, extensions

        package var title: String {
            switch self {
            case .askAgent: "Ask an Agent About This Page"
            case .pickElement: "Pick an Element for an Agent"
            case .screenshot: "Take a Screenshot"
            case .inspector: "Web Inspector"
            case .deviceMode: "Device Mode"
            case .siteData: "Site Data"
            case .openExternally: "Open in Your Browser"
            case .extensions: "Extensions' buttons"
            }
        }

        /// Its switch in settings.json: shown as a button too.
        package var toggleKey: String {
            "browser.toolbar" + rawValue.prefix(1).uppercased() + rawValue.dropFirst()
        }

        /// Shown as a button unless switched off: only the extensions'
        /// buttons — the rest wait in their menu, so the address has room.
        package var shownByDefault: Bool { self == .extensions }

        /// The menu it is always in.
        package var menu: Menu {
            switch self {
            case .askAgent, .pickElement: .agent
            case .screenshot, .inspector, .deviceMode, .siteData, .openExternally, .extensions: .develop
            }
        }
    }

    /// The buttons that show, in the person's order: `order` is the
    /// setting's list (unknown names passed over, ones it leaves out at the
    /// end, as `SettingKind.order` reads), `shown` an action's switch.
    package static func visible(order: [String], shown: (Action) -> Bool) -> [Action] {
        var ordered: [Action] = []
        for name in order {
            guard let action = Action(rawValue: name), !ordered.contains(action) else { continue }
            ordered.append(action)
        }
        ordered += Action.allCases.filter { !ordered.contains($0) }
        return ordered.filter(shown)
    }

    /// What one of the menus holds of the toolbar's actions, in the
    /// default order — always, whether or not they also show as buttons.
    package static func actions(in menu: Menu) -> [Action] { Action.allCases.filter { $0.menu == menu } }

    /// The actions that show only in a menu.
    package static func menuOnly(order: [String], shown: (Action) -> Bool) -> [Action] {
        let visible = Set(visible(order: order, shown: shown))
        return Action.allCases.filter { !visible.contains($0) }
    }
}
