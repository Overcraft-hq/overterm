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

/// Where the pages' tabs go (browser UX, stage 4): in the toolbar's one row
/// beside the address, folded into an `N ▾` menu when the browser is
/// narrow, or a row of their own under it. Pure.
package enum BrowserTabRow {
    /// `browser.tabRow`.
    package enum Row: String, CaseIterable, Sendable {
        /// One row: the address, then the pages, then the menus.
        case compact
        /// The pages in a row of their own under the toolbar.
        case separate

        package var label: String { self == .compact ? "In the toolbar's row, beside the address" : "In a row of their own, under the toolbar" }
    }

    /// `browser.tabFold`: when the pages fold into `N ▾`.
    package enum Fold: String, CaseIterable, Sendable {
        /// Below `foldWidth` points.
        case auto
        case always
        case never

        package var label: String {
            switch self {
            case .auto: "When the browser is narrow"
            case .always: "Always"
            case .never: "Never"
            }
        }
    }

    /// How the pages are laid out now.
    package enum Layout: Equatable, Sendable {
        /// The strip under the toolbar.
        case separate
        /// The strip in the toolbar's row, after the address.
        case inline
        /// One `N ▾` button in the toolbar's row.
        case folded
        /// None: the rail's vertical tabs have them (`BrowserTabLayout`).
        case hidden
    }

    /// Narrower than this, `auto` folds the pages: pills under it leave
    /// the address and the titles too short to read.
    package static let foldWidth: Double = 600

    /// What the row leaves the pages beside the address (42% of it) and
    /// the buttons: ‹ ›, then ✦ ⋯ ⤢ × and a tool or two.
    package static func roomForPages(width: Double) -> Double { width * 0.58 - 230 }

    /// What `pages` tabs need at least: each 90 pt (a pinned one less), the
    /// strip's margins and +.
    package static func pagesNeed(_ pages: Int) -> Double { Double(max(pages, 1)) * 92 + 40 }

    /// How the pages are laid out: folded, beside the address only where
    /// they fit — else `auto` folds them and `never` gives them their row.
    package static func layout(_ row: Row, fold: Fold, width: Double, pages: Int = 1) -> Layout {
        if row == .separate { return fold == .always ? .folded : .separate }
        let fits = roomForPages(width: width) >= pagesNeed(pages)
        switch fold {
        case .always: return .folded
        case .never: return fits ? .inline : .separate
        case .auto: return width < foldWidth || !fits ? .folded : .inline
        }
    }

    /// The layout with `browser.tabLayout` over it: the row's pages
    /// as set, none, or folded (`BrowserTabLayout.rowPages`).
    package static func layout(_ set: Layout, pages: BrowserTabLayout.RowPages) -> Layout {
        switch pages {
        case .asSet: set
        case .none: .hidden
        case .folded: .folded
        }
    }

    /// The fold button's words: the pages counted.
    package static func foldTitle(pages: Int) -> String { "\(pages) ▾" }
}
