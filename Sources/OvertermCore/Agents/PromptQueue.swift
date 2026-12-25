import Foundation

/// A pane's prompts waiting for its agent's turn to end (ERA-N4): typed
/// and sent one at a time, only when its own hooks say the turn is over
/// and nothing is asked (`AgentHookPane`, ERA-G2) — never guessed from the
/// screen. It holds at a waiting or failed mark, at a Terraform ask, while
/// paused, and is never kept for a pane pinned to a production context
/// (#104 rule 4). Pure.
///
/// A prompt may carry a time (#61, scheduled sends): not before it, and
/// optionally again every day. It is then only *eligible* — sent by the
/// same rules as any other, at the first moment nothing holds it. Prompts
/// without a time go in order past one whose time hasn't come.
package struct PromptQueue: Equatable, Sendable {
    package struct Item: Equatable, Sendable, Identifiable, Codable {
        package let id: UUID
        package var text: String
        package var schedule: Schedule?

        package init(id: UUID = UUID(), text: String, schedule: Schedule? = nil) {
            self.id = id
            self.text = text
            self.schedule = schedule
        }

        /// Whether it may go at `now`: no time, or its time has come.
        package func isDue(_ now: Date) -> Bool { schedule.map { $0.notBefore <= now } ?? true }
    }

    /// When a queued prompt may go.
    package struct Schedule: Equatable, Sendable, Codable {
        /// Not before this.
        package var notBefore: Date
        /// Again the next day at the same time once it has gone.
        package var daily: Bool

        package init(notBefore: Date, daily: Bool = false) {
            self.notBefore = notBefore
            self.daily = daily
        }
    }

    /// A scheduled prompt that went later than its time.
    package struct Late: Equatable, Sendable {
        package var text: String
        package var due: Date
        package var sentAt: Date
        /// The Mac was asleep at its time.
        package var afterSleep: Bool
    }

    package private(set) var items: [Item] = []
    /// Held by hand: nothing goes until resumed.
    package var paused = false
    /// When the last one was sent: none follows until its turn has begun
    /// and ended (the hooks' phase newer than this).
    package private(set) var sentAt: Date?
    /// The last scheduled prompt that went late, said in the queue's sheet.
    package private(set) var late: Late?
    /// Where the last one taken was, for `putBack`.
    private var takenIndex = 0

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
    /// How long after its time a scheduled prompt counts as late.
    package static let lateness: TimeInterval = 60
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
        /// Every prompt left has a time still to come: the first of them.
        case scheduled(Date)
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
        /// Overterm quits once the agents finish: nothing new begins.
        case quitting

        /// What the queue's line says.
        package var words: String {
            switch self {
            case .empty: "nothing queued"
            case .paused: "paused"
            case .scheduled(let at): "next at \(PromptQueue.when(at))"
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
            case .quitting: "held: Overterm quits when the agents finish"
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
        guard firstDue(now) != nil else { return nextScheduled(after: now).map { .scheduled($0) } ?? .empty }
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

    /// Where the first prompt that may go now is.
    package func firstDue(_ now: Date) -> Int? { items.firstIndex { $0.isDue(now) } }

    /// The earliest time still to come, if any prompt has one.
    package func nextScheduled(after now: Date) -> Date? {
        items.compactMap { $0.schedule?.notBefore }.filter { $0 > now }.min()
    }

    /// `id` given a time (or none): a daily one whose time today has
    /// passed is set to tomorrow's; a one-off in the past is due at once.
    package mutating func schedule(_ id: UUID, at time: Date?, daily: Bool = false, now: Date = Date(), calendar: Calendar = .current) {
        guard let at = items.firstIndex(where: { $0.id == id }) else { return }
        guard let time else { return items[at].schedule = nil }
        let start = daily && time <= now ? Self.nextDay(after: now, from: time, calendar: calendar) : time
        items[at].schedule = Schedule(notBefore: start, daily: daily)
    }

    /// `time`'s wall-clock time on the first day after which it is past
    /// `now` — a day at a time, so a summer-time change keeps 09:00 09:00.
    package static func nextDay(after now: Date, from time: Date, calendar: Calendar = .current) -> Date {
        var next = time
        var days = 0
        // Bounded: years asleep would still end.
        while next <= now, days < 4000, let later = calendar.date(byAdding: .day, value: 1, to: next) {
            next = later
            days += 1
        }
        return next > now ? next : now.addingTimeInterval(24 * 3600)
    }

    /// `item` back where it was taken from: it couldn't be typed after
    /// all. A daily one kept in place gets its own time back.
    package mutating func putBack(_ item: Item) {
        if let at = items.firstIndex(where: { $0.id == item.id }) {
            items[at] = item
        } else {
            items.insert(item, at: min(takenIndex, items.count))
        }
        sentAt = nil
    }

    /// The first one that may go taken off, to be typed and sent now — a
    /// daily one stays, set to its next day. `asleep`: when the Mac slept,
    /// to say why a late one was late.
    package mutating func take(now: Date = Date(), asleep: [DateInterval] = [], calendar: Calendar = .current) -> Item? {
        guard let at = firstDue(now) else { return nil }
        sentAt = now
        takenIndex = at
        let item = items[at]
        if let schedule = item.schedule {
            if now.timeIntervalSince(schedule.notBefore) > Self.lateness {
                late = Late(
                    text: item.text, due: schedule.notBefore, sentAt: now,
                    afterSleep: asleep.contains { $0.start <= schedule.notBefore && schedule.notBefore < $0.end })
            } else {
                late = nil
            }
        }
        if let schedule = item.schedule, schedule.daily {
            items[at].schedule?.notBefore = Self.nextDay(after: now, from: schedule.notBefore, calendar: calendar)
        } else {
            items.remove(at: at)
        }
        return item
    }

    /// What the session keeps: the prompts with a time, and whether it was
    /// paused; nil when none has one.
    package var saved: Saved? {
        let kept = items.filter { $0.schedule != nil }
        return kept.isEmpty ? nil : Saved(items: kept, paused: paused)
    }

    /// A pane's scheduled prompts as the session file keeps them.
    package struct Saved: Equatable, Sendable, Codable {
        package var items: [Item]
        package var paused: Bool

        package init(items: [Item], paused: Bool) {
            self.items = items
            self.paused = paused
        }
    }

    /// A queue brought back by the session: its prompts with a time (at
    /// most `capacity`), paused unless the pane resumes the agent it was
    /// for — never sent to whatever else starts there.
    package init(restoring saved: Saved, resumesAgent: Bool) {
        let kept = saved.items.compactMap { item -> Item? in
            guard let text = Self.clean(item.text, keepsLines: true), item.schedule != nil else { return nil }
            return Item(id: item.id, text: text, schedule: item.schedule)
        }
        self.init(items: Array(kept.prefix(Self.capacity)), paused: saved.paused || !resumesAgent)
    }

    /// A time as the queue says it: "09:00", "tomorrow 09:00", else with
    /// its date.
    package static func when(_ date: Date, now: Date = Date(), calendar: Calendar = .current, locale: Locale = .current) -> String {
        let time = DateFormatter()
        time.locale = locale
        time.calendar = calendar
        time.timeZone = calendar.timeZone
        time.dateStyle = .none
        time.timeStyle = .short
        let clock = time.string(from: date)
        if calendar.isDate(date, inSameDayAs: now) { return clock }
        if let tomorrow = calendar.date(byAdding: .day, value: 1, to: now), calendar.isDate(date, inSameDayAs: tomorrow) {
            return "tomorrow \(clock)"
        }
        let day = DateFormatter()
        day.locale = locale
        day.calendar = calendar
        day.timeZone = calendar.timeZone
        day.setLocalizedDateFormatFromTemplate("MMMd")
        return "\(day.string(from: date)) \(clock)"
    }
}
