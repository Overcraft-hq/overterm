import Foundation

/// The rail's Browser panel, pure (browser Stage 4; docs/design/browser/
/// analysis.md, 4.3): everything this window can show in a browser, as
/// sections of rows, from facts the window already holds — its own pages,
/// its tabs' pages, the selected tab's servers, the simulator, the address
/// book. Nothing here reads anything.
package enum BrowserPanel {
    /// Where a server or a pinned address opens (`browser.opensIn`).
    package enum OpensIn: String, Sendable {
        /// The selected tab's column, beside the terminal (the default).
        case column
        /// The window's Browser Page.
        case page
    }

    /// The sections, in the panel's order (browser UX): the tab's servers
    /// first — the reason to have a browser built for development —, then
    /// the pages open, the saved addresses, and those closed lately, folded.
    /// The raw values stay as they were: the scenarios and identifiers read them.
    package enum SectionID: String, CaseIterable, Sendable {
        case tabs, servers, thisTab, browserPage, otherTabs, pinned, recentlyClosed

        package var title: String {
            switch self {
            case .tabs: "Tabs"
            case .browserPage: "Window"
            case .thisTab: "This Tab"
            case .otherTabs: "Other Tabs of This Checkout"
            case .servers: "Servers"
            case .pinned: "Saved"
            case .recentlyClosed: "Recently Closed"
            }
        }

        /// Shown folded until opened: what was closed lately is rarely wanted.
        package var startsFolded: Bool { self == .recentlyClosed }
    }

    /// The one line a panel with nothing in any section says.
    package static let emptyLine = "Start a dev server in a tab, or type an address."

    /// What a row opens.
    package enum Target: Equatable, Sendable {
        /// The window's page at `index`: the Browser Page on it.
        case windowPage(index: Int)
        /// A tab's page at `index`: that tab, its column on it.
        case tabPage(tab: UUID, index: Int)
        /// An address: as `browser.opensIn` says.
        case address(URL)
        /// The column on the simulator.
        case simulator
        /// A page closed lately: where it was.
        case closed(BrowserAddressBook.Closed)
    }

    package struct Row: Identifiable, Equatable, Sendable {
        package var id: String
        package var title: String
        package var subtitle: String
        package var symbol: String
        package var target: Target
        /// The address it shows or opens, for Pin, Open in the Browser Page and Safari.
        package var url: URL?
        package var isPrivate = false
        /// The page showing in its place.
        package var isShowing = false
        package var isPinned = false
        /// Its page's problems since its tab was last looked at (BROW-N3): the count on the row.
        package var problems = 0
        /// The profile its page or address is — and opens — in.
        package var profile = BrowserProfile.defaultID
        /// A vertical tab's (`SectionID.tabs`): its page pinned as a tab —
        /// not `isPinned`, a saved address.
        package var isTabPinned = false
        /// Locked (🔒): no agent can see it; else ✦.
        package var isLocked = false
        /// Suspended: shown dimmed.
        package var isSuspended = false
        /// Its page's host, for its favicon.
        package var host: String { url?.host?.lowercased() ?? "" }

        /// A page or an address, which either size can show: its menu's
        /// Open Full Size and Open Beside, ⌥-click the other.
        package var opensInEitherSize: Bool {
            switch target {
            case .tabPage, .address, .closed: true
            case .windowPage, .simulator: false
            }
        }

        /// What VoiceOver and the scenarios read.
        package var spoken: String {
            [
                title, subtitle, isPrivate ? "private" : nil, isTabPinned ? "pinned" : nil, isSuspended ? "suspended" : nil,
                isShowing ? "showing" : nil, BrowserPanel.problemsText(problems),
            ].compactMap { $0 }
                .filter { !$0.isEmpty }.joined(separator: ", ")
        }
    }

    package struct Section: Identifiable, Equatable, Sendable {
        package var id: SectionID
        package var rows: [Row]
        /// What follows the title: Servers' checkout.
        package var detail: String? = nil
        package var title: String { detail.map { "\(id.title) · \($0)" } ?? id.title }
        /// The header as a folded section says it: its rows counted.
        package var foldedTitle: String { "\(title) (\(rows.count))" }
    }

    /// A count of problems in words; nil for none.
    package static func problemsText(_ count: Int) -> String? {
        count > 0 ? (count == 1 ? "1 page problem" : "\(count) page problems") : nil
    }

    /// One page as its workspace holds it.
    package struct Page: Equatable, Sendable {
        package var title: String
        package var url: URL?
        package var isPrivate: Bool
        /// Uncaught errors and failed requests since its tab was last looked at.
        package var problems: Int
        /// Locked (browser UX): no agent can see it (🔒).
        package var isLocked: Bool
        /// Its browser profile.
        package var profile: String
        /// Pinned as a tab: first, and listed first among the vertical tabs.
        package var isTabPinned: Bool
        /// Suspended (its web view let go).
        package var isSuspended: Bool

        package init(
            title: String, url: URL?, isPrivate: Bool = false, problems: Int = 0, isLocked: Bool = false, profile: String = BrowserProfile.defaultID,
            isTabPinned: Bool = false, isSuspended: Bool = false
        ) {
            self.title = title
            self.url = url
            self.isPrivate = isPrivate
            self.problems = problems
            self.isLocked = isLocked
            self.profile = profile
            self.isTabPinned = isTabPinned
            self.isSuspended = isSuspended
        }
    }

    /// A tab's browser: its pages (made, or waiting from the session) and which shows.
    package struct TabPages: Equatable, Sendable {
        package var id: UUID
        package var title: String
        package var pages: [Page]
        package var active: Int

        package init(id: UUID, title: String, pages: [Page], active: Int) {
            self.id = id
            self.title = title
            self.pages = pages
            self.active = active
        }
    }

    /// One of the selected tab's servers: a port it listens on, a
    /// container's published one, a Kubernetes forward.
    package struct Server: Equatable, Sendable {
        package var url: URL
        package var endpoint: String
        package var detail: String
        package var kind: Kind
        /// What runs it: the process's name, a container's service, a
        /// forward's target (`BrowserServers.name`).
        package var process: String
        package var port: Int
        /// A container's name, for a container's.
        package var container: String?

        package enum Kind: Sendable { case process, container, forward }

        package init(url: URL, endpoint: String, detail: String, kind: Kind) {
            self.init(url: url, endpoint: endpoint, process: detail, port: url.port ?? 0, kind: kind)
            self.detail = detail
        }

        package init(url: URL, endpoint: String, process: String, port: Int, kind: Kind, container: String? = nil) {
            self.url = url
            self.endpoint = endpoint
            self.process = process
            self.port = port
            self.kind = kind
            self.container = container
            detail = container.map { "\(process) — \($0)" } ?? process
        }

        /// Named as the panel says it.
        package var named: BrowserServers.Named {
            BrowserServers.name(process: process, endpoint: endpoint, port: port, container: kind == .container ? (container ?? "") : nil, isForward: kind == .forward)
        }

        /// The agents' own listeners: left out unless asked for.
        package var isAgents: Bool { kind == .process && BrowserServers.isAgentListener(process: process) }
    }

    package struct Inputs: Equatable, Sendable {
        package var windowPages: [Page] = []
        package var windowActive = 0
        package var thisTab: TabPages?
        package var otherTabs: [TabPages] = []
        package var servers: [Server] = []
        /// The simulator's row: switched on, and the device it knows of (nil before any is read).
        package var simulator: SimulatorFact?
        package var book = BrowserAddressBook()
        /// The selected tab's checkout, named in Servers' header.
        package var checkout: String?
        /// `browser.serversShowAgents`: the agents' own listeners listed too.
        package var showAgentServers = false
        /// The profile whose pages and addresses are listed; nil, every one's.
        package var profileFilter: String?
        /// The profile new pages open in: a server's row saves into it.
        package var newPageProfile = BrowserProfile.defaultID
        /// The full size shows and `browser.tabLayout` asks for the sidebar:
        /// this tab's pages are the vertical tabs, first, every profile's,
        /// in the row's order (`BrowserTabLayout`).
        package var verticalTabs = false

        package struct SimulatorFact: Equatable, Sendable {
            package var device: String?
            package var booted: Bool

            package init(device: String?, booted: Bool) {
                self.device = device
                self.booted = booted
            }
        }

        package init() {}
    }

    /// Every section with rows, in the panel's order: an empty one is left
    /// out, and a panel with none says `emptyLine`.
    package static func sections(_ inputs: Inputs) -> [Section] {
        let filter = inputs.profileFilter
        let book = inputs.book.filtered(filter)
        func pinned(_ url: URL?) -> Bool { book.isPinned(url) }
        func listed(_ page: Page) -> Bool { BrowserProfiles.matches(page.profile, filter: filter) }
        func pageRow(_ page: Page, id: String, target: Target, showing: Bool) -> Row {
            Row(
                id: id, title: page.title.isEmpty ? (page.url.map(display) ?? "New Page") : page.title,
                subtitle: page.url.map(display) ?? "", symbol: page.isPrivate ? privateSymbol : page.isLocked ? lockedSymbol : "globe", target: target,
                url: page.url,
                isPrivate: page.isPrivate, isShowing: showing, isPinned: !page.isPrivate && pinned(page.url), problems: page.problems,
                profile: page.profile, isTabPinned: page.isTabPinned, isLocked: page.isLocked, isSuspended: page.isSuspended)
        }
        var sections: [Section] = []

        let thisTab = inputs.thisTab
        if inputs.verticalTabs, let thisTab {
            sections.append(Section(id: .tabs, rows: verticalTabs(thisTab, row: pageRow)))
        }

        var servers: [Row] = []
        var seen: Set<String> = []
        for server in inputs.servers where inputs.showAgentServers || !server.isAgents {
            guard seen.insert(server.url.absoluteString).inserted else { continue }
            let named = server.named
            servers.append(
                Row(
                    id: "server.\(server.url.absoluteString)", title: named.name,
                    subtitle: [named.place, named.via].filter { !$0.isEmpty }.joined(separator: "  ·  "),
                    symbol: server.kind == .container ? "shippingbox" : server.kind == .forward ? "helm" : "network",
                    target: .address(server.url), url: server.url, isPinned: pinned(server.url), profile: inputs.newPageProfile))
        }
        if let simulator = inputs.simulator {
            let state = simulator.device.map { "\($0)\(simulator.booted ? "" : " — not running")" } ?? "The iOS simulator, in the column"
            servers.append(Row(id: "simulator", title: "Simulator", subtitle: state, symbol: "iphone", target: .simulator))
        }
        sections.append(Section(id: .servers, rows: servers, detail: inputs.checkout.flatMap { $0.isEmpty ? nil : $0 }))

        sections.append(
            Section(
                id: .thisTab,
                rows: inputs.verticalTabs
                    ? []
                    : (thisTab?.pages ?? []).enumerated().filter { listed($0.element) }.map { index, page in
                        pageRow(page, id: "tab.\(index)", target: .tabPage(tab: thisTab!.id, index: index), showing: index == thisTab!.active)
                    }))

        sections.append(
            Section(
                id: .browserPage,
                rows: inputs.windowPages.enumerated().filter { listed($0.element) }.map { index, page in
                    pageRow(page, id: "page.\(index)", target: .windowPage(index: index), showing: index == inputs.windowActive)
                }))

        var others: [Row] = []
        for tab in inputs.otherTabs where tab.id != thisTab?.id {
            for (index, page) in tab.pages.enumerated() where listed(page) {
                var row = pageRow(page, id: "other.\(tab.id.uuidString).\(index)", target: .tabPage(tab: tab.id, index: index), showing: false)
                row.subtitle = [tab.title, row.subtitle].filter { !$0.isEmpty }.joined(separator: " — ")
                others.append(row)
            }
        }
        sections.append(Section(id: .otherTabs, rows: others))

        sections.append(
            Section(
                id: .pinned,
                rows: book.pinned.compactMap { entry in
                    guard let url = URL(string: entry.url) else { return nil }
                    return Row(
                        id: "pinned.\(entry.id)", title: entry.title.isEmpty ? display(url) : entry.title, subtitle: display(url),
                        symbol: savedSymbol, target: .address(url), url: url, isPinned: true, profile: entry.profile ?? BrowserProfile.defaultID)
                }))

        sections.append(
            Section(
                id: .recentlyClosed,
                rows: book.closed.compactMap { entry in
                    guard let url = URL(string: entry.url) else { return nil }
                    let place = entry.place == .browserPage ? "full size" : "beside the terminal"
                    return Row(
                        id: "closed.\(entry.id)", title: entry.title.isEmpty ? display(url) : entry.title, subtitle: "\(display(url)) — \(place)",
                        symbol: "clock.arrow.circlepath", target: .closed(entry), url: url, isPinned: pinned(url),
                        profile: entry.profile ?? BrowserProfile.defaultID)
                }))

        return sections.filter { !$0.rows.isEmpty }
    }

    /// A tab's pages as vertical tabs: every one, in its order — the
    /// pinned first, as the workspace keeps them —, its row's index its page's.
    package static func verticalTabs(_ tab: TabPages, row: (Page, String, Target, Bool) -> Row) -> [Row] {
        let order = BrowserPageOrder.settled(tab.pages.map(\.isTabPinned))
        return order.map { index in
            row(tab.pages[index], "vtab.\(index)", .tabPage(tab: tab.id, index: index), index == tab.active)
        }
    }

    /// A Private Page's mark: a mask, never a hand (which reads as "stop").
    package static let privateSymbol = "theatermasks"
    /// A locked page's mark: no agent can see it.
    package static let lockedSymbol = "lock.fill"
    /// A saved address's mark.
    package static let savedSymbol = "bookmark"

    /// An address as a row shows it: no scheme, no trailing slash alone.
    package static func display(_ url: URL) -> String {
        if url.isFileURL { return url.path }
        var text = BrowserAddressBook.bare(url.absoluteString)
        if text.hasSuffix("/"), text.dropLast().contains("/") == false { text.removeLast() }
        return text
    }
}
