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
        /// Its browser profile; absent for Default's (and in older files).
        package var profile: String?

        package init(url: String, title: String, date: Date, profile: String? = nil) {
            self.url = url
            self.title = title
            self.date = date
            self.profile = BrowserAddressBook.stored(profile)
        }

        package var id: String { profile.map { "\($0) \(url)" } ?? url }
    }

    /// A profile as an entry keeps it: nil for Default's.
    package static func stored(_ profile: String?) -> String? { profile == BrowserProfile.defaultID ? nil : profile }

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
        /// Its browser profile: it reopens in it. Absent for Default's.
        package var profile: String?

        package init(url: String, title: String, place: Place, date: Date, profile: String? = nil) {
            self.url = url
            self.title = title
            self.place = place
            self.date = date
            self.profile = BrowserAddressBook.stored(profile)
        }

        package var id: String { "\(place.rawValue) \(profile ?? "") \(url)" }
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

    /// Pinned in `profile` (nil: any profile's).
    package func isPinned(_ url: URL?, profile: String? = nil) -> Bool {
        guard let address = Self.kept(url) else { return false }
        return pinned.contains { $0.url == address && (profile == nil || $0.profile == Self.stored(profile)) }
    }

    /// Pins `url` in `profile`; already pinned there, its title is brought up to date.
    @discardableResult
    package mutating func pin(_ url: URL, title: String, profile: String? = nil, at date: Date = Date()) -> Bool {
        guard let address = Self.kept(url) else { return false }
        let profile = Self.stored(profile)
        if let index = pinned.firstIndex(where: { $0.url == address && $0.profile == profile }) {
            if !title.isEmpty { pinned[index].title = title }
            return true
        }
        guard pinned.count < Self.pinnedLimit else { return false }
        pinned.append(Entry(url: address, title: title, date: date, profile: profile))
        return true
    }

    /// Unpinned — in `profile`, or every profile's with nil.
    package mutating func unpin(_ url: URL, profile: String? = nil) {
        guard let address = Self.kept(url) else { return }
        pinned.removeAll { $0.url == address && (profile == nil || $0.profile == Self.stored(profile)) }
    }

    /// A page in `profile` finished loading `url`: it goes to the front of
    /// that profile's recent addresses, once.
    package mutating func visited(_ url: URL, title: String, profile: String? = nil, at date: Date = Date()) {
        guard let address = Self.visitable(url) else { return }
        let profile = Self.stored(profile)
        let earlier = recent.firstIndex { $0.url == address && $0.profile == profile }.map { recent.remove(at: $0) }
        recent.insert(Entry(url: address, title: title.isEmpty ? (earlier?.title ?? "") : title, date: date, profile: profile), at: 0)
        if recent.count > Self.recentLimit { recent.removeLast(recent.count - Self.recentLimit) }
    }

    /// A page closed: first among the closed, once per place and profile.
    package mutating func closed(_ url: URL, title: String, place: Place, profile: String? = nil, at date: Date = Date()) {
        guard let address = Self.kept(url) else { return }
        let profile = Self.stored(profile)
        closed.removeAll { $0.url == address && $0.place == place && $0.profile == profile }
        closed.insert(Closed(url: address, title: title, place: place, date: date, profile: profile), at: 0)
        if closed.count > Self.closedLimit { closed.removeLast(closed.count - Self.closedLimit) }
    }

    /// Everything kept under `profile` gone — the profile deleted.
    package mutating func forget(profile: String) {
        pinned.removeAll { $0.profile == profile }
        recent.removeAll { $0.profile == profile }
        closed.removeAll { $0.profile == profile }
    }

    /// Only what `filter` shows (nil: every profile's).
    package func filtered(_ filter: String?) -> BrowserAddressBook {
        guard filter != nil else { return self }
        return BrowserAddressBook(
            pinned: pinned.filter { BrowserProfiles.matches($0.profile, filter: filter) },
            recent: recent.filter { BrowserProfiles.matches($0.profile, filter: filter) },
            closed: closed.filter { BrowserProfiles.matches($0.profile, filter: filter) })
    }

    /// Reopened: it leaves the list.
    package mutating func reopened(_ entry: Closed) {
        closed.removeAll { $0.id == entry.id }
    }

    /// What the address field offers for `typed`: pinned addresses first,
    /// then the recent ones, newest first — each whose address (without its
    /// scheme) or title holds what was typed, an address that starts with it
    /// before one that only holds it. Nothing for an empty field.
    package func suggestions(for typed: String, profile: String? = nil, limit: Int = 8) -> [Entry] {
        if profile != nil { return filtered(profile).suggestions(for: typed, limit: limit) }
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

    /// The file's book; nil when there is none or it can't be read — then
    /// set aside: the pages saved in it are the person's.
    package static func load(_ file: URL) -> BrowserAddressBook? {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return UnreadableFile.read(BrowserAddressBook.self, from: file, decoder: decoder)
    }

    package func pin(_ url: URL, title: String, profile: String? = nil) {
        guard book.pin(url, title: title, profile: profile) else { return }
        saveNow()
    }

    package func unpin(_ url: URL, profile: String? = nil) {
        book.unpin(url, profile: profile)
        saveNow()
    }

    /// Several saved at once (an import's bookmarks), written once:
    /// how many were saved, and how many Saved had no room for.
    @discardableResult
    package func pinAll(_ entries: [(url: URL, title: String)], profile: String? = nil) -> (saved: Int, skipped: Int) {
        var saved = 0
        var skipped = 0
        for entry in entries where BrowserAddressBook.visitable(entry.url) != nil {
            if book.pin(entry.url, title: entry.title, profile: profile) { saved += 1 } else { skipped += 1 }
        }
        if saved > 0 { saveNow() }
        return (saved, skipped)
    }

    package func visited(_ url: URL, title: String, profile: String? = nil) {
        guard BrowserAddressBook.visitable(url) != nil else { return }
        book.visited(url, title: title, profile: profile)
        saveSoon()
    }

    package func closed(_ url: URL, title: String, place: BrowserAddressBook.Place, profile: String? = nil) {
        guard BrowserAddressBook.kept(url) != nil else { return }
        book.closed(url, title: title, place: place, profile: profile)
        saveNow()
    }

    package func forget(profile: String) {
        book.forget(profile: profile)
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
