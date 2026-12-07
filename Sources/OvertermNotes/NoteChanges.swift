import CryptoKit
import Foundation

/// What Overterm wrote into notes no editor had open — a task ticked from
/// the Tasks pane, a line added to today's note, the links a move wrote
/// again — kept so the last one can be undone (NOTE-N8): each note's text
/// before, and a hash of what Overterm wrote, never the vault's own copy.
/// An edit in a buffer is the editor's to undo, and isn't kept here.
package struct NoteChange: Codable, Equatable, Sendable {
    package struct File: Codable, Equatable, Sendable {
        /// Where the note is after the change, absolute.
        package var path: String
        package var before: String
        /// SHA-256 of what Overterm wrote: the note is put back only while it still says that.
        package var after: String

        package init(path: String, before: String, after: String) {
            self.path = path
            self.before = before
            self.after = NoteChange.hash(after)
        }
    }

    /// A note or folder moved: from, to — absolute.
    package struct Move: Codable, Equatable, Sendable {
        package var from: String
        package var to: String

        package init(from: String, to: String) {
            self.from = from
            self.to = to
        }
    }

    package var id = UUID().uuidString
    package var date = Date()
    /// What it was: "Ticked a task in Plan", "Moved Plan to Work".
    package var label: String
    package var vault: String
    package var files: [File]
    package var move: Move?

    package init(label: String, vault: URL, files: [File], move: Move? = nil, date: Date = Date()) {
        self.label = label
        self.vault = vault.path
        self.files = files
        self.move = move
        self.date = date
    }

    package static func hash(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    /// Why it can't be put back now — a note changed since, gone, or the
    /// moved one's old place taken — or nil. `read` reads a note's text now
    /// (nil: not there); `exists`, whether a path is there; `sameFile`,
    /// whether two paths are one file — a rename of case only is, on a
    /// disk that ignores case, its old name "taken" by itself.
    package func refusal(read: (String) -> String?, exists: (String) -> Bool, sameFile: (String, String) -> Bool = { _, _ in false }) -> String? {
        for file in files {
            let name = ((file.path as NSString).lastPathComponent as NSString).deletingPathExtension
            guard let now = read(file.path) else { return "“\(name)” isn't there any more." }
            if Self.hash(now) != file.after { return "“\(name)” changed after Overterm wrote it — putting it back would lose that." }
        }
        if let move {
            if !exists(move.to) { return "“\((move.to as NSString).lastPathComponent)” isn't where Overterm moved it any more." }
            if exists(move.from), !sameFile(move.from, move.to) {
                return "Something is at “\((move.from as NSString).lastPathComponent)”'s old place now."
            }
        }
        return nil
    }

    /// Where a file's text goes back to: under the move's old place when the move is undone too.
    package func restoredPath(of file: File) -> String {
        guard let move else { return file.path }
        if file.path == move.to { return move.from }
        if file.path.hasPrefix(move.to + "/") { return move.from + file.path.dropFirst(move.to.count) }
        return file.path
    }

    /// What is left to put back after a put back that stopped partway —
    /// the move undone (`moveUndone`) and `restored` written —: the other
    /// files, where they are now, under the same label and date; nil when
    /// nothing is. Kept in its place, so it can neither be put back twice
    /// nor stay refused for good.
    package func remainder(restored: [File], moveUndone: Bool) -> NoteChange? {
        let left = files.filter { !restored.contains($0) }.map { file in
            var file = file
            if moveUndone { file.path = restoredPath(of: file) }
            return file
        }
        let move = moveUndone ? nil : move
        guard !left.isEmpty || move != nil else { return nil }
        return NoteChange(label: label, vault: URL(fileURLWithPath: vault), files: left, move: move, date: date)
    }

    /// The question before it is undone: what, when, which notes.
    package func question(now: Date = Date()) -> String {
        let names = files.map { (($0.path as NSString).lastPathComponent as NSString).deletingPathExtension }
        var lines = ["\(label), \(Self.age(of: date, now: now))."]
        if let move { lines.append("Moved back to \((move.from as NSString).lastPathComponent).") }
        if !names.isEmpty {
            let shown = names.prefix(8).joined(separator: ", ") + (names.count > 8 ? " and \(names.count - 8) more" : "")
            lines.append((names.count == 1 ? "Its note goes back to what it said before: " : "These notes go back to what they said before: ") + shown + ".")
        }
        return lines.joined(separator: "\n")
    }

    package static func age(of date: Date, now: Date) -> String {
        let seconds = max(0, Int(now.timeIntervalSince(date)))
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(seconds / 60) min ago" }
        if seconds < 86_400 { return "\(seconds / 3600) h ago" }
        return "\(seconds / 86_400) d ago"
    }
}

/// The kept changes, in Overterm's support folder — never the vault —
/// one 0600 file each, the newest `keep` for at most `days`; only while
/// Settings ▸ Notes keeps them (`notes.keepChanges`), since each copy is a
/// note's text outside the vault.
package final class NoteChanges: @unchecked Sendable {
    package static let shared = NoteChanges(folder: AppEnvironment.supportDirectory.appendingPathComponent("NoteChanges", isDirectory: true))
    package static let keep = 20
    package static let days = 7.0

    private let folder: URL
    private let lock = NSLock()

    package init(folder: URL) { self.folder = folder }

    /// Kept, the oldest past the bounds swept.
    package func record(_ change: NoteChange) {
        guard !change.files.isEmpty || change.move != nil else { return }
        lock.lock()
        defer { lock.unlock() }
        let manager = FileManager.default
        try? manager.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(change) else { return }
        let url = folder.appendingPathComponent(Self.fileName(change))
        guard manager.createFile(atPath: url.path, contents: data, attributes: [.posixPermissions: 0o600]) else { return }
        sweepFiles(now: Date())
    }

    /// The newest kept change, if any.
    package func last() -> NoteChange? {
        lock.lock()
        defer { lock.unlock() }
        sweepFiles(now: Date())
        guard let newest = files().last, let data = try? Data(contentsOf: newest) else { return nil }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try? decoder.decode(NoteChange.self, from: data)
    }

    /// Forgotten: undone, or refused for good.
    package func forget(_ change: NoteChange) {
        lock.lock()
        defer { lock.unlock() }
        // By its id: the date read back from the file is whole seconds, its name's milliseconds.
        for url in files() where url.lastPathComponent.hasSuffix("-" + change.id + ".json") {
            try? FileManager.default.removeItem(at: url)
        }
    }

    /// Every one kept until `date` forgotten (the setting off at launch).
    package func forget(before date: Date) {
        lock.lock()
        defer { lock.unlock() }
        let cutoff = date.timeIntervalSince1970 * 1000
        for url in files() where (Double(url.lastPathComponent.prefix(13)) ?? 0) <= cutoff {
            try? FileManager.default.removeItem(at: url)
        }
    }

    /// Every one forgotten (the setting turned off).
    package func forgetAll() {
        lock.lock()
        defer { lock.unlock() }
        try? FileManager.default.removeItem(at: folder)
    }

    /// The expired swept now — older than `days` —, and the oldest past `keep`.
    package func sweep(now: Date = Date()) {
        lock.lock()
        defer { lock.unlock() }
        sweepFiles(now: now)
    }

    /// The hourly sweep, while the app runs.
    private var timer: DispatchSourceTimer?

    /// At launch, off the main thread: every copy kept before now forgotten
    /// when Settings no longer keeps them (`keeping` false) — one recorded
    /// after, the setting turned on meanwhile, stays —, else the expired
    /// swept; then the expired swept again every `interval` while the app
    /// runs — a copy a week old never waits for the next change to go.
    package func startSweeping(keeping: Bool, every interval: TimeInterval = 3600) {
        let queue = DispatchQueue(label: "overterm.note-changes.sweep", qos: .utility)
        let launch = Date()
        let first: @Sendable () -> Void = { [self] in
            if keeping { sweep() } else { forget(before: launch) }
        }
        queue.async(execute: first)
        let source = DispatchSource.makeTimerSource(queue: queue)
        source.schedule(deadline: .now() + interval, repeating: interval, leeway: .seconds(60))
        let tick: @Sendable () -> Void = { [weak self] in self?.sweep() }
        source.setEventHandler(handler: tick)
        lock.lock()
        timer?.cancel()
        timer = source
        lock.unlock()
        source.resume()
    }

    /// Sortable by name: the date first.
    private static func fileName(_ change: NoteChange) -> String {
        String(format: "%013.0f", change.date.timeIntervalSince1970 * 1000) + "-" + change.id + ".json"
    }

    private func files() -> [URL] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.filter { $0.hasSuffix(".json") }.sorted().map { folder.appendingPathComponent($0) }
    }

    private func sweepFiles(now: Date) {
        let all = files()
        let cutoff = now.addingTimeInterval(-Self.days * 86_400).timeIntervalSince1970 * 1000
        for (offset, url) in all.enumerated() {
            let stamp = Double(url.lastPathComponent.prefix(13)) ?? 0
            if offset < all.count - Self.keep || stamp < cutoff { try? FileManager.default.removeItem(at: url) }
        }
    }
}
