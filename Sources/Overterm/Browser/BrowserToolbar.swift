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

/// Where the pages' tabs go (browser UX): Safari's compact tabs — the
/// pages fill the toolbar's row and the one showing *is* the address field,
/// its site's domain at rest —, the address with the pages beside it, or a
/// row of their own under the toolbar; folded into an `N ▾` menu when the
/// browser is narrow. Pure.
package enum BrowserTabRow {
    /// `browser.tabRow`. The stored values are kept: `compact` was the
    /// address with the pages beside it and is Safari's compact tabs now,
    /// that arrangement kept as `split`.
    package enum Row: String, CaseIterable, Sendable {
        /// One row, Safari's compact tabs: the pages fill it, the one showing is the address.
        case compact
        /// One row: the address, then the pages, then the menus.
        case split
        /// The pages in a row of their own under the toolbar.
        case separate

        package var label: String {
            switch self {
            case .compact: "Compact: the page showing is the address"
            case .split: "The address, then the pages beside it"
            case .separate: "In a row of their own, under the toolbar"
            }
        }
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
        /// Compact: the pages fill the row, the one showing the address.
        case compact
        /// Compact, the other pages folded into `N ▾`: the address alone in the row.
        case compactFolded
        /// No pages: the rail's vertical tabs have them (`browser.tabLayout`,
        /// `BrowserTabLayout`) — only the address, centred.
        case addressOnly

        /// Whether the address rests as its site's domain until clicked.
        package var restsAsDomain: Bool { self == .compact || self == .compactFolded }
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

    /// How the pages are laid out. `rowWidth` is what compact's tabs have
    /// between ‹ › and the buttons (it decides their fold); `width` the
    /// browser's, for the other two.
    package static func layout(
        _ row: Row, fold: Fold, width: Double, pages: Int = 1, active: Int = 0, pinned: [Bool] = [], rowWidth: Double? = nil
    ) -> Layout {
        switch row {
        case .compact:
            let plan = compact(width: rowWidth ?? width, pages: pages, active: active, pinned: pinned, fold: fold)
            return plan.folded ? .compactFolded : .compact
        case .separate:
            return fold == .always ? .folded : .separate
        case .split:
            let fits = roomForPages(width: width) >= pagesNeed(pages)
            switch fold {
            case .always: return .folded
            case .never: return fits ? .inline : .separate
            case .auto: return width < foldWidth || !fits ? .folded : .inline
            }
        }
    }

    // MARK: Compact (Safari's compact tabs)

    /// + at the row's end, and the gap between tabs.
    package static let plusWidth: Double = 26
    package static let tabGap: Double = 2
    /// The page showing at least: 120 pt of its domain, its ✦ / 🔒 and ↻.
    package static let activeMinimum: Double = 180
    /// A page not showing with its title; narrower, its mark alone.
    package static let titledMinimum: Double = 90
    package static let iconWidth: Double = 34
    /// The page showing's share against another's: a little more, as Safari gives it.
    package static let activeShare: Double = 1.3

    /// A page's tab in the compact row.
    package enum TabStyle: Equatable, Sendable {
        /// The page showing: the address field.
        case address
        /// Favicon, title, × on hover.
        case titled
        /// Its mark alone (a pinned page's always).
        case icon
        /// In `N ▾`, not in the row.
        case folded
    }

    package struct CompactPlan: Equatable, Sendable {
        /// Each page's width, in order (0 when folded).
        package var widths: [Double]
        package var styles: [TabStyle]
        /// The other pages in `N ▾`.
        package var folded: Bool
    }

    /// The compact row's tabs in `width` (between ‹ › and the buttons, +
    /// included): with one page it spans the row; with more they share it
    /// evenly, the page showing a little more — at least `activeMinimum` —,
    /// titled while each keeps `titledMinimum`, then their marks alone,
    /// then folded into `N ▾` (`fold`: `never` keeps the marks however
    /// narrow, `always` folds). A pinned page is always its mark.
    package static func compact(width: Double, pages: Int, active: Int, pinned: [Bool] = [], fold: Fold = .auto) -> CompactPlan {
        let count = max(pages, 1)
        let active = min(max(active, 0), count - 1)
        let isPinned = (0..<count).map { pinned.indices.contains($0) && pinned[$0] }
        let room = max(0, width - plusWidth - tabGap * Double(count - 1))
        func plan(active width: Double, other: Double, style: TabStyle) -> CompactPlan {
            CompactPlan(
                widths: (0..<count).map { $0 == active ? width : style == .folded ? 0 : isPinned[$0] ? iconWidth : other },
                styles: (0..<count).map { $0 == active ? .address : style == .folded ? .folded : isPinned[$0] ? .icon : style },
                folded: style == .folded)
        }
        let folded = plan(active: max(0, width - plusWidth), other: 0, style: .folded)
        if count == 1 { return plan(active: room, other: 0, style: .titled) }
        if fold == .always { return folded }
        let pinnedOthers = Double((0..<count).filter { $0 != active && isPinned[$0] }.count)
        let others = Double(count - 1) - pinnedOthers
        let free = room - pinnedOthers * iconWidth
        if others == 0 {
            if free >= activeMinimum || fold == .never { return plan(active: max(free, 0), other: 0, style: .titled) }
            return folded
        }
        var activeWidth = free / (others + activeShare) * activeShare
        var other = free / (others + activeShare)
        if activeWidth < activeMinimum {
            activeWidth = activeMinimum
            other = (free - activeWidth) / others
        }
        if other >= titledMinimum { return plan(active: activeWidth, other: other, style: .titled) }
        let besideIcons = free - others * iconWidth
        if besideIcons >= activeMinimum || fold == .never { return plan(active: max(besideIcons, 0), other: iconWidth, style: .icon) }
        return folded
    }

    // MARK: The domain at rest

    /// What the address shows at rest: the registrable domain — `github.com`
    /// for `https://gist.github.com/x` —, a local server's host and port,
    /// an IDN in its own letters, a file's name; nothing without an address.
    package static func domain(of url: URL?) -> String {
        guard let url else { return "" }
        if url.isFileURL { return url.lastPathComponent }
        guard let rawHost = url.host, !rawHost.isEmpty else { return url.absoluteString }
        let host = rawHost.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]."))
        let port = url.port.map { ":\($0)" } ?? ""
        let isIP = host.contains(":") || host.split(separator: ".").allSatisfy { !$0.isEmpty && $0.allSatisfy(\.isNumber) }
        let labels = host.split(separator: ".").map(String.init)
        if isIP || labels.count < 2 || host == "localhost" || host.hasSuffix(".localhost") || host.hasSuffix(".local") {
            return (host.contains(":") ? "[\(host)]" : host) + port
        }
        // The registrable part: the last two labels, three under a known two-part suffix.
        let lastTwo = labels.suffix(2).joined(separator: ".")
        let keep = labels.count >= 3 && twoPartSuffixes.contains(lastTwo) ? 3 : 2
        let registrable = labels.suffix(keep).map(unicode).joined(separator: ".")
        // A port says which server: kept, as for a local one.
        return registrable + port
    }

    /// The common suffixes of two labels (`co.uk`), so `bbc.co.uk` keeps its name.
    private static let twoPartSuffixes: Set<String> = [
        "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "co.jp", "ne.jp", "or.jp", "ac.jp", "com.au", "net.au", "org.au", "edu.au",
        "gov.au", "co.nz", "org.nz", "com.br", "com.tr", "gen.tr", "org.tr", "edu.tr", "gov.tr", "com.cn", "com.hk", "com.sg", "com.mx", "com.ar",
        "co.in", "co.za", "co.kr", "com.tw", "github.io", "gitlab.io", "pages.dev", "vercel.app", "netlify.app", "herokuapp.com", "azurewebsites.net",
        "cloudfront.net", "amazonaws.com", "appspot.com", "web.app", "firebaseapp.com",
    ]

    /// A label in its own letters: `xn--` Punycode decoded (RFC 3492); as it was if it isn't.
    package static func unicode(_ label: String) -> String {
        guard label.hasPrefix("xn--") else { return label }
        let input = Array(label.dropFirst(4).unicodeScalars)
        var output: [UnicodeScalar] = []
        var rest = input[...]
        if let dash = input.lastIndex(of: "-") {
            output = Array(input[..<dash])
            rest = input[(dash + 1)...]
        }
        let base = 36, tMin = 1, tMax = 26, skew = 38, damp = 700
        var n = 128, i = 0, bias = 72
        func digit(_ c: UnicodeScalar) -> Int? {
            switch c.value {
            case 48...57: Int(c.value) - 22
            case 65...90: Int(c.value) - 65
            case 97...122: Int(c.value) - 97
            default: nil
            }
        }
        func adapt(_ delta: Int, _ points: Int, _ first: Bool) -> Int {
            var delta = first ? delta / damp : delta / 2
            delta += delta / points
            var k = 0
            while delta > ((base - tMin) * tMax) / 2 {
                delta /= base - tMin
                k += base
            }
            return k + (base - tMin + 1) * delta / (delta + skew)
        }
        var index = rest.startIndex
        while index < rest.endIndex {
            let oldI = i
            var w = 1
            var k = base
            while true {
                guard index < rest.endIndex, let d = digit(rest[index]) else { return label }
                index += 1
                i += d * w
                let t = k <= bias ? tMin : k >= bias + tMax ? tMax : k - bias
                if d < t { break }
                w *= base - t
                k += base
                if i > 0x10FFFF || w > 0x10FFFF { return label }
            }
            bias = adapt(i - oldI, output.count + 1, oldI == 0)
            n += i / (output.count + 1)
            i %= output.count + 1
            guard let scalar = UnicodeScalar(n) else { return label }
            output.insert(scalar, at: i)
            i += 1
        }
        return String(String.UnicodeScalarView(output))
    }

    /// The layout with `browser.tabLayout` over it: the row's pages
    /// as set, none (the address alone, centred), or folded (`BrowserTabLayout.rowPages`).
    package static func layout(_ set: Layout, pages: BrowserTabLayout.RowPages) -> Layout {
        switch pages {
        case .asSet: set
        case .none: .addressOnly
        // Compact keeps its address, the other pages in `N ▾`.
        case .folded: set == .compact || set == .compactFolded ? .compactFolded : .folded
        }
    }

    /// The fold button's words: the pages counted.
    package static func foldTitle(pages: Int) -> String { "\(pages) ▾" }
}
