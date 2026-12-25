import Foundation
import SQLite3

/// History and bookmarks from another browser (daily driver): Chrome,
/// Brave, Arc and Edge (Chromium's profile folders) and Safari — read only
/// on the person's press, after they saw which folder; the `History`
/// database copied first (it is locked while its browser runs), read, and
/// the copy deleted. Never cookies, passwords or anything else of theirs.
/// The readers are pure over bytes or files given to them; where those
/// files are is `AppEnvironment.browserImportHome`'s — the person's home,
/// a folder of the run's own in an isolated run or a unit test.
package enum BrowserImport {
    package enum Source: String, CaseIterable, Sendable {
        case chrome, brave, arc, edge, safari

        package var title: String {
            switch self {
            case .chrome: "Chrome"
            case .brave: "Brave"
            case .arc: "Arc"
            case .edge: "Edge"
            case .safari: "Safari"
            }
        }

        package var isChromium: Bool { self != .safari }

        /// Its data's folder under `home`: Chromium's user-data folder, or Safari's.
        package func root(home: URL) -> URL {
            let support = home.appendingPathComponent("Library/Application Support", isDirectory: true)
            switch self {
            case .chrome: return support.appendingPathComponent("Google/Chrome", isDirectory: true)
            case .brave: return support.appendingPathComponent("BraveSoftware/Brave-Browser", isDirectory: true)
            case .arc: return support.appendingPathComponent("Arc/User Data", isDirectory: true)
            case .edge: return support.appendingPathComponent("Microsoft Edge", isDirectory: true)
            case .safari: return home.appendingPathComponent("Library/Safari", isDirectory: true)
            }
        }
    }

    /// One profile folder of a browser: what Import would read.
    package struct Profile: Equatable, Sendable, Identifiable {
        package var folder: URL
        package var name: String
        package var history: URL?
        package var bookmarks: URL?
        package var id: String { folder.path }

        package init(folder: URL, name: String, history: URL?, bookmarks: URL?) {
            self.folder = folder
            self.name = name
            self.history = history
            self.bookmarks = bookmarks
        }
    }

    /// One visit read from a browser's history.
    package struct Visit: Equatable, Sendable {
        package var url: String
        package var title: String
        package var time: Date
        package var typed: Bool

        package init(url: String, title: String, time: Date, typed: Bool = false) {
            self.url = url
            self.title = title
            self.time = time
            self.typed = typed
        }
    }

    /// A page as Overterm's history keeps it: its visits folded.
    package struct Page: Equatable, Sendable {
        package var url: String
        package var title: String
        package var visitCount: Int
        package var typedCount: Int
        /// Its latest visits, newest first, at most `visitsKept`: frecency reads these.
        package var visits: [Date]
        package var lastVisit: Date { visits.first ?? .distantPast }
    }

    package struct Bookmark: Equatable, Sendable {
        package var url: String
        package var title: String

        package init(url: String, title: String) {
            self.url = url
            self.title = title
        }
    }

    /// What an import brought in, said after.
    package struct Result: Equatable, Sendable {
        package var pages = 0
        package var bookmarks = 0
        /// Bookmarks Saved had no room for (`BrowserAddressBook.pinnedLimit`).
        package var bookmarksSkipped = 0

        package init(pages: Int = 0, bookmarks: Int = 0, bookmarksSkipped: Int = 0) {
            self.pages = pages
            self.bookmarks = bookmarks
            self.bookmarksSkipped = bookmarksSkipped
        }

        package var sentence: String {
            var parts = ["\(pages) \(pages == 1 ? "page" : "pages") of history"]
            if bookmarks > 0 || bookmarksSkipped > 0 { parts.append("\(bookmarks) \(bookmarks == 1 ? "bookmark" : "bookmarks") into Saved") }
            var text = "Imported " + parts.joined(separator: " and ") + "."
            if bookmarksSkipped > 0 { text += " \(bookmarksSkipped) more didn't fit: Saved keeps \(BrowserAddressBook.pinnedLimit)." }
            return text
        }
    }

    /// How many of a page's visits are kept.
    package static let visitsKept = 10
    /// The most pages one import brings in, newest first.
    package static let pageLimit = 50_000

    // MARK: Folding

    /// Visits as pages: only the web's addresses (no credentials kept), at
    /// or after `since`, by address — each with its latest title, its visits
    /// counted and the newest kept — the most recently visited first, at
    /// most `limit`.
    package static func pages(from visits: [Visit], since: Date? = nil, limit: Int = pageLimit) -> [Page] {
        var byURL: [String: Page] = [:]
        var titleTime: [String: Date] = [:]
        for visit in visits {
            if let since, visit.time < since { continue }
            guard let address = BrowserAddressBook.visitable(URL(string: visit.url)) else { continue }
            var page = byURL[address] ?? Page(url: address, title: "", visitCount: 0, typedCount: 0, visits: [])
            page.visitCount += 1
            if visit.typed { page.typedCount += 1 }
            page.visits.append(visit.time)
            if !visit.title.isEmpty, visit.time >= titleTime[address] ?? .distantPast {
                page.title = String(visit.title.prefix(500))
                titleTime[address] = visit.time
            }
            byURL[address] = page
        }
        var pages = byURL.values.map { page -> Page in
            var page = page
            page.visits = Array(page.visits.sorted(by: >).prefix(visitsKept))
            return page
        }
        pages.sort { ($0.lastVisit, $0.url) > ($1.lastVisit, $1.url) }
        return Array(pages.prefix(limit))
    }

    // MARK: Times

    /// Chromium's visit time: microseconds since 1601-01-01 UTC.
    package static func chromiumTime(_ microseconds: Int64) -> Date {
        Date(timeIntervalSince1970: Double(microseconds) / 1_000_000 - 11_644_473_600)
    }

    package static func chromiumMicroseconds(_ date: Date) -> Int64 { Int64((date.timeIntervalSince1970 + 11_644_473_600) * 1_000_000) }

    /// Safari's visit time: seconds since 2001-01-01 UTC.
    package static func safariTime(_ seconds: Double) -> Date { Date(timeIntervalSinceReferenceDate: seconds) }

    // MARK: Chromium

    /// A Chromium browser's profiles under `root`: `Default` and
    /// `Profile N` folders holding a `History` or `Bookmarks`, named as
    /// `Local State` names them (only the profiles' names are read from it).
    package static func chromiumProfiles(root: URL, fileManager: FileManager = .default) -> [Profile] {
        let names = (try? Data(contentsOf: root.appendingPathComponent("Local State"))).map(chromiumProfileNames) ?? [:]
        guard let folders = try? fileManager.contentsOfDirectory(at: root, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles])
        else { return [] }
        var profiles: [Profile] = []
        for folder in folders {
            let name = folder.lastPathComponent
            guard name == "Default" || name.hasPrefix("Profile ") else { continue }
            let history = folder.appendingPathComponent("History")
            let bookmarks = folder.appendingPathComponent("Bookmarks")
            let hasHistory = fileManager.fileExists(atPath: history.path)
            let hasBookmarks = fileManager.fileExists(atPath: bookmarks.path)
            guard hasHistory || hasBookmarks else { continue }
            profiles.append(
                Profile(folder: folder, name: names[name] ?? name, history: hasHistory ? history : nil, bookmarks: hasBookmarks ? bookmarks : nil))
        }
        // Default first, then Profile 1, Profile 2… by number.
        func rank(_ profile: Profile) -> Int {
            let name = profile.folder.lastPathComponent
            return name == "Default" ? 0 : Int(name.dropFirst("Profile ".count)) ?? Int.max
        }
        return profiles.sorted { rank($0) < rank($1) }
    }

    /// `Local State`'s profile names: `profile.info_cache.<folder>.name`.
    package static func chromiumProfileNames(_ data: Data) -> [String: String] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let profile = root["profile"] as? [String: Any],
            let cache = profile["info_cache"] as? [String: Any]
        else { return [:] }
        var names: [String: String] = [:]
        for (folder, info) in cache {
            if let name = (info as? [String: Any])?["name"] as? String, !name.isEmpty { names[folder] = name }
        }
        return names
    }

    /// Chromium's `Bookmarks` JSON: every `url` node under its roots, in order.
    package static func chromiumBookmarks(_ data: Data) -> [Bookmark] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let roots = root["roots"] as? [String: Any] else { return [] }
        var out: [Bookmark] = []
        func walk(_ node: [String: Any], depth: Int) {
            guard depth < 64 else { return }
            if node["type"] as? String == "url", let url = node["url"] as? String {
                out.append(Bookmark(url: url, title: node["name"] as? String ?? ""))
            }
            for child in node["children"] as? [[String: Any]] ?? [] { walk(child, depth: depth + 1) }
        }
        for key in ["bookmark_bar", "other", "synced"] {
            if let node = roots[key] as? [String: Any] { walk(node, depth: 0) }
        }
        return out
    }

    // MARK: Safari

    /// Safari's `Bookmarks.plist`: every leaf's address and title, the Reading List's too.
    package static func safariBookmarks(_ data: Data) -> [Bookmark] {
        guard let root = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any] else { return [] }
        var out: [Bookmark] = []
        func walk(_ node: [String: Any], depth: Int) {
            guard depth < 64 else { return }
            if node["WebBookmarkType"] as? String == "WebBookmarkTypeLeaf", let url = node["URLString"] as? String {
                let title = (node["URIDictionary"] as? [String: Any])?["title"] as? String ?? ""
                out.append(Bookmark(url: url, title: title))
            }
            for child in node["Children"] as? [[String: Any]] ?? [] { walk(child, depth: depth + 1) }
        }
        walk(root, depth: 0)
        return out
    }

    /// Safari's File ▸ Export Browsing Data's `History.json`: `history`'s
    /// entries — `url`, `title`, `time_usec` (microseconds since 1970).
    package static func safariExportedHistory(_ data: Data) -> [Visit] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let items = root["history"] as? [[String: Any]] else {
            return []
        }
        return items.compactMap { item in
            guard let url = item["url"] as? String, let time = (item["time_usec"] as? NSNumber)?.doubleValue else { return nil }
            return Visit(url: url, title: item["title"] as? String ?? "", time: Date(timeIntervalSince1970: time / 1_000_000))
        }
    }

    /// An exported bookmarks file (Netscape's format, Safari's and every
    /// browser's): each `<A HREF="…">title</A>`.
    package static func netscapeBookmarks(_ html: String) -> [Bookmark] {
        guard let expression = try? NSRegularExpression(pattern: #"<a\s[^>]*href\s*=\s*"([^"]*)"[^>]*>(.*?)</a>"#, options: [.caseInsensitive, .dotMatchesLineSeparators])
        else { return [] }
        let text = html as NSString
        return expression.matches(in: html, range: NSRange(location: 0, length: text.length)).compactMap { match in
            let url = unescape(text.substring(with: match.range(at: 1)))
            let title = unescape(text.substring(with: match.range(at: 2)).replacingOccurrences(of: #"<[^>]+>"#, with: "", options: .regularExpression))
            return url.isEmpty ? nil : Bookmark(url: url, title: title.trimmingCharacters(in: .whitespacesAndNewlines))
        }
    }

    private static func unescape(_ text: String) -> String {
        text.replacingOccurrences(of: "&quot;", with: "\"").replacingOccurrences(of: "&#39;", with: "'").replacingOccurrences(of: "&lt;", with: "<")
            .replacingOccurrences(of: "&gt;", with: ">").replacingOccurrences(of: "&amp;", with: "&")
    }

    /// What Safari's data needs: Full Disk Access, in the person's words.
    package static let fullDiskAccessHelp =
        "macOS keeps Safari's history and bookmarks from other apps unless they have Full Disk Access. Either give Overterm Full Disk Access — System Settings ▸ Privacy & Security ▸ Full Disk Access, add Overterm, then Import again — or, in Safari, File ▸ Export Browsing Data…, and import that file here."
}

/// The files themselves (daily driver): a browser's database copied to a
/// folder of Overterm's own before it is opened — the browser keeps its
/// own locked while it runs — read, and the copy deleted, whatever happened.
package enum BrowserImportReader {
    package enum Failure: Error, Equatable {
        /// Nothing there.
        case notFound
        /// macOS refused: Safari's folder without Full Disk Access.
        case noAccess
        case unreadable(String)

        package var sentence: String {
            switch self {
            case .notFound: "Nothing to import there."
            case .noAccess: BrowserImport.fullDiskAccessHelp
            case .unreadable(let why): "It couldn't be read: \(why)"
            }
        }
    }

    /// Chromium's `History`: its visits since `since`, typed ones marked.
    package static func chromiumVisits(_ file: URL, since: Date?) throws -> [BrowserImport.Visit] {
        let since = since.map(BrowserImport.chromiumMicroseconds) ?? 0
        return try withCopy(of: file) { db in
            try rows(
                db,
                "SELECT urls.url, urls.title, visits.visit_time, visits.transition FROM visits JOIN urls ON urls.id = visits.url WHERE visits.visit_time >= ? ORDER BY visits.visit_time DESC LIMIT 500000;",
                since
            ) { row in
                BrowserImport.Visit(
                    url: text(row, 0), title: text(row, 1), time: BrowserImport.chromiumTime(sqlite3_column_int64(row, 2)),
                    // The core transition's TYPED (1).
                    typed: sqlite3_column_int64(row, 3) & 0xFF == 1)
            }
        }
    }

    /// Safari's `History.db`: its visits since `since`.
    package static func safariVisits(_ file: URL, since: Date?) throws -> [BrowserImport.Visit] {
        let since = since?.timeIntervalSinceReferenceDate ?? 0
        return try withCopy(of: file) { db in
            try rows(
                db,
                "SELECT history_items.url, COALESCE(history_visits.title, ''), history_visits.visit_time FROM history_visits JOIN history_items ON history_items.id = history_visits.history_item WHERE history_visits.visit_time >= ? ORDER BY history_visits.visit_time DESC LIMIT 500000;",
                Int64(since)
            ) { row in
                BrowserImport.Visit(url: text(row, 0), title: text(row, 1), time: BrowserImport.safariTime(sqlite3_column_double(row, 2)))
            }
        }
    }

    /// A small file read whole — bookmarks — mapping macOS's refusal.
    package static func read(_ file: URL) throws -> Data {
        do {
            return try Data(contentsOf: file)
        } catch {
            throw failure(error)
        }
    }

    /// The folder copies are made in: the temporary folder's, removed after each read.
    package static func copyFolder() -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("overterm-import-\(UUID().uuidString)", isDirectory: true)
    }

    /// `file` and its journal beside it copied to a folder of Overterm's own,
    /// opened, given to `body`, then closed and the folder deleted.
    package static func withCopy<T>(of file: URL, _ body: (OpaquePointer) throws -> T) throws -> T {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: file.path) else {
            // Safari's folder without access answers "no such file" for what is there.
            if fileManager.fileExists(atPath: file.deletingLastPathComponent().path), !fileManager.isReadableFile(atPath: file.deletingLastPathComponent().path) {
                throw Failure.noAccess
            }
            throw Failure.notFound
        }
        let folder = copyFolder()
        try fileManager.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        defer { try? fileManager.removeItem(at: folder) }
        let copy = folder.appendingPathComponent(file.lastPathComponent)
        do {
            try fileManager.copyItem(at: file, to: copy)
        } catch {
            throw failure(error)
        }
        for suffix in ["-wal", "-shm", "-journal"] {
            let side = URL(fileURLWithPath: file.path + suffix)
            if fileManager.fileExists(atPath: side.path) { try? fileManager.copyItem(at: side, to: URL(fileURLWithPath: copy.path + suffix)) }
        }
        var handle: OpaquePointer?
        // The temporary folder is under /var, a link to /private/var: opened by its real path, links refused.
        var resolved = [CChar](repeating: 0, count: Int(PATH_MAX))
        let real =
            realpath(folder.path, &resolved) != nil
            ? (String(decoding: resolved.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self) as NSString)
                .appendingPathComponent(copy.lastPathComponent) : copy.path
        guard sqlite3_open_v2(real, &handle, SQLITE_OPEN_READWRITE | SQLITE_OPEN_NOFOLLOW, nil) == SQLITE_OK, let db = handle else {
            sqlite3_close(handle)
            throw Failure.unreadable("not a database")
        }
        defer { sqlite3_close(db) }
        return try body(db)
    }

    private static func failure(_ error: Error) -> Failure {
        let ns = error as NSError
        if ns.domain == NSCocoaErrorDomain, ns.code == NSFileReadNoPermissionError { return .noAccess }
        if let posix = ns.userInfo[NSUnderlyingErrorKey] as? NSError, posix.domain == NSPOSIXErrorDomain, posix.code == Int(EPERM) || posix.code == Int(EACCES) {
            return .noAccess
        }
        if ns.domain == NSCocoaErrorDomain, ns.code == NSFileReadNoSuchFileError { return .notFound }
        return .unreadable(ns.localizedDescription)
    }

    private static func rows<T>(_ db: OpaquePointer, _ sql: String, _ bound: Int64, row: (OpaquePointer) -> T) throws -> [T] {
        var prepared: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &prepared, nil) == SQLITE_OK, let statement = prepared else {
            sqlite3_finalize(prepared)
            throw Failure.unreadable(String(cString: sqlite3_errmsg(db)))
        }
        defer { sqlite3_finalize(statement) }
        sqlite3_bind_int64(statement, 1, bound)
        var out: [T] = []
        while sqlite3_step(statement) == SQLITE_ROW { out.append(row(statement)) }
        return out
    }

    private static func text(_ row: OpaquePointer, _ column: Int32) -> String {
        sqlite3_column_text(row, column).map { String(cString: $0) } ?? ""
    }
}

/// What Import's question says before anything is read (pure): which
/// browser, which of its folders and files, and what is never read.
package enum BrowserImportSheet {
    package static func title(_ source: BrowserImport.Source) -> String { "Import History from \(source.title)?" }

    /// The files it would read, by path (`~` for the home), and the promise.
    package static func detail(_ profile: BrowserImport.Profile, history: Bool, bookmarks: Bool, home: URL, into: String) -> String {
        func shown(_ url: URL) -> String {
            let path = url.path
            return path.hasPrefix(home.path + "/") ? "~" + path.dropFirst(home.path.count) : path
        }
        var files: [String] = []
        if history, let file = profile.history { files.append(shown(file)) }
        if bookmarks, let file = profile.bookmarks { files.append(shown(file)) }
        return """
            Overterm reads a copy of \(files.isEmpty ? "nothing" : files.joined(separator: " and ")) — from the folder \(shown(profile.folder)) — \
            into \(into)'s history\(bookmarks ? " and Saved" : ""), then deletes the copy. Never cookies, passwords or anything else of \(profile.name == "Safari" ? "Safari" : "the browser")'s.
            """
    }
}
