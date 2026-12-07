import Combine
import Foundation

/// What the browser keeps of the addresses a person used (browser Stage 4;
/// docs/design/browser/analysis.md, 4.3, 5.1): the ones they pinned, the
/// ones visited lately — what the rail panel's address field suggests —
/// and the pages closed lately, which its Recently Closed reopens where
/// they were. One file in the support folder (`AppEnvironment`), the app's
/// for every window. A Private Page is never in it, nor a page's
/// credentials: an address's user and password are dropped before it is kept.
package struct BrowserAddressBook: Codable, Equatable, Sendable {
    /// An address and what it was called when it was kept.
    package struct Entry: Codable, Equatable, Identifiable, Sendable {
        package var url: String
        package var title: String
        package var date: Date

        package init(url: String, title: String, date: Date) {
            self.url = url
            self.title = title
            self.date = date
        }

        package var id: String { url }
    }

    /// Where a closed page was, which is where it opens again.
    package enum Place: String, Codable, Equatable, Sendable {
        /// The window's Browser Page.
        case browserPage
        /// A terminal tab's browser, beside the terminal.
        case tab
    }

    /// A page closed lately.
    package struct Closed: Codable, Equatable, Identifiable, Sendable {
        package var url: String
        package var title: String
        package var place: Place
        package var date: Date

        package init(url: String, title: String, place: Place, date: Date) {
            self.url = url
            self.title = title
            self.place = place
            self.date = date
        }

        package var id: String { "\(place.rawValue) \(url)" }
    }

    /// Pinned, in the order pinned.
    package var pinned: [Entry] = []
    /// Visited, newest first.
    package var recent: [Entry] = []
    /// Closed, newest first.
    package var closed: [Closed] = []

    package static let recentLimit = 200
    package static let closedLimit = 20
    package static let pinnedLimit = 100

    package init(pinned: [Entry] = [], recent: [Entry] = [], closed: [Closed] = []) {
        self.pinned = pinned
        self.recent = recent
        self.closed = closed
    }

    /// The address as it is kept: the web's or a file's only, without a
    /// user or password; nil for anything else (`about:`, `data:`, `blob:`).
    package static func kept(_ url: URL?) -> String? {
        guard let url, let scheme = url.scheme?.lowercased(), ["http", "https", "file"].contains(scheme) else { return nil }
        guard var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        parts.user = nil
        parts.password = nil
        return parts.url?.absoluteString
    }

    /// A visit is the web's only: a file opened by hand isn't one to suggest.
    package static func visitable(_ url: URL?) -> String? {
        guard let scheme = url?.scheme?.lowercased(), ["http", "https"].contains(scheme) else { return nil }
        return kept(url)
    }

    package func isPinned(_ url: URL?) -> Bool {
        guard let address = Self.kept(url) else { return false }
        return pinned.contains { $0.url == address }
    }

    /// Pins `url`; already pinned, its title is brought up to date.
    @discardableResult
    package mutating func pin(_ url: URL, title: String, at date: Date = Date()) -> Bool {
        guard let address = Self.kept(url) else { return false }
        if let index = pinned.firstIndex(where: { $0.url == address }) {
            if !title.isEmpty { pinned[index].title = title }
            return true
        }
        guard pinned.count < Self.pinnedLimit else { return false }
        pinned.append(Entry(url: address, title: title, date: date))
        return true
    }

    package mutating func unpin(_ url: URL) {
        guard let address = Self.kept(url) else { return }
        pinned.removeAll { $0.url == address }
    }

    /// A page finished loading `url`: it goes to the front of the recent
    /// addresses, once.
    package mutating func visited(_ url: URL, title: String, at date: Date = Date()) {
        guard let address = Self.visitable(url) else { return }
        let earlier = recent.firstIndex { $0.url == address }.map { recent.remove(at: $0) }
        recent.insert(Entry(url: address, title: title.isEmpty ? (earlier?.title ?? "") : title, date: date), at: 0)
        if recent.count > Self.recentLimit { recent.removeLast(recent.count - Self.recentLimit) }
    }

    /// A page closed: first among the closed, once per place.
    package mutating func closed(_ url: URL, title: String, place: Place, at date: Date = Date()) {
        guard let address = Self.kept(url) else { return }
        closed.removeAll { $0.url == address && $0.place == place }
        closed.insert(Closed(url: address, title: title, place: place, date: date), at: 0)
        if closed.count > Self.closedLimit { closed.removeLast(closed.count - Self.closedLimit) }
    }

    /// Reopened: it leaves the list.
    package mutating func reopened(_ entry: Closed) {
        closed.removeAll { $0.id == entry.id }
    }

    /// What the address field offers for `typed`: pinned addresses first,
    /// then the recent ones, newest first — each whose address (without its
    /// scheme) or title holds what was typed, an address that starts with it
    /// before one that only holds it. Nothing for an empty field.
    package func suggestions(for typed: String, limit: Int = 8) -> [Entry] {
        let needle = typed.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty, limit > 0 else { return [] }
        var seen: Set<String> = []
        var starts: [Entry] = []
        var holds: [Entry] = []
        for entry in pinned + recent where !seen.contains(entry.url) {
            let bare = Self.bare(entry.url)
            if bare.hasPrefix(needle) || entry.url.lowercased().hasPrefix(needle) {
                starts.append(entry)
            } else if bare.contains(needle) || entry.title.lowercased().contains(needle) {
                holds.append(entry)
            } else {
                continue
            }
            seen.insert(entry.url)
        }
        return Array((starts + holds).prefix(limit))
    }

    /// An address without its scheme and `www.`, lowercased: what a person types.
    package static func bare(_ address: String) -> String {
        var text = address.lowercased()
        for scheme in ["https://", "http://", "file://"] where text.hasPrefix(scheme) {
            text.removeFirst(scheme.count)
            break
        }
        if text.hasPrefix("www.") { text.removeFirst(4) }
        return text
    }
}

/// The app's address book on disk: `AppEnvironment.browserAddressesFile`,
/// an isolated run's own. A visit is written a moment later (a page loads
/// often); a pin, an unpin and a close at once.
@MainActor
package final class BrowserAddressStore: ObservableObject {
    package static let shared = BrowserAddressStore(file: AppEnvironment.browserAddressesFile)

    @Published package private(set) var book: BrowserAddressBook
    package let file: URL
    private var pendingSave: DispatchWorkItem?

    package init(file: URL) {
        self.file = file
        book = Self.load(file) ?? BrowserAddressBook()
    }

    /// The file's book; nil when there is none or it can't be read.
    package static func load(_ file: URL) -> BrowserAddressBook? {
        guard let data = try? Data(contentsOf: file) else { return nil }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try? decoder.decode(BrowserAddressBook.self, from: data)
    }

    package func pin(_ url: URL, title: String) {
        guard book.pin(url, title: title) else { return }
        saveNow()
    }

    package func unpin(_ url: URL) {
        book.unpin(url)
        saveNow()
    }

    package func visited(_ url: URL, title: String) {
        guard BrowserAddressBook.visitable(url) != nil else { return }
        book.visited(url, title: title)
        saveSoon()
    }

    package func closed(_ url: URL, title: String, place: BrowserAddressBook.Place) {
        guard BrowserAddressBook.kept(url) != nil else { return }
        book.closed(url, title: title, place: place)
        saveNow()
    }

    package func reopened(_ entry: BrowserAddressBook.Closed) {
        book.reopened(entry)
        saveNow()
    }

    private func saveSoon() {
        pendingSave?.cancel()
        let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.saveNow() } }
        pendingSave = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: work)
    }

    /// Written now, readable by its owner only: it is where they have been.
    package func saveNow() {
        pendingSave?.cancel()
        pendingSave = nil
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(book) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard (try? data.write(to: file, options: .atomic)) != nil else { return }
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}
