import Foundation

/// A pane's prompts waiting for its agent's turn to end (ERA-N4): typed
/// and sent one at a time, only when its own hooks say the turn is over
/// and nothing is asked (`AgentHookPane`, ERA-G2) — never guessed from the
/// screen. It holds at a waiting or failed mark, at a Terraform ask, while
/// paused, and is never kept for a pane pinned to a production context
/// (#104 rule 4). Pure.
package struct PromptQueue: Equatable, Sendable {
    package struct Item: Equatable, Sendable, Identifiable {
        package let id: UUID
        package var text: String

        package init(id: UUID = UUID(), text: String) {
            self.id = id
            self.text = text
        }
    }

    package private(set) var items: [Item] = []
    /// Held by hand: nothing goes until resumed.
    package var paused = false
    /// When the last one was sent: none follows until its turn has begun
    /// and ended (the hooks' phase newer than this).
    package private(set) var sentAt: Date?

    package init(items: [Item] = [], paused: Bool = false) {
        self.items = items
        self.paused = paused
    }

    package var isEmpty: Bool { items.isEmpty }
    package var count: Int { items.count }

    /// The most a queue holds.
    package static let capacity = 20
    /// The longest prompt kept.
    package static let longest = 8000
    /// How long a turn must have been over before the next prompt goes:
    /// the agent's input is drawn again by then.
    package static let settle: TimeInterval = 1.5

    /// `text` at the end, one line of words (no control character but
    /// newlines, which go as spaces: a Return inside would send early);
    /// false when nothing is left of it or the queue is full.
    @discardableResult
    package mutating func add(_ text: String) -> Bool {
        guard let clean = Self.clean(text), items.count < Self.capacity else { return false }
        items.append(Item(text: clean))
        return true
    }

    /// Ask Agent's prompt queued as it would be typed (ERA-U7): its lines
    /// kept — it goes as one paste, where a newline doesn't send — and
    /// not cut, Ask Agent bounds it; other control characters dropped.
    @discardableResult
    package mutating func add(prompt text: String) -> Bool {
        guard let clean = Self.clean(text, keepsLines: true), items.count < Self.capacity else { return false }
        items.append(Item(text: clean))
        return true
    }

    package static func clean(_ text: String, keepsLines: Bool = false) -> String? {
        let words = text.unicodeScalars.map { scalar -> String in
            if scalar == "\n" || scalar == "\t" { return keepsLines ? String(scalar) : " " }
            if scalar == "\r" { return keepsLines ? "" : " " }
            return CharacterSet.controlCharacters.contains(scalar) ? "" : String(scalar)
        }.joined()
        let line = words.trimmingCharacters(in: keepsLines ? .whitespacesAndNewlines : .whitespaces)
        guard !line.isEmpty else { return nil }
        return keepsLines ? line : String(line.prefix(longest))
    }

    package mutating func remove(_ id: UUID) { items.removeAll { $0.id == id } }

    /// Moves an item `offset` places (−1 up, +1 down), within the list.
    package mutating func move(_ id: UUID, by offset: Int) {
        guard let at = items.firstIndex(where: { $0.id == id }) else { return }
        let to = min(max(at + offset, 0), items.count - 1)
        guard to != at else { return }
        let item = items.remove(at: at)
        items.insert(item, at: to)
    }

    package mutating func clear() { items.removeAll() }

    /// Why nothing goes now, or nil when the first one may.
    package enum Hold: Equatable, Sendable {
        case empty, paused
        /// No word from the agent's hooks: never sent on a guess.
        case noHooks
        case working
        case asking
        /// The tab waits for you, or its last turn failed.
        case waitsForYou, failed
        case terraformAsk
        case production
        /// The pane's input is locked by hand (TERM-N3).
        case locked
        /// Its turn just ended: a moment for its input to come back.
        case settling
        /// The last one sent hasn't begun its turn yet.
        case sent

        /// What the queue's line says.
        package var words: String {
            switch self {
            case .empty: "nothing queued"
            case .paused: "paused"
            case .noHooks: "waits for the agent's hooks — only Claude Code started from Overterm sends them"
            case .working: "waits for the turn to end"
            case .asking: "waits: the agent asks you something"
            case .waitsForYou: "waits for you"
            case .failed: "held: the last turn failed"
            case .terraformAsk: "held: a Terraform write is asked"
            case .production: "never sent to a pane pinned to production"
            case .locked: "held: the pane's input is locked"
            case .settling: "sending…"
            case .sent: "waits for the last one to start"
            }
        }
    }

    /// What the window knows of the pane now.
    package struct Facts: Equatable, Sendable {
        package var hook: AgentHookPane?
        package var mark: TabActivity.Mark = .none
        package var terraformAsk = false
        package var production = false
        package var locked = false

        package init(
            hook: AgentHookPane?, mark: TabActivity.Mark = .none, terraformAsk: Bool = false, production: Bool = false, locked: Bool = false
        ) {
            self.hook = hook
            self.mark = mark
            self.terraformAsk = terraformAsk
            self.production = production
            self.locked = locked
        }
    }

    /// Whether the first one goes now.
    package func hold(_ facts: Facts, now: Date = Date()) -> Hold? {
        if items.isEmpty { return .empty }
        if facts.production { return .production }
        if paused { return .paused }
        if facts.terraformAsk { return .terraformAsk }
        if facts.locked { return .locked }
        guard let hook = facts.hook else { return .noHooks }
        switch hook.phase {
        case .working: return .working
        case .asking: return .asking
        case .idle: break
        }
        if let sentAt, hook.since <= sentAt { return .sent }
        if facts.mark == .waiting { return .waitsForYou }
        if facts.mark == .failed { return .failed }
        if now.timeIntervalSince(hook.since) < Self.settle { return .settling }
        return nil
    }

    /// `item` back at the front: it couldn't be typed after all.
    package mutating func putBack(_ item: Item) {
        items.insert(item, at: 0)
        sentAt = nil
    }

    /// The first one taken off, to be typed and sent now.
    package mutating func take(now: Date = Date()) -> Item? {
        guard !items.isEmpty else { return nil }
        sentAt = now
        return items.removeFirst()
    }
}
