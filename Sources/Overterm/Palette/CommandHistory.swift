import Foundation

/// A command you have run, and how it went.
package struct HistoryEntry: Codable, Identifiable, Equatable {
    package var command: String
    /// Where it was run, for "this folder first".
    package var folder: String?
    package var exit: Int?
    package var seconds: Double?
    package var lastRun: Date
    package var runs: Int

    package var id: String { command }
    package var failed: Bool { (exit ?? 0) != 0 }

    /// "2 h ago", "yesterday" — coarse, like a stashed group's.
    package func ago(_ now: Date = Date()) -> String { TabGroup.stashedAgo(lastRun, now: now) }

    /// "exit 0 · 48 s", for the detail pane.
    package var outcome: String {
        var parts: [String] = []
        if let exit { parts.append("exit \(exit)") }
        if let seconds { parts.append(seconds < 10 ? String(format: "%.1f s", seconds) : "\(Int(seconds.rounded())) s") }
        return parts.joined(separator: " · ")
    }

    /// "1.2 s", "48 s", "3 min", "2 h" — how long it ran, for the History
    /// list (EDIT-N7); nil when nobody timed it (the shell's own file).
    package var duration: String? {
        guard let seconds, seconds >= 0 else { return nil }
        if seconds < 10 { return String(format: "%.1f s", seconds) }
        if seconds < 60 { return "\(Int(seconds.rounded())) s" }
        if seconds < 3600 { return "\(Int((seconds / 60).rounded())) min" }
        return "\(Int((seconds / 3600).rounded())) h"
    }
}

/// What the History list (EDIT-N7) narrows to: words in the command, only
/// those that failed, only those run in this checkout.
package struct HistoryFilter: Equatable, Sendable {
    package var text = ""
    package var failedOnly = false
    /// On by default: the same command means something else in another
    /// checkout, and the list is "what I ran here".
    package var thisCheckout = true

    package init(text: String = "", failedOnly: Bool = false, thisCheckout: Bool = true) {
        self.text = text
        self.failedOnly = failedOnly
        self.thisCheckout = thisCheckout
    }
}

/// What this machine has run, newest and nearest first.
///
/// Overterm had no command history at all: the palette knew actions, tabs,
/// worktrees and snippets, and the thing you most often want to run again
/// is the thing you ran an hour ago. The shell knows it, but only its own
/// — and only as a flat list with no folder, no exit code and no notion
/// of which of two similar commands worked.
///
/// So it is kept here, fed by the command ledger (which already records
/// every command with its exit, its duration and its folder) and seeded
/// once from the shell's own history file so it is not empty on day one.
@MainActor
package final class CommandHistory: ObservableObject {
    /// Past this the oldest go. Large enough to cover weeks, small enough
    /// to rank in a keystroke.
    package static nonisolated let limit = 2000

    @Published package private(set) var entries: [HistoryEntry] = []
    private let url: URL
    private var saving: Task<Void, Never>?

    package init(url: URL = AppEnvironment.supportDirectory.appendingPathComponent("history.json")) {
        self.url = url
        if let data = try? Data(contentsOf: url), let saved = try? JSONDecoder().decode([HistoryEntry].self, from: data) {
            // One an earlier version kept may hold a secret: it goes, and
            // the file is written again without it.
            entries = saved.filter { !Self.carriesSecret($0.command) }
            if entries.count != saved.count { scheduleSave() }
        } else {
            if FileManager.default.fileExists(atPath: url.path) { UnreadableFile.setAside(url) }
            // Never an isolated run's: what the person ran is theirs.
            entries = AppEnvironment.isIsolated ? [] : Self.fromShellHistory()
        }
    }

    /// A command that finished. The same command run again is the same
    /// entry, moved to the front with its new outcome — a list with
    /// `git status` in it forty times is not a history, it is a wall.
    /// Never one typed with a space first (the shells' own way to keep a
    /// line out of history), nor one that carries a secret (EDIT-G11).
    package func record(_ block: CommandBlock, folder: String?) {
        guard !block.command.hasPrefix(" ") else { return }
        let command = block.command.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !command.isEmpty, !CommandLedger.isPrompt(command, cwd: folder), !Self.carriesSecret(command) else { return }
        var next = entries
        let runs = (next.first { $0.command == command }?.runs ?? 0) + 1
        next.removeAll { $0.command == command }
        next.insert(
            HistoryEntry(
                command: command, folder: folder, exit: block.exit, seconds: block.seconds, lastRun: Date(),
                runs: runs), at: 0)
        if next.count > Self.limit { next.removeLast(next.count - Self.limit) }
        entries = next
        scheduleSave()
    }

    /// Whether `command` holds a secret the shared rules find: a flag's or
    /// an assignment's value (`mysql -pgizli`, `export TOKEN=…`,
    /// `--password x`), a URL's password, a bearer token or a key in a
    /// header (`curl -H 'Authorization: …'`). Such a line is never kept: a
    /// second copy of it in a file of Overterm's is one too many. Pure.
    package nonisolated static func carriesSecret(_ command: String) -> Bool {
        let words = ShellCommandLine.words(command)
        if Secrets.maskArguments(words) != words { return true }
        if Secrets.maskURLs(in: command) != command { return true }
        if Secrets.scrubCredentials(command) != command { return true }
        // A header with a secret's name, however it is quoted.
        return command.range(of: #"(?i)\b(authorization|cookie|x-api-key|api-key|private-token)\s*:"#, options: .regularExpression) != nil
    }

    /// Out of the history, kept so.
    package func forget(_ command: String) {
        guard entries.contains(where: { $0.command == command }) else { return }
        entries.removeAll { $0.command == command }
        scheduleSave()
    }

    /// All of it, gone — the shell's own history is left alone and not
    /// read again.
    package func clear() {
        entries = []
        scheduleSave()
    }

    /// What the palette shows for a query. Pure, because the ordering is
    /// the whole feature.
    package nonisolated static func rank(
        _ entries: [HistoryEntry], query: String, folder: String?, now: Date, limit: Int = 12
    ) -> [HistoryEntry] {
        let scored: [(HistoryEntry, Int)] = entries.compactMap { entry in
            guard let match = FuzzyMatch.score(query, in: entry.command) else { return nil }
            var score = match
            // This folder first: the same command means something different
            // in another checkout, and the one you want is nearly always here.
            if let folder, let its = entry.folder {
                if its == folder {
                    score += 4000
                } else if folder.hasPrefix(its) || its.hasPrefix(folder) {
                    score += 1500
                }
            }
            // Then recency, in whole hours so that today beats last week
            // without the last minute beating a better match.
            let hours = max(0, Int(now.timeIntervalSince(entry.lastRun) / 3600))
            score += max(0, 600 - hours * 4)
            score += min(entry.runs, 20) * 10
            return (entry, score)
        }
        return scored.sorted { $0.1 > $1.1 }.prefix(limit).map(\.0)
    }

    /// The History list (EDIT-N7): every entry `filter` lets through,
    /// newest first — ties (the shell's own file, all seeded at once) in
    /// the order they were kept. `checkout` is the folder "this checkout"
    /// means; with none, that filter lets everything through. Pure.
    package nonisolated static func browse(_ entries: [HistoryEntry], filter: HistoryFilter, checkout: String?) -> [HistoryEntry] {
        let words = filter.text.lowercased().split(separator: " ").map(String.init)
        let kept = entries.enumerated().filter { _, entry in
            if filter.failedOnly, !entry.failed { return false }
            if filter.thisCheckout, let checkout, !isInside(entry.folder, checkout) { return false }
            let command = entry.command.lowercased()
            return words.allSatisfy { command.contains($0) }
        }
        return kept.sorted { a, b in a.element.lastRun != b.element.lastRun ? a.element.lastRun > b.element.lastRun : a.offset < b.offset }
            .map(\.element)
    }

    /// Whether `folder` is `checkout` or below it — by whole components,
    /// so `/a/app-2` is not inside `/a/app`. No folder is inside nothing.
    package nonisolated static func isInside(_ folder: String?, _ checkout: String) -> Bool {
        guard let folder else { return false }
        let root = checkout.hasSuffix("/") && checkout.count > 1 ? String(checkout.dropLast()) : checkout
        return folder == root || folder.hasPrefix(root == "/" ? "/" : root + "/")
    }

    package func ranked(query: String, folder: String?, limit: Int = 12) -> [HistoryEntry] {
        Self.rank(entries, query: query, folder: folder, now: Date(), limit: limit)
    }

    // MARK: Seeding and saving

    /// The shell's own history, once, so the palette is useful before you
    /// have run anything in Overterm. No folders, no exit codes — that is
    /// all the file has.
    package nonisolated static func fromShellHistory(
        file: URL? = nil, now: Date = Date(), limit: Int = 2000
    ) -> [HistoryEntry] {
        let candidates =
            file.map { [$0] }
            ?? [
                ProcessInfo.processInfo.environment["HISTFILE"].map { URL(fileURLWithPath: $0) },
                FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".zsh_history"),
                FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".bash_history"),
            ].compactMap { $0 }
        guard let found = candidates.first(where: { FileManager.default.fileExists(atPath: $0.path) }),
            let data = try? Data(contentsOf: found)
        else { return [] }
        // zsh writes it latin-1-ish with metafied bytes; decoding lossily
        // is right here — a mangled character in an old command is better
        // than no history.
        let text = String(decoding: data, as: UTF8.self)
        var seen = Set<String>()
        var out: [HistoryEntry] = []
        // Newest last in the file, so walk it backwards.
        for line in text.components(separatedBy: "\n").reversed() {
            let command = Self.unextended(line)
            guard !command.isEmpty, command.count < 400, !carriesSecret(command), seen.insert(command).inserted else { continue }
            out.append(HistoryEntry(command: command, folder: nil, exit: nil, seconds: nil, lastRun: now, runs: 1))
            if out.count >= limit { break }
        }
        return out
    }

    /// `: 1699999999:0;git status` — zsh's extended format, when it is on.
    package nonisolated static func unextended(_ line: String) -> String {
        let line = line.trimmingCharacters(in: .whitespaces)
        guard line.hasPrefix(":"), let semicolon = line.firstIndex(of: ";") else { return line }
        return String(line[line.index(after: semicolon)...]).trimmingCharacters(in: .whitespaces)
    }

    /// Coalesced: a busy pane finishes a command a second, and this is a
    /// whole-file write.
    private func scheduleSave() {
        saving?.cancel()
        let snapshot = entries
        let url = url
        saving = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            await self?.write(snapshot, to: url)
        }
    }

    private func write(_ entries: [HistoryEntry], to url: URL) async {
        guard let data = try? JSONEncoder().encode(entries) else { return }
        try? FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    /// Saved now, for a test: what `scheduleSave` would write.
    package func saveNow() async {
        saving?.cancel()
        await write(entries, to: url)
    }
}
