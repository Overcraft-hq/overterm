import Foundation

/// One checkpoint of a checkout (ERA-N2): the whole working tree as it was
/// — tracked, changed and untracked files alike, what `.gitignore` leaves
/// out left out — at an agent's turn's end, before Overterm typed a prompt
/// into its tab, or before a Restore. A commit in the checkout's store
/// (`Checkpoints`), never in the user's repository. Pure.
package struct Checkpoint: Equatable, Identifiable, Sendable {
    package enum Reason: String, Sendable {
        /// An agent's turn ended: it stopped working or waits for you.
        case turnEnded = "turn"
        /// Overterm is about to type into an agent's tab (Ask Agent, Ask
        /// Why, an Inbox reply…).
        case beforePrompt = "prompt"
        /// The checkout as it was before a Restore: that Restore undone.
        case beforeRestore = "restore"
    }

    /// The commit, in the store.
    package let id: String
    package let tree: String
    /// Its place among the checkout's: the ref's number, newest highest.
    package let sequence: Int
    package let date: Date
    package let reason: Reason
    /// Turns ended so far in this checkout, this one counted.
    package let turn: Int
    /// The agent whose turn or tab it was, by name.
    package let agent: String?

    package init(id: String, tree: String, sequence: Int, date: Date, reason: Reason, turn: Int, agent: String?) {
        self.id = id
        self.tree = tree
        self.sequence = sequence
        self.date = date
        self.reason = reason
        self.turn = turn
        self.agent = agent
    }

    /// "After turn 4", "Before a prompt", "Before Restore".
    package var title: String {
        switch reason {
        case .turnEnded: "After turn \(turn)"
        case .beforePrompt: "Before a prompt"
        case .beforeRestore: "Before Restore"
        }
    }

    /// "After turn 4 · Claude Code · 14:32" — today's by the time, an older
    /// one's with its day.
    package func label(now: Date = Date(), calendar: Calendar = .current) -> String {
        let time = DateFormatter()
        time.locale = Locale(identifier: "en_US_POSIX")
        time.timeZone = calendar.timeZone
        time.dateFormat = calendar.isDate(date, inSameDayAs: now) ? "HH:mm" : "d MMM HH:mm"
        return ([title] + [agent].compactMap { $0 } + [time.string(from: date)]).joined(separator: " · ")
    }

    // MARK: The commit's message

    /// The first line of every checkpoint's message.
    package static let subject = "Overterm checkpoint"

    /// What the commit says of itself: the reason, the turn, the agent.
    package static func message(reason: Reason, turn: Int, agent: String?) -> String {
        var lines = [subject, "", "Reason: \(reason.rawValue)", "Turn: \(turn)"]
        if let agent { lines.append("Agent: \(agent.replacingOccurrences(of: "\n", with: " "))") }
        return lines.joined(separator: "\n") + "\n"
    }

    /// `for-each-ref`'s format for `parse(refs:)`: fields split by 0x1f,
    /// records by 0x1e.
    package static let refFormat = "%(refname)%1f%(objectname)%1f%(tree)%1f%(creatordate:unix)%1f%(contents)%1e"

    /// The store's refs, newest first; a ref whose message isn't one of
    /// ours is left out.
    package static func parse(refs output: String) -> [Checkpoint] {
        var found: [Checkpoint] = []
        for record in output.split(separator: "\u{1e}") {
            let fields = record.split(separator: "\u{1f}", omittingEmptySubsequences: false).map {
                $0.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            guard fields.count == 5, let sequence = Int(fields[0].split(separator: "/").last ?? ""), !fields[1].isEmpty,
                let seconds = TimeInterval(fields[3])
            else { continue }
            var said: [String: String] = [:]
            let lines = fields[4].split(separator: "\n", omittingEmptySubsequences: false)
            guard lines.first.map(String.init) == subject else { continue }
            for line in lines.dropFirst() {
                guard let colon = line.firstIndex(of: ":") else { continue }
                said[String(line[..<colon])] = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            }
            guard let reason = said["Reason"].flatMap(Reason.init(rawValue:)) else { continue }
            found.append(
                Checkpoint(
                    id: fields[1], tree: fields[2], sequence: sequence, date: Date(timeIntervalSince1970: seconds), reason: reason,
                    turn: said["Turn"].flatMap(Int.init) ?? 0, agent: said["Agent"].flatMap { $0.isEmpty ? nil : $0 }))
        }
        return found.sorted { $0.sequence > $1.sequence }
    }

    /// The ref a checkpoint numbered `sequence` is kept under: padded, so
    /// the refs sort as they were taken.
    package static func ref(_ sequence: Int) -> String { "refs/checkpoints/" + String(format: "%08d", sequence) }

    /// Which checkpoint "Since Checkpoint" starts on: the newest whose tree
    /// isn't the checkout as it is now — right after a turn its own
    /// checkpoint is that, and the turn's changes are against the one
    /// before. The newest when every one is the same as now.
    package static func defaultPick(_ checkpoints: [Checkpoint], now tree: String?) -> Checkpoint? {
        checkpoints.first { $0.tree != tree } ?? checkpoints.first
    }

    /// Which to let go of: beyond the newest `keep`, and any older than
    /// `maxAge` but the newest one. Kept well under git's two weeks before
    /// it prunes what nothing reaches — the user's objects a checkpoint
    /// borrows may go then.
    package static func expired(_ checkpoints: [Checkpoint], keep: Int, maxAge: TimeInterval, now: Date = Date()) -> [Checkpoint] {
        let newestFirst = checkpoints.sorted { $0.sequence > $1.sequence }
        return newestFirst.enumerated().filter { index, checkpoint in
            index >= keep || (index > 0 && now.timeIntervalSince(checkpoint.date) > maxAge)
        }.map(\.element)
    }
}

/// What a checkpoint is taken of, bounded: a tree too big to read at an
/// agent's every turn is not checkpointed, and that is said. Pure.
package enum CheckpointCap {
    /// Files new or changed since the last checkpoint — every file, the
    /// first time — read at most.
    package static let maxFiles = 100_000
    /// Their bytes, at most.
    package static let maxBytes: Int64 = 1 << 30

    /// Why a checkpoint of `count` files of `bytes` isn't taken; nil when it is.
    package static func refusal(count: Int, bytes: Int64, maxFiles: Int = maxFiles, maxBytes: Int64 = maxBytes) -> String? {
        if count > maxFiles { return "Not taken: \(count) new or changed files, over the \(maxFiles) a checkpoint reads" }
        if bytes > maxBytes {
            return "Not taken: \(size(bytes)) of new or changed files, over the \(size(maxBytes)) a checkpoint reads"
        }
        return nil
    }

    /// "1.4 GB", "300 MB" — said the same in every locale.
    package static func size(_ bytes: Int64) -> String {
        let mb = Double(bytes) / 1_048_576
        if mb >= 1024 {
            let gb = mb / 1024
            return gb == gb.rounded() ? "\(Int(gb)) GB" : String(format: "%.1f GB", locale: Locale(identifier: "en_US_POSIX"), gb)
        }
        return "\(Int(mb.rounded())) MB"
    }
}

/// What a Restore does to the checkout: the files it writes back from the
/// checkpoint, and those it removes — made since, not in it. Pure.
package struct CheckpointRestorePlan: Equatable, Sendable {
    package var write: [String] = []
    package var remove: [String] = []
    /// Not in the checkpoint and left all the same: its own ignore files
    /// left them out, so they may have been there all along.
    package var left: [String] = []

    package init(write: [String] = [], remove: [String] = [], left: [String] = []) {
        self.write = write
        self.remove = remove
        self.left = left
    }

    /// `paths` left where they are.
    package mutating func leave(_ paths: Set<String>) {
        left += remove.filter(paths.contains)
        remove.removeAll(where: paths.contains)
    }

    /// From `git diff-tree --name-status --no-renames -z <now> <checkpoint>`.
    package init(nameStatusZ output: String) {
        for file in GitStatus.parse(nameStatusZ: output) {
            if file.kind == .deleted { remove.append(file.path) } else { write.append(file.path) }
        }
    }

    package var isEmpty: Bool { write.isEmpty && remove.isEmpty }

    /// What the Restore question lists, from "Since Checkpoint"'s files
    /// (the checkpoint against now): each file and what happens to it, at
    /// most `limit` lines and how many more. `left`: those that stay.
    package static func summary(_ files: [ChangedFile], left: Set<String> = [], limit: Int = 12) -> String {
        let lines = files.prefix(limit).map { file -> String in
            switch file.kind {
            case .added, .untracked:
                left.contains(file.path) ? "\(file.path) — left: it was ignored then" : "\(file.path) — removed"
            case .deleted: "\(file.path) — brought back"
            case .renamed: "\(file.path) — back to \(file.originalPath ?? file.path)"
            default: "\(file.path) — changed back"
            }
        }
        let more = files.count > limit ? ["and \(files.count - limit) more"] : []
        return (lines + more).joined(separator: "\n")
    }
}

extension Checkpoint {
    /// Whether `event` ends an agent's turn: it stopped working (its
    /// progress went away, failed or not) or it says it waits for you.
    /// Pure.
    package static func endsTurn(_ event: TerminalEvent, wasWorking: Bool, isWorking: Bool) -> Bool {
        switch event {
        case .progress: wasWorking && !isWorking
        case .notification: true
        default: false
        }
    }
}
