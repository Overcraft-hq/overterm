import Foundation

/// Where a page opens when nothing said where (browser UX): full size — the
/// "Browser" tab in the window's strip — or beside the terminal, in the
/// right column. One setting decides, `browser.opensIn` (full size by
/// default); a link from a terminal may override it, `browser.linksOpenIn`.
/// The explicit commands never come here: ⇧⌘B is always beside, ⌥⌘L always
/// full size, ⤢ switches; a page an agent opens goes to its tab's browser
/// as it always did. Pure: the window asks it and does what it says.
package enum BrowserOpening {
    /// The browser's two sizes.
    package enum Size: String, Sendable, CaseIterable {
        case full, beside

        /// The other size: what ⌥ on a row opens.
        package var other: Size { self == .full ? .beside : .full }

        /// A row's menu item for this size.
        package var openTitle: String { self == .full ? "Open Full Size" : "Open Beside" }

        package init(_ opensIn: BrowserPanel.OpensIn) { self = opensIn == .page ? .full : .beside }
    }

    /// What opened the page.
    package enum Source: Sendable, CaseIterable {
        /// The rail's Browser panel: its field, +, a row.
        case panel
        /// ⌘K's address, port and server rows.
        case palette
        /// A link clicked in a terminal, Tab Info's or a pane header's port.
        case terminalLink
        /// A button of the new-page view.
        case newPageView
        /// The title bar's globe: the browser, where it opens.
        case globe
    }

    /// `browser.linksOpenIn`: a terminal's link where the browser opens
    /// (the default), or always one size. A value set before this choice
    /// existed — "beside" or "full" — is kept as it was.
    package enum LinksOpenIn: String, Sendable, CaseIterable {
        case same, beside, full

        package init(setting: String?) { self = setting.flatMap(LinksOpenIn.init(rawValue:)) ?? .same }
    }

    /// The size a page from `source` opens in. `fullOpen`: the full size is
    /// in the window's strip — a page from the panel, ⌘K or the new-page
    /// view then opens there, never also popping the column open. `other`:
    /// ⌥ held, the other size than this would say.
    package static func size(
        for source: Source, opensIn: BrowserPanel.OpensIn, linksOpenIn: LinksOpenIn = .same, fullOpen: Bool = false, other: Bool = false
    ) -> Size {
        var size = Size(opensIn)
        if source == .terminalLink {
            switch linksOpenIn {
            case .same: break
            case .beside: size = .beside
            case .full: size = .full
            }
        }
        switch source {
        case .panel, .palette, .newPageView: if fullOpen { size = .full }
        case .terminalLink, .globe: break
        }
        return other ? size.other : size
    }
}
