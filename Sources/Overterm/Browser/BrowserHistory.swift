import Foundation

/// The browser's history, pure (browser, daily driver): what is recorded,
/// how a page ranks (frecency, as Firefox and Chrome rank), what a typed
/// text matches, the address field's inline completion, the History view's
/// days and Clear History's ranges. `BrowserHistoryStore` keeps it.
package enum BrowserHistory {
    /// One page as history keeps it: per profile, its latest title, how
    /// often and when it was visited.
    package struct Entry: Equatable, Sendable, Identifiable {
        package var id: Int64
        package var profile: String
        package var url: String
        package var title: String
        package var visitCount: Int
        package var typedCount: Int
        package var lastVisit: Date
        package var frecency: Double

        package init(
            id: Int64 = 0, profile: String = BrowserProfile.defaultID, url: String, title: String = "", visitCount: Int = 1, typedCount: Int = 0,
            lastVisit: Date, frecency: Double = 0
        ) {
            self.id = id
            self.profile = profile
            self.url = url
            self.title = title
            self.visitCount = visitCount
            self.typedCount = typedCount
            self.lastVisit = lastVisit
            self.frecency = frecency
        }

        /// What the address field and the rows show of it.
        package var bare: String { BrowserHistory.bare(url) }
        package var host: String { URL(string: url)?.host?.lowercased() ?? "" }
    }

    /// Whether a visit is recorded: the web's pages only, never a Private
    /// Page's, never one an agent drove, and only when history is on.
    package static func records(_ url: URL?, isPrivate: Bool, agentDriven: Bool, enabled: Bool = true) -> Bool {
        guard enabled, !isPrivate, !agentDriven, let scheme = url?.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return false }
        return BrowserAddressBook.visitable(url) != nil
    }

    /// The same page loading again within this many seconds (a title
    /// arriving, a redirect) is one visit.
    package static let revisitWindow: TimeInterval = 30

    // MARK: Frecency

    /// A visit's weight by its age, Firefox's buckets.
    package static func weight(age: TimeInterval) -> Double {
        switch age / 86_400 {
        case ..<4: 100
        case ..<14: 70
        case ..<31: 50
        case ..<90: 30
        default: 10
        }
    }

    /// A page's frecency from its latest visits (newest first, at most ten
    /// sampled), its visit count and how many of them were typed: the
    /// sampled weights' mean times the count, a typed visit worth double.
    package static func frecency(visits: [Date], visitCount: Int, typedCount: Int, now: Date) -> Double {
        let sample = visits.prefix(10)
        guard !sample.isEmpty else { return 0 }
        let mean = sample.map { weight(age: now.timeIntervalSince($0)) }.reduce(0, +) / Double(sample.count)
        let bonus = 1 + Double(min(typedCount, visitCount)) / Double(max(visitCount, 1))
        return mean * Double(max(visitCount, sample.count)) * bonus
    }

    /// The rank a result is sorted by now: its frecency, decayed by the time
    /// since its last visit — a page left for months sinks under one used today.
    package static func rank(_ entry: Entry, now: Date) -> Double {
        entry.frecency * weight(age: now.timeIntervalSince(entry.lastVisit)) / 100
    }

    // MARK: Matching

    /// An address without its scheme and `www.`, lowercased.
    package static func bare(_ url: String) -> String { BrowserAddressBook.bare(url) }

    /// What was typed, as words: lowercased, split at spaces.
    package static func words(_ typed: String) -> [String] {
        typed.lowercased().split(whereSeparator: { $0.isWhitespace }).map(String.init).filter { !$0.isEmpty }
    }

    /// Whether `entry` matches every word typed — each the start of a word
    /// in its title or address, or anywhere in its address.
    package static func matches(_ entry: Entry, words: [String]) -> Bool {
        guard !words.isEmpty else { return false }
        let address = entry.bare
        let starts = Set(tokens(entry.title) + tokens(entry.url))
        return words.allSatisfy { word in address.contains(word) || starts.contains { $0.hasPrefix(word) } }
    }

    /// A text's words for matching: letters and digits, lowercased.
    package static func tokens(_ text: String) -> [String] {
        text.lowercased().split(whereSeparator: { !($0.isLetter || $0.isNumber) }).map(String.init)
    }

    /// The FTS5 query for `words`: each a prefix, all of them.
    package static func ftsQuery(_ words: [String]) -> String? {
        let parts = words.flatMap(tokens).map { "\"\($0.replacingOccurrences(of: "\"", with: "", options: .literal))\"*" }
        return parts.isEmpty ? nil : parts.joined(separator: " AND ")
    }

    /// Ranked: by `rank`, typed prefix of the address first.
    package static func ranked(_ entries: [Entry], typed: String, now: Date, limit: Int) -> [Entry] {
        let words = words(typed)
        let prefix = typed.lowercased().trimmingCharacters(in: .whitespaces)
        return
            entries
            .filter { matches($0, words: words) }
            .sorted { a, b in
                let ap = !prefix.isEmpty && a.bare.hasPrefix(prefix)
                let bp = !prefix.isEmpty && b.bare.hasPrefix(prefix)
                if ap != bp { return ap }
                return rank(a, now: now) > rank(b, now: now)
            }
            .prefix(limit).map { $0 }
    }

    // MARK: Inline completion

    /// What the address field completes `typed` to, Safari's way: the rest
    /// of the best-ranked address that starts with what was typed — up to
    /// its host's end first, the whole address only when the typing already
    /// reaches past the host. Nil when none does, the typed text holds a
    /// space, or it is empty.
    package static func inlineCompletion(for typed: String, among entries: [Entry]) -> String? {
        let text = typed.lowercased()
        guard !text.isEmpty, !text.contains(" ") else { return nil }
        let bareTyped = bare(text)
        for entry in entries {
            let address = entry.bare
            guard address.hasPrefix(bareTyped), address.count > bareTyped.count else { continue }
            let hostEnd = address.firstIndex(of: "/") ?? address.endIndex
            let whole = address.distance(from: address.startIndex, to: hostEnd) <= bareTyped.count ? address : String(address[..<hostEnd])
            guard whole.count > bareTyped.count else { continue }
            // What was typed, as typed, then the rest.
            return typed + whole.dropFirst(bareTyped.count)
        }
        return nil
    }

    // MARK: Days and ranges

    /// The History view's groups: entries by the day of their last visit, newest first.
    package static func days(_ entries: [Entry], calendar: Calendar = .current) -> [(day: Date, entries: [Entry])] {
        let grouped = Dictionary(grouping: entries) { calendar.startOfDay(for: $0.lastVisit) }
        return grouped.keys.sorted(by: >).map { day in (day, grouped[day]!.sorted { $0.lastVisit > $1.lastVisit }) }
    }

    /// A day's header: Today, Yesterday, or the date.
    package static func dayTitle(_ day: Date, now: Date, calendar: Calendar = .current) -> String {
        if calendar.isDate(day, inSameDayAs: now) { return "Today" }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(day, inSameDayAs: yesterday) { return "Yesterday" }
        let format = DateFormatter()
        format.dateStyle = .full
        format.timeStyle = .none
        return format.string(from: day)
    }

    /// Clear History's ranges.
    package enum Range: String, CaseIterable, Sendable {
        case lastHour, today, all

        package var title: String {
            switch self {
            case .lastHour: "The Last Hour"
            case .today: "Today"
            case .all: "All History"
            }
        }

        /// Visits at or after this go; nil for all.
        package func start(now: Date, calendar: Calendar = .current) -> Date? {
            switch self {
            case .lastHour: now.addingTimeInterval(-3600)
            case .today: calendar.startOfDay(for: now)
            case .all: nil
            }
        }
    }

    /// Visits older than this go (`browser.historyDays`).
    package static func retentionCutoff(days: Int, now: Date) -> Date { now.addingTimeInterval(-Double(max(days, 1)) * 86_400) }
}
