import Foundation

/// The new-page view (browser UX, stage 4): what a page with no address
/// shows, filled with this window's facts — the tab's servers, the saved
/// addresses, the pages closed lately — in the order and with the
/// sections Settings ▸ Browser says (`browser.startSections`). Pure.
package enum BrowserStartView {
    /// One of its sections.
    package enum SectionID: String, CaseIterable, Sendable {
        case servers, saved, recent

        package var title: String {
            switch self {
            case .servers: "This Checkout's Servers"
            case .saved: "Saved"
            case .recent: "Recently Closed"
            }
        }

        /// Its switch in settings.json.
        package var toggleKey: String {
            switch self {
            case .servers: "browser.startServers"
            case .saved: "browser.startSaved"
            case .recent: "browser.startRecent"
            }
        }
    }

    /// One button of a section.
    package struct Item: Equatable, Sendable {
        package var title: String
        package var subtitle: String
        package var url: URL
        /// A server's port (its button's identifier, `browserPort-<port>`).
        package var port: Int?
        /// A page closed lately: its entry, gone from the list once reopened.
        package var closed: BrowserAddressBook.Closed? = nil
    }

    package struct Section: Equatable, Sendable {
        package var id: SectionID
        package var items: [Item]
    }

    /// What the view is made from.
    package struct Inputs: Equatable, Sendable {
        package var servers: [BrowserPanel.Server] = []
        package var book = BrowserAddressBook()
        package var showAgentServers = false
        /// The sections in the person's order, unknown names passed over.
        package var order: [String] = SectionID.allCases.map(\.rawValue)
        /// The sections switched on.
        package var enabled: Set<SectionID> = Set(SectionID.allCases)

        package init() {}
    }

    /// How many a section offers at most.
    package static let limit = 6

    /// The sections with something to offer, in the person's order.
    package static func sections(_ inputs: Inputs) -> [Section] {
        var ordered: [SectionID] = []
        for name in inputs.order {
            guard let id = SectionID(rawValue: name), !ordered.contains(id) else { continue }
            ordered.append(id)
        }
        ordered += SectionID.allCases.filter { !ordered.contains($0) }
        return ordered.filter(inputs.enabled.contains).compactMap { id in
            let items = self.items(id, inputs)
            return items.isEmpty ? nil : Section(id: id, items: items)
        }
    }

    private static func items(_ id: SectionID, _ inputs: Inputs) -> [Item] {
        switch id {
        case .servers:
            var seen: Set<String> = []
            return inputs.servers.filter { inputs.showAgentServers || !$0.isAgents }.compactMap { server -> Item? in
                guard seen.insert(server.url.absoluteString).inserted else { return nil }
                let named = server.named
                return Item(title: "\(named.name) \(named.place)", subtitle: named.via, url: server.url, port: server.port)
            }
            .prefix(limit).map { $0 }
        case .saved:
            return inputs.book.pinned.compactMap { entry -> Item? in
                guard let url = URL(string: entry.url) else { return nil }
                return Item(title: entry.title.isEmpty ? BrowserPanel.display(url) : entry.title, subtitle: BrowserPanel.display(url), url: url, port: nil)
            }
            .prefix(limit).map { $0 }
        case .recent:
            return inputs.book.closed.compactMap { entry -> Item? in
                guard let url = URL(string: entry.url) else { return nil }
                return Item(
                    title: entry.title.isEmpty ? BrowserPanel.display(url) : entry.title, subtitle: BrowserPanel.display(url), url: url, port: nil, closed: entry)
            }
            .prefix(limit).map { $0 }
        }
    }

    /// A bare port typed into the address — `:51` — as one of the tab's
    /// servers: the one on exactly that port, else the only one whose port
    /// starts with it. Nil when it isn't a bare port or names none, or
    /// several; `BrowserLinks.url(fromTyped:)` then reads `:5173` as
    /// localhost's.
    package static func server(forTyped typed: String, ports: [Int]) -> Int? {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard text.hasPrefix(":") else { return nil }
        let digits = String(text.dropFirst())
        guard !digits.isEmpty, digits.allSatisfy(\.isNumber) else { return nil }
        let unique = Array(Set(ports)).sorted()
        if let exact = Int(digits), unique.contains(exact) { return exact }
        let starting = unique.filter { String($0).hasPrefix(digits) }
        return starting.count == 1 ? starting[0] : nil
    }

    /// Whether what was typed is a bare port: `:5173`.
    package static func isBarePort(_ typed: String) -> Bool {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard text.hasPrefix(":"), text.count > 1 else { return false }
        return text.dropFirst().allSatisfy(\.isNumber)
    }

    /// Whether ⌘K's query is plainly an address, so its first row opens it:
    /// a scheme's (`https://…`), localhost's, a bare port, an IPv4 address,
    /// or `www.` — never a word or a file name that merely has a dot.
    package static func looksLikeAddress(_ typed: String) -> Bool {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, !text.contains(" ") else { return false }
        if isBarePort(text) { return true }
        let lower = text.lowercased()
        if ["http://", "https://", "file://"].contains(where: lower.hasPrefix), lower.count > 8 { return true }
        if lower == "localhost" || lower.hasPrefix("localhost:") || lower.hasPrefix("localhost/") { return true }
        if lower.hasPrefix("www."), lower.count > 5 { return true }
        let host = lower.split(separator: "/", maxSplits: 1).first.map(String.init) ?? lower
        let address = host.split(separator: ":", maxSplits: 1).first.map(String.init) ?? host
        let octets = address.split(separator: ".", omittingEmptySubsequences: false)
        return octets.count == 4 && octets.allSatisfy { Int($0).map { (0...255).contains($0) } == true }
    }
}
