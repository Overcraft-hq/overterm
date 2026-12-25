import Combine
import Foundation
import SQLite3

/// History on disk (browser, daily driver): one SQLite file in the support
/// folder (`AppEnvironment.browserHistoryFile`, an isolated run's own),
/// 0600 from its first byte. A page a row per profile, its visits beside
/// it (for frecency and Clear History's ranges), an FTS5 index over titles
/// and addresses for the address field's words, and the bare address
/// indexed for its inline completion. `@unchecked Sendable`: every call is
/// made on `BrowserHistoryService`'s one serial queue.
package final class BrowserHistoryStore: @unchecked Sendable {
    package let url: URL
    private var db: OpaquePointer?

    package init(url: URL) {
        self.url = url
        open()
    }

    deinit { sqlite3_close(db) }

    package var isOpen: Bool { db != nil }

    private func open() {
        let folder = url.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let fd = Darwin.open(url.path, O_CREAT | O_RDWR | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { return }
        fchmod(fd, 0o600)
        close(fd)
        var real = [CChar](repeating: 0, count: Int(PATH_MAX))
        let path = realpath(folder.path, &real) != nil ? (String(cString: real) as NSString).appendingPathComponent(url.lastPathComponent) : url.path
        var handle: OpaquePointer?
        guard sqlite3_open_v2(path, &handle, SQLITE_OPEN_READWRITE | SQLITE_OPEN_NOFOLLOW, nil) == SQLITE_OK else {
            sqlite3_close(handle)
            return
        }
        db = handle
        exec("PRAGMA journal_mode = WAL; PRAGMA secure_delete = ON; PRAGMA foreign_keys = ON;")
        exec(
            """
            CREATE TABLE IF NOT EXISTS pages(
                id INTEGER PRIMARY KEY,
                profile TEXT NOT NULL,
                url TEXT NOT NULL,
                bare TEXT NOT NULL,
                host TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                visit_count INTEGER NOT NULL DEFAULT 0,
                typed_count INTEGER NOT NULL DEFAULT 0,
                last_visit REAL NOT NULL,
                frecency REAL NOT NULL DEFAULT 0,
                UNIQUE(profile, url)
            );
            CREATE INDEX IF NOT EXISTS pages_bare ON pages(profile, bare);
            CREATE INDEX IF NOT EXISTS pages_frecency ON pages(profile, frecency DESC);
            CREATE INDEX IF NOT EXISTS pages_last ON pages(last_visit);
            CREATE INDEX IF NOT EXISTS pages_host ON pages(profile, host);
            CREATE TABLE IF NOT EXISTS visits(
                id INTEGER PRIMARY KEY,
                page INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
                time REAL NOT NULL,
                typed INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS visits_page ON visits(page, time DESC);
            CREATE INDEX IF NOT EXISTS visits_time ON visits(time);
            CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(title, url, content='pages', content_rowid='id', prefix='2 3');
            CREATE TRIGGER IF NOT EXISTS pages_ai AFTER INSERT ON pages BEGIN
                INSERT INTO pages_fts(rowid, title, url) VALUES (new.id, new.title, new.bare);
            END;
            CREATE TRIGGER IF NOT EXISTS pages_ad AFTER DELETE ON pages BEGIN
                INSERT INTO pages_fts(pages_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.bare);
            END;
            CREATE TRIGGER IF NOT EXISTS pages_au AFTER UPDATE OF title, bare ON pages BEGIN
                INSERT INTO pages_fts(pages_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.bare);
                INSERT INTO pages_fts(rowid, title, url) VALUES (new.id, new.title, new.bare);
            END;
            CREATE TABLE IF NOT EXISTS icons(host TEXT PRIMARY KEY, data BLOB NOT NULL, fetched REAL NOT NULL);
            """)
    }

    // MARK: Writing

    /// A visit: the page's row made or brought up to date, a visit added —
    /// unless the same page was visited within `revisitWindow`, which only
    /// updates its title — and its frecency computed again.
    package func record(url: String, title: String, profile: String, typed: Bool = false, at date: Date = Date()) {
        guard let page = URL(string: url) else { return }
        let bare = BrowserHistory.bare(url)
        let host = page.host?.lowercased() ?? ""
        exec("BEGIN;")
        defer { exec("COMMIT;") }
        let existing = rows("SELECT id, last_visit FROM pages WHERE profile=? AND url=?;", [.text(profile), .text(url)]) {
            (sqlite3_column_int64($0, 0), sqlite3_column_double($0, 1))
        }.first
        let id: Int64
        if let existing {
            id = existing.0
            if date.timeIntervalSince1970 - existing.1 < BrowserHistory.revisitWindow {
                if !title.isEmpty { run("UPDATE pages SET title=? WHERE id=?;", [.text(title), .int(id)]) }
                return
            }
            run(
                "UPDATE pages SET title=CASE WHEN ?='' THEN title ELSE ? END, visit_count=visit_count+1, typed_count=typed_count+?, last_visit=? WHERE id=?;",
                [.text(title), .text(title), .int(typed ? 1 : 0), .double(date.timeIntervalSince1970), .int(id)])
        } else {
            run(
                "INSERT INTO pages(profile, url, bare, host, title, visit_count, typed_count, last_visit) VALUES(?,?,?,?,?,1,?,?);",
                [.text(profile), .text(url), .text(bare), .text(host), .text(title), .int(typed ? 1 : 0), .double(date.timeIntervalSince1970)])
            id = sqlite3_last_insert_rowid(db)
        }
        run("INSERT INTO visits(page, time, typed) VALUES(?,?,?);", [.int(id), .double(date.timeIntervalSince1970), .int(typed ? 1 : 0)])
        refreshFrecency(id, now: date)
    }

    /// Another browser's pages (`BrowserImport`), in one transaction: a page
    /// already here keeps the larger counts and the later last visit, its
    /// title if it had one; its visits are added unless already there, so
    /// importing twice changes nothing. Its frecency is computed again.
    /// Returns how many pages were taken in.
    @discardableResult
    package func importPages(_ pages: [BrowserImport.Page], profile: String, now: Date = Date()) -> Int {
        guard db != nil else { return 0 }
        exec("BEGIN;")
        defer { exec("COMMIT;") }
        var taken = 0
        for page in pages {
            guard let address = URL(string: page.url) else { continue }
            let last = page.lastVisit.timeIntervalSince1970
            run(
                """
                INSERT INTO pages(profile, url, bare, host, title, visit_count, typed_count, last_visit) VALUES(?,?,?,?,?,?,?,?)
                ON CONFLICT(profile, url) DO UPDATE SET
                    title = CASE WHEN pages.title = '' THEN excluded.title ELSE pages.title END,
                    visit_count = MAX(pages.visit_count, excluded.visit_count),
                    typed_count = MAX(pages.typed_count, excluded.typed_count),
                    last_visit = MAX(pages.last_visit, excluded.last_visit);
                """,
                [
                    .text(profile), .text(page.url), .text(BrowserHistory.bare(page.url)), .text(address.host?.lowercased() ?? ""), .text(page.title),
                    .int(Int64(page.visitCount)), .int(Int64(page.typedCount)), .double(last),
                ])
            guard let id = rows("SELECT id FROM pages WHERE profile=? AND url=?;", [.text(profile), .text(page.url)], row: { sqlite3_column_int64($0, 0) }).first
            else { continue }
            for visit in page.visits {
                run(
                    "INSERT INTO visits(page, time, typed) SELECT ?, ?, 0 WHERE NOT EXISTS (SELECT 1 FROM visits WHERE page=? AND time=?);",
                    [.int(id), .double(visit.timeIntervalSince1970), .int(id), .double(visit.timeIntervalSince1970)])
            }
            refreshFrecency(id, now: now)
            taken += 1
        }
        return taken
    }

    private func refreshFrecency(_ id: Int64, now: Date) {
        let visits = rows("SELECT time FROM visits WHERE page=? ORDER BY time DESC LIMIT 10;", [.int(id)]) {
            Date(timeIntervalSince1970: sqlite3_column_double($0, 0))
        }
        let counts =
            rows("SELECT visit_count, typed_count FROM pages WHERE id=?;", [.int(id)]) {
                (Int(sqlite3_column_int64($0, 0)), Int(sqlite3_column_int64($0, 1)))
            }.first ?? (0, 0)
        let score = BrowserHistory.frecency(visits: visits, visitCount: counts.0, typedCount: counts.1, now: now)
        run("UPDATE pages SET frecency=? WHERE id=?;", [.double(score), .int(id)])
    }

    package func delete(_ id: Int64) { run("DELETE FROM pages WHERE id=?;", [.int(id)]) }

    /// Every page of `host` (in `profile`, or every profile's).
    package func deleteSite(_ host: String, profile: String?) {
        if let profile {
            run("DELETE FROM pages WHERE host=? AND profile=?;", [.text(host.lowercased()), .text(profile)])
        } else {
            run("DELETE FROM pages WHERE host=?;", [.text(host.lowercased())])
        }
    }

    /// Clear History: the visits since `start` (all, nil) of `profile` (every
    /// profile's, nil); a page left with no visit goes, the rest are ranked again.
    package func clear(since start: Date?, profile: String?, now: Date = Date()) {
        exec("BEGIN;")
        let since = start?.timeIntervalSince1970 ?? -Double.greatestFiniteMagnitude
        if let profile {
            run("DELETE FROM visits WHERE time>=? AND page IN (SELECT id FROM pages WHERE profile=?);", [.double(since), .text(profile)])
        } else {
            run("DELETE FROM visits WHERE time>=?;", [.double(since)])
        }
        settle(now: now)
        exec("COMMIT;")
        if start == nil { exec("VACUUM;") }
    }

    /// Visits older than `cutoff` go (`browser.historyDays`).
    package func prune(before cutoff: Date, now: Date = Date()) {
        exec("BEGIN;")
        run("DELETE FROM visits WHERE time<?;", [.double(cutoff.timeIntervalSince1970)])
        settle(now: now)
        exec("COMMIT;")
    }

    /// After visits went: pages without one gone, the rest's counts, last
    /// visit and frecency read again from what is left.
    private func settle(now: Date) {
        run("DELETE FROM pages WHERE id NOT IN (SELECT DISTINCT page FROM visits);", [])
        run(
            """
            UPDATE pages SET visit_count=(SELECT COUNT(*) FROM visits WHERE page=pages.id),
                typed_count=(SELECT COUNT(*) FROM visits WHERE page=pages.id AND typed=1),
                last_visit=(SELECT MAX(time) FROM visits WHERE page=pages.id);
            """, [])
        for id in rows("SELECT id FROM pages;", [], row: { sqlite3_column_int64($0, 0) }) { refreshFrecency(id, now: now) }
    }

    // MARK: Icons

    package func setIcon(_ data: Data, host: String, at date: Date = Date()) {
        run("INSERT OR REPLACE INTO icons(host, data, fetched) VALUES(?,?,?);", [.text(host.lowercased()), .blob(data), .double(date.timeIntervalSince1970)])
    }

    package func icon(host: String) -> Data? {
        rows("SELECT data FROM icons WHERE host=?;", [.text(host.lowercased())]) { row -> Data? in
            guard let bytes = sqlite3_column_blob(row, 0) else { return nil }
            return Data(bytes: bytes, count: Int(sqlite3_column_bytes(row, 0)))
        }.first ?? nil
    }

    package func hasIcon(host: String) -> Bool {
        !rows("SELECT 1 FROM icons WHERE host=?;", [.text(host.lowercased())], row: { _ in true }).isEmpty
    }

    // MARK: Reading

    private static let columns = "p.id, p.profile, p.url, p.title, p.visit_count, p.typed_count, p.last_visit, p.frecency"

    private static func entry(_ row: OpaquePointer) -> BrowserHistory.Entry {
        BrowserHistory.Entry(
            id: sqlite3_column_int64(row, 0), profile: text(row, 1), url: text(row, 2), title: text(row, 3), visitCount: Int(sqlite3_column_int64(row, 4)),
            typedCount: Int(sqlite3_column_int64(row, 5)), lastVisit: Date(timeIntervalSince1970: sqlite3_column_double(row, 6)),
            frecency: sqlite3_column_double(row, 7))
    }

    /// The address field's: pages matching every word typed — by FTS5 on
    /// titles and addresses, and those whose bare address starts with what
    /// was typed — in `profile` (every profile's, nil), ranked.
    package func suggestions(for typed: String, profile: String?, limit: Int = 8, now: Date = Date()) -> [BrowserHistory.Entry] {
        let words = BrowserHistory.words(typed)
        guard !words.isEmpty else { return [] }
        let filter = profile == nil ? "" : " AND p.profile=?"
        let profileValue: [Value] = profile.map { [.text($0)] } ?? []
        var found: [Int64: BrowserHistory.Entry] = [:]
        if let query = BrowserHistory.ftsQuery(words) {
            for entry in rows(
                "SELECT \(Self.columns) FROM pages_fts f JOIN pages p ON p.id=f.rowid WHERE pages_fts MATCH ?\(filter) ORDER BY p.frecency DESC LIMIT 200;",
                [.text(query)] + profileValue, row: Self.entry)
            {
                found[entry.id] = entry
            }
        }
        let prefix = BrowserHistory.bare(typed.lowercased().trimmingCharacters(in: .whitespaces))
        if !prefix.isEmpty, !prefix.contains(" ") {
            for entry in rows(
                "SELECT \(Self.columns) FROM pages p WHERE p.bare>=? AND p.bare<?\(filter) ORDER BY p.frecency DESC LIMIT 50;",
                [.text(prefix), .text(prefix + "\u{10FFFF}")] + profileValue, row: Self.entry)
            {
                found[entry.id] = entry
            }
        }
        return BrowserHistory.ranked(Array(found.values), typed: typed, now: now, limit: limit)
    }

    /// The History view's: newest first, `search` matching words (all, empty).
    package func recent(profile: String?, search: String = "", limit: Int = 500) -> [BrowserHistory.Entry] {
        let filter = profile == nil ? "" : " AND p.profile=?"
        let profileValue: [Value] = profile.map { [.text($0)] } ?? []
        if let query = BrowserHistory.ftsQuery(BrowserHistory.words(search)) {
            return rows(
                "SELECT \(Self.columns) FROM pages_fts f JOIN pages p ON p.id=f.rowid WHERE pages_fts MATCH ?\(filter) ORDER BY p.last_visit DESC LIMIT ?;",
                [.text(query)] + profileValue + [.int(Int64(limit))], row: Self.entry)
        }
        return rows(
            "SELECT \(Self.columns) FROM pages p WHERE 1=1\(filter) ORDER BY p.last_visit DESC LIMIT ?;", profileValue + [.int(Int64(limit))],
            row: Self.entry)
    }

    package func count() -> Int { rows("SELECT COUNT(*) FROM pages;", [], row: { Int(sqlite3_column_int64($0, 0)) }).first ?? 0 }

    // MARK: SQLite

    package enum Value {
        case text(String)
        case int(Int64)
        case double(Double)
        case blob(Data)
    }

    private func exec(_ sql: String) {
        guard let db else { return }
        sqlite3_exec(db, sql, nil, nil, nil)
    }

    private func run(_ sql: String, _ values: [Value]) { _ = rows(sql, values) { _ in () } }

    private func rows<T>(_ sql: String, _ values: [Value] = [], row: (OpaquePointer) -> T) -> [T] {
        guard let db else { return [] }
        var prepared: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &prepared, nil) == SQLITE_OK, let statement = prepared else {
            sqlite3_finalize(prepared)
            return []
        }
        defer { sqlite3_finalize(statement) }
        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        for (index, value) in values.enumerated() {
            let place = Int32(index + 1)
            switch value {
            case .text(let text): sqlite3_bind_text(statement, place, text, -1, transient)
            case .int(let number): sqlite3_bind_int64(statement, place, number)
            case .double(let number): sqlite3_bind_double(statement, place, number)
            case .blob(let data): _ = data.withUnsafeBytes { sqlite3_bind_blob(statement, place, $0.baseAddress, Int32(data.count), transient) }
            }
        }
        var out: [T] = []
        while sqlite3_step(statement) == SQLITE_ROW { out.append(row(statement)) }
        return out
    }

    private static func text(_ row: OpaquePointer, _ column: Int32) -> String {
        sqlite3_column_text(row, column).map { String(cString: $0) } ?? ""
    }
}

/// The app's history: the store on one serial queue — never the main
/// thread, never a Swift-concurrency thread — and what the views follow.
@MainActor
package final class BrowserHistoryService: ObservableObject {
    package static let shared = BrowserHistoryService(file: AppEnvironment.browserHistoryFile)

    /// Bumped after every write: the History view reads again.
    @Published package private(set) var revision = 0
    private let store: BrowserHistoryStore
    private let queue = DispatchQueue(label: "Overterm.browserHistory", qos: .userInitiated)

    package init(file: URL) {
        store = BrowserHistoryStore(url: file)
        let store = store
        let days = Settings.shared.browserHistoryDays
        queue.async(execute: { @Sendable in store.prune(before: BrowserHistory.retentionCutoff(days: days, now: Date())) } as @Sendable () -> Void)
    }

    /// A visit, if `BrowserHistory.records` lets it be one.
    package func record(_ url: URL, title: String, profile: String, isPrivate: Bool, agentDriven: Bool, typed: Bool = false) {
        guard BrowserHistory.records(url, isPrivate: isPrivate, agentDriven: agentDriven, enabled: Settings.shared.browserHistoryEnabled),
            let address = BrowserAddressBook.visitable(url)
        else { return }
        write { $0.record(url: address, title: title, profile: profile, typed: typed) }
    }

    /// The address field's suggestions, answered on the main thread.
    package func suggestions(for typed: String, profile: String?, limit: Int = 8, _ done: @escaping @MainActor ([BrowserHistory.Entry]) -> Void) {
        read({ $0.suggestions(for: typed, profile: profile, limit: limit) }, done)
    }

    package func recent(profile: String?, search: String, _ done: @escaping @MainActor ([BrowserHistory.Entry]) -> Void) {
        read({ $0.recent(profile: profile, search: search) }, done)
    }

    package func delete(_ id: Int64) { write { $0.delete(id) } }

    /// Another browser's pages taken in (`BrowserImport`); `done` hears how many.
    package func importPages(_ pages: [BrowserImport.Page], profile: String, _ done: @escaping @MainActor (Int) -> Void) {
        let store = store
        queue.async(
            execute: { @Sendable in
                let taken = store.importPages(pages, profile: profile)
                DispatchQueue.main.async(
                    execute: { @Sendable in
                        MainActor.assumeIsolated {
                            BrowserHistoryService.shared.bump()
                            done(taken)
                        }
                    } as @Sendable () -> Void)
            } as @Sendable () -> Void)
    }
    package func deleteSite(_ host: String, profile: String?) { write { $0.deleteSite(host, profile: profile) } }
    package func clear(_ range: BrowserHistory.Range, profile: String?) {
        let start = range.start(now: Date())
        write { $0.clear(since: start, profile: profile) }
    }

    package func icon(host: String, _ done: @escaping @MainActor (Data?) -> Void) { read({ $0.icon(host: host) }, done) }

    /// A host's icon kept, once fetched (`BrowserFavicons`).
    package func setIcon(_ data: Data, host: String) { write { $0.setIcon(data, host: host) } }
    package func hasIcon(host: String, _ done: @escaping @MainActor (Bool) -> Void) { read({ $0.hasIcon(host: host) }, done) }

    /// Waits for every write before it — the tests'.
    package func flush() async {
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            queue.async(execute: { @Sendable in continuation.resume() } as @Sendable () -> Void)
        }
    }

    private func write(_ change: @escaping @Sendable (BrowserHistoryStore) -> Void) {
        let store = store
        queue.async(
            execute: { @Sendable in
                change(store)
                DispatchQueue.main.async(execute: { @Sendable in MainActor.assumeIsolated { BrowserHistoryService.shared.bump() } } as @Sendable () -> Void)
            } as @Sendable () -> Void)
    }

    private func bump() { revision += 1 }

    private func read<T: Sendable>(_ query: @escaping @Sendable (BrowserHistoryStore) -> T, _ done: @escaping @MainActor (T) -> Void) {
        let store = store
        queue.async(
            execute: { @Sendable in
                let answer = query(store)
                DispatchQueue.main.async(execute: { @Sendable in MainActor.assumeIsolated { done(answer) } } as @Sendable () -> Void)
            } as @Sendable () -> Void)
    }
}
