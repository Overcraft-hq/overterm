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

    package enum SectionID: String, CaseIterable, Sendable {
        case browserPage, thisTab, otherTabs, servers, pinned, recentlyClosed

        package var title: String {
            switch self {
            case .browserPage: "Browser Page"
            case .thisTab: "This Tab"
            case .otherTabs: "Other Tabs of This Checkout"
            case .servers: "Servers"
            case .pinned: "Pinned"
            case .recentlyClosed: "Recently Closed"
            }
        }

        /// What an empty section says; nil hides it while empty.
        package var empty: String? {
            switch self {
            case .browserPage: "No pages on the Browser Page."
            case .thisTab: "No pages in this tab's browser."
            case .servers: "Nothing this tab serves."
            case .pinned: "Pin an address from a row's menu."
            case .otherTabs, .recentlyClosed: nil
            }
        }
    }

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

        /// What VoiceOver and the scenarios read.
        package var spoken: String {
            [title, subtitle, isPrivate ? "private" : nil, isShowing ? "showing" : nil, BrowserPanel.problemsText(problems)].compactMap { $0 }
                .filter { !$0.isEmpty }.joined(separator: ", ")
        }
    }

    package struct Section: Identifiable, Equatable, Sendable {
        package var id: SectionID
        package var rows: [Row]
        package var title: String { id.title }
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

        package init(title: String, url: URL?, isPrivate: Bool = false, problems: Int = 0) {
            self.title = title
            self.url = url
            self.isPrivate = isPrivate
            self.problems = problems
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

        package enum Kind: Sendable { case process, container, forward }

        package init(url: URL, endpoint: String, detail: String, kind: Kind) {
            self.url = url
            self.endpoint = endpoint
            self.detail = detail
            self.kind = kind
        }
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

    /// Every section, in the panel's order; a section with nothing to show
    /// is kept when it says so (`SectionID.empty`), else left out.
    package static func sections(_ inputs: Inputs) -> [Section] {
        let book = inputs.book
        func pinned(_ url: URL?) -> Bool { book.isPinned(url) }
        func pageRow(_ page: Page, id: String, target: Target, showing: Bool) -> Row {
            Row(
                id: id, title: page.title.isEmpty ? (page.url.map(display) ?? "New Page") : page.title,
                subtitle: page.url.map(display) ?? "", symbol: page.isPrivate ? "hand.raised" : "globe", target: target, url: page.url,
                isPrivate: page.isPrivate, isShowing: showing, isPinned: !page.isPrivate && pinned(page.url), problems: page.problems)
        }
        var sections: [Section] = []

        sections.append(
            Section(
                id: .browserPage,
                rows: inputs.windowPages.enumerated().map { index, page in
                    pageRow(page, id: "page.\(index)", target: .windowPage(index: index), showing: index == inputs.windowActive)
                }))

        let thisTab = inputs.thisTab
        sections.append(
            Section(
                id: .thisTab,
                rows: (thisTab?.pages ?? []).enumerated().map { index, page in
                    pageRow(page, id: "tab.\(index)", target: .tabPage(tab: thisTab!.id, index: index), showing: index == thisTab!.active)
                }))

        var others: [Row] = []
        for tab in inputs.otherTabs where tab.id != thisTab?.id {
            for (index, page) in tab.pages.enumerated() {
                var row = pageRow(page, id: "other.\(tab.id.uuidString).\(index)", target: .tabPage(tab: tab.id, index: index), showing: false)
                row.subtitle = [tab.title, row.subtitle].filter { !$0.isEmpty }.joined(separator: " — ")
                others.append(row)
            }
        }
        sections.append(Section(id: .otherTabs, rows: others))

        var servers: [Row] = []
        var seen: Set<String> = []
        for server in inputs.servers where seen.insert(server.url.absoluteString).inserted {
            servers.append(
                Row(
                    id: "server.\(server.url.absoluteString)", title: server.endpoint, subtitle: server.detail,
                    symbol: server.kind == .container ? "shippingbox" : server.kind == .forward ? "helm" : "network",
                    target: .address(server.url), url: server.url, isPinned: pinned(server.url)))
        }
        if let simulator = inputs.simulator {
            let state = simulator.device.map { "\($0)\(simulator.booted ? "" : " — not running")" } ?? "The iOS simulator, in the column"
            servers.append(Row(id: "simulator", title: "Simulator", subtitle: state, symbol: "iphone", target: .simulator))
        }
        sections.append(Section(id: .servers, rows: servers))

        sections.append(
            Section(
                id: .pinned,
                rows: book.pinned.compactMap { entry in
                    guard let url = URL(string: entry.url) else { return nil }
                    return Row(
                        id: "pinned.\(entry.url)", title: entry.title.isEmpty ? display(url) : entry.title, subtitle: display(url),
                        symbol: "pin", target: .address(url), url: url, isPinned: true)
                }))

        sections.append(
            Section(
                id: .recentlyClosed,
                rows: book.closed.compactMap { entry in
                    guard let url = URL(string: entry.url) else { return nil }
                    let place = entry.place == .browserPage ? "Browser Page" : "beside the terminal"
                    return Row(
                        id: "closed.\(entry.id)", title: entry.title.isEmpty ? display(url) : entry.title, subtitle: "\(display(url)) — \(place)",
                        symbol: "clock.arrow.circlepath", target: .closed(entry), url: url, isPinned: pinned(url))
                }))

        return sections.filter { !$0.rows.isEmpty || $0.id.empty != nil }
    }

    /// An address as a row shows it: no scheme, no trailing slash alone.
    package static func display(_ url: URL) -> String {
        if url.isFileURL { return url.path }
        var text = BrowserAddressBook.bare(url.absoluteString)
        if text.hasSuffix("/"), text.dropLast().contains("/") == false { text.removeLast() }
        return text
    }
}
