import Foundation
import SQLite3

/// One item of the clipboard history.
package struct ClipItem: Identifiable, Hashable, Sendable {
    package let id: Int64
    package let kind: ClipKind
    /// The text, a link, a colour, a file's name; an image's summary.
    package let text: String
    package let app: String
    package let appName: String
    package var pinned: Bool
    /// Kept only because Settings ▸ Clipboard keeps copies that look secret:
    /// marked with a lock and hidden until shown.
    package let secret: Bool
    package let createdAt: Date

    package init(id: Int64, kind: ClipKind, text: String, app: String = "", appName: String = "", pinned: Bool = false, secret: Bool = false, createdAt: Date) {
        self.id = id
        self.kind = kind
        self.text = text
        self.app = app
        self.appName = appName
        self.pinned = pinned
        self.secret = secret
        self.createdAt = createdAt
    }
}

/// The clipboard history on disk: one SQLite file
/// (`AppEnvironment.clipboardHistoryFile`), made 0600 before SQLite opens
/// it — its journal takes the file's mode — in a 0700 folder, deleted rows
/// zeroed (`secure_delete`). Signalbox's table, with `secret` beside it.
///
/// `@unchecked Sendable`: every call is made on one serial queue
/// (`ClipboardHistory.queue`); it is Sendable only to be handed there.
package final class ClipboardStore: @unchecked Sendable {
    package let url: URL
    private var db: OpaquePointer?

    package init(url: URL) {
        self.url = url
        open()
    }

    deinit { sqlite3_close(db) }

    /// Whether the file opened.
    package var isOpen: Bool { db != nil }

    private func open() {
        let folder = url.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        chmod(folder.path, 0o700)
        // 0600 from the first byte: made here, never by SQLite with the umask's mode.
        let fd = Darwin.open(url.path, O_CREAT | O_RDWR | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { return }
        fchmod(fd, 0o600)
        close(fd)
        var handle: OpaquePointer?
        // SQLITE_OPEN_NOFOLLOW refuses a link anywhere in the path, and a
        // home or a temporary folder is often behind one (/var is
        // /private/var): the folder's real path, then the file's own name,
        // which the open above has already refused to follow.
        var real = [CChar](repeating: 0, count: Int(PATH_MAX))
        let path = realpath(folder.path, &real) != nil ? (String(cString: real) as NSString).appendingPathComponent(url.lastPathComponent) : url.path
        guard sqlite3_open_v2(path, &handle, SQLITE_OPEN_READWRITE | SQLITE_OPEN_NOFOLLOW, nil) == SQLITE_OK else {
            sqlite3_close(handle)
            return
        }
        db = handle
        exec("PRAGMA secure_delete = ON;")
        exec(
            """
            CREATE TABLE IF NOT EXISTS clips(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                text TEXT,
                image BLOB,
                app TEXT,
                app_name TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                secret INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );
            """)
    }

    // MARK: Writing

    /// The newest item's text, to skip a copy made twice in a row.
    package func lastText() -> String? {
        rows("SELECT text FROM clips WHERE kind != 'image' ORDER BY id DESC LIMIT 1;") { Self.text($0, 0) }.first ?? nil
    }

    @discardableResult
    package func insertText(_ text: String, kind: ClipKind, app: String, appName: String, secret: Bool, at date: Date = Date()) -> Bool {
        run(
            "INSERT INTO clips(kind, text, app, app_name, pinned, secret, created_at) VALUES(?,?,?,?,0,?,?);",
            [.text(kind.rawValue), .text(text), .text(app), .text(appName), .int(secret ? 1 : 0), .int(Int64(date.timeIntervalSince1970))])
    }

    @discardableResult
    package func insertImage(_ png: Data, summary: String, app: String, appName: String, secret: Bool, at date: Date = Date()) -> Bool {
        run(
            "INSERT INTO clips(kind, text, image, app, app_name, pinned, secret, created_at) VALUES('image',?,?,?,?,0,?,?);",
            [.text(summary), .blob(png), .text(app), .text(appName), .int(secret ? 1 : 0), .int(Int64(date.timeIntervalSince1970))])
    }

    package func setPinned(_ id: Int64, _ pinned: Bool) {
        run("UPDATE clips SET pinned=? WHERE id=?;", [.int(pinned ? 1 : 0), .int(id)])
    }

    package func delete(_ id: Int64) { run("DELETE FROM clips WHERE id=?;", [.int(id)]) }

    /// What isn't pinned (Signalbox's Clear).
    package func clearUnpinned() { run("DELETE FROM clips WHERE pinned=0;", []) }

    /// Every item kept because it looked secret, pinned or not.
    @discardableResult
    package func deleteSecrets() -> Int {
        run("DELETE FROM clips WHERE secret=1;", [])
        return Int(sqlite3_changes(db))
    }

    /// Everything, then the file's free pages given back.
    package func deleteAll() {
        run("DELETE FROM clips;", [])
        exec("VACUUM;")
    }

    /// The oldest unpinned items past `maxItems`, and those older than
    /// `retentionDays` (0: no age limit). Pinned ones are never dropped.
    package func enforceLimits(maxItems: Int, retentionDays: Int, now: Date = Date()) {
        if retentionDays > 0 {
            let cutoff = Int64(now.timeIntervalSince1970) - Int64(retentionDays) * 86_400
            run("DELETE FROM clips WHERE pinned=0 AND created_at < ?;", [.int(cutoff)])
        }
        if maxItems > 0 {
            run(
                "DELETE FROM clips WHERE pinned=0 AND id NOT IN (SELECT id FROM clips WHERE pinned=0 ORDER BY id DESC LIMIT ?);",
                [.int(Int64(maxItems))])
        }
    }

    // MARK: Reading

    /// Pinned first, then newest first. A search looks in the text of
    /// items that aren't secret only — typing a guess never finds a hidden one.
    package func recent(limit: Int, query: String = "") -> [ClipItem] {
        let query = query.trimmingCharacters(in: .whitespaces)
        let columns = "id, kind, text, app, app_name, pinned, secret, created_at"
        let item: (OpaquePointer) -> ClipItem = { row in
            ClipItem(
                id: sqlite3_column_int64(row, 0), kind: ClipKind(rawValue: Self.text(row, 1) ?? "") ?? .text, text: Self.text(row, 2) ?? "",
                app: Self.text(row, 3) ?? "", appName: Self.text(row, 4) ?? "", pinned: sqlite3_column_int64(row, 5) == 1,
                secret: sqlite3_column_int64(row, 6) == 1, createdAt: Date(timeIntervalSince1970: TimeInterval(sqlite3_column_int64(row, 7))))
        }
        if query.isEmpty {
            return rows("SELECT \(columns) FROM clips ORDER BY pinned DESC, id DESC LIMIT ?;", [.int(Int64(limit))], row: item)
        }
        let escaped = query.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "%", with: "\\%").replacingOccurrences(of: "_", with: "\\_")
        return rows(
            "SELECT \(columns) FROM clips WHERE secret=0 AND (text LIKE ? ESCAPE '\\' OR app_name LIKE ? ESCAPE '\\') ORDER BY pinned DESC, id DESC LIMIT ?;",
            [.text("%\(escaped)%"), .text("%\(escaped)%"), .int(Int64(limit))], row: item)
    }

    package func imageData(_ id: Int64) -> Data? {
        rows("SELECT image FROM clips WHERE id=?;", [.int(id)]) { row -> Data? in
            guard let bytes = sqlite3_column_blob(row, 0) else { return nil }
            return Data(bytes: bytes, count: Int(sqlite3_column_bytes(row, 0)))
        }.first ?? nil
    }

    package func count(secretOnly: Bool = false) -> Int {
        rows(secretOnly ? "SELECT COUNT(*) FROM clips WHERE secret=1;" : "SELECT COUNT(*) FROM clips;") { Int(sqlite3_column_int64($0, 0)) }.first ?? 0
    }

    // MARK: SQLite

    package enum Value {
        case text(String)
        case int(Int64)
        case blob(Data)
    }

    private func exec(_ sql: String) {
        guard let db else { return }
        sqlite3_exec(db, sql, nil, nil, nil)
    }

    /// Whether the last statement ran to its end.
    private var lastDone = false

    @discardableResult
    private func run(_ sql: String, _ values: [Value]) -> Bool {
        _ = rows(sql, values) { _ in () }
        return lastDone
    }

    private func rows<T>(_ sql: String, _ values: [Value] = [], row: (OpaquePointer) -> T) -> [T] {
        lastDone = false
        guard let db else { return [] }
        var prepared: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &prepared, nil) == SQLITE_OK, let statement = prepared else {
            sqlite3_finalize(prepared)
            return []
        }
        defer { sqlite3_finalize(statement) }
        // SQLITE_TRANSIENT: SQLite copies what is bound.
        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        for (index, value) in values.enumerated() {
            let place = Int32(index + 1)
            switch value {
            case .text(let text):
                // Its byte count: a NUL inside the text is kept.
                let bytes = Array(text.utf8) + [0]
                bytes.withUnsafeBufferPointer { buffer in
                    buffer.withMemoryRebound(to: CChar.self) { _ = sqlite3_bind_text(statement, place, $0.baseAddress, Int32(buffer.count - 1), transient) }
                }
            case .int(let number): sqlite3_bind_int64(statement, place, number)
            case .blob(let data):
                _ = data.withUnsafeBytes { sqlite3_bind_blob(statement, place, $0.baseAddress, Int32(data.count), transient) }
            }
        }
        var out: [T] = []
        var step = sqlite3_step(statement)
        while step == SQLITE_ROW {
            out.append(row(statement))
            step = sqlite3_step(statement)
        }
        lastDone = step == SQLITE_DONE
        return out
    }

    private static func text(_ row: OpaquePointer, _ column: Int32) -> String? {
        guard let bytes = sqlite3_column_text(row, column) else { return nil }
        return String(decoding: UnsafeBufferPointer(start: bytes, count: Int(sqlite3_column_bytes(row, column))), as: UTF8.self)
    }
}
