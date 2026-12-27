import Foundation

/// What a stretch of the agents' logs spent, cut the ways the pane shows
/// it (AGT-N3): by day, by worktree, by session and by model. Pure: built
/// from what the tail scanner already added up a log at a time, so no log
/// is read twice for it.
package struct UsageBreakdown: Equatable, Sendable {
    /// One log's tokens in the stretch: a Claude Code transcript (or one of
    /// its subagents') or a Codex rollout.
    package struct Entry: Equatable, Sendable {
        package let provider: UsageSnapshot.Provider
        /// The session it belongs to: a subagent's transcript counts under
        /// the session that started it.
        package let session: String
        /// The folder the agent ran in, as its log says; nil when it
        /// doesn't.
        package let folder: String?
        /// Tokens by hour, and by what prices them.
        package let slices: [UsageSlice.Key: UsageTokens]

        package init(provider: UsageSnapshot.Provider, session: String, folder: String?, slices: [UsageSlice.Key: UsageTokens]) {
            self.provider = provider
            self.session = session
            self.folder = folder
            self.slices = slices
        }
    }

    package var entries: [Entry] = []

    package init(entries: [Entry] = []) {
        self.entries = entries
    }

    /// Everything in it, by model: what the card's total says.
    package var spend: UsageSpend { UsageSpend.of(Self.charges(entries)) }

    package var isEmpty: Bool { entries.allSatisfy { $0.slices.values.allSatisfy { $0.total == 0 } } }

    /// One row of a cut: what it is, what it spent, and when it last did.
    package struct Row: Equatable, Sendable, Identifiable {
        package let id: String
        package let title: String
        /// Under the title: the full folder, the session's worktree.
        package let detail: String?
        package let provider: UsageSnapshot.Provider?
        package let spend: UsageSpend
        package let last: Date?
    }

    /// The tokens of some entries by what prices them, from `start` on.
    private static func charges(_ entries: [Entry], from start: Date? = nil, to end: Date? = nil) -> [UsageCharge: UsageTokens] {
        var charges = [UsageCharge: UsageTokens]()
        for entry in entries {
            for (key, tokens) in entry.slices {
                if let start, key.hour < UsageTailScanner.hour(of: start) { continue }
                if let end, key.hour >= end { continue }
                charges[key.charge] = (charges[key.charge] ?? UsageTokens()) + tokens
            }
        }
        return charges
    }

    private static func last(_ entries: [Entry]) -> Date? {
        entries.flatMap(\.slices.keys).map(\.hour).max()
    }

    /// Money first, then tokens: what a list is ranked by.
    private static func ranked(_ rows: [Row]) -> [Row] {
        rows.filter { $0.spend.tokens.total > 0 }.sorted {
            let a = $0.spend.dollars ?? -1
            let b = $1.spend.dollars ?? -1
            return a != b ? a > b : $0.spend.tokens.total > $1.spend.tokens.total
        }
    }

    /// The worktree a folder belongs to: the deepest of `roots` it is in,
    /// else the folder itself. An agent started in a checkout's subfolder
    /// counts under its checkout.
    package static func root(of folder: String, in roots: [String]) -> String {
        let folder = folder.hasSuffix("/") && folder.count > 1 ? String(folder.dropLast()) : folder
        return roots.filter { folder == $0 || folder.hasPrefix($0.hasSuffix("/") ? $0 : $0 + "/") }.max { $0.count < $1.count } ?? folder
    }

    /// Spend by worktree, the most first. A log that names no folder is
    /// one row of its own, said so.
    package func byWorktree(roots: [String] = [], home: String = NSHomeDirectory()) -> [Row] {
        let groups = Dictionary(grouping: entries) { $0.folder.map { Self.root(of: $0, in: roots) } ?? "" }
        return Self.ranked(
            groups.map { folder, entries in
                Row(
                    id: "folder:" + folder, title: folder.isEmpty ? "No folder in its log" : (folder as NSString).lastPathComponent,
                    detail: folder.isEmpty ? nil : Self.tilde(folder, home: home), provider: nil, spend: UsageSpend.of(Self.charges(entries)),
                    last: Self.last(entries))
            })
    }

    /// Spend by session, the most first: a session's subagents in it.
    package func bySession(roots: [String] = [], home: String = NSHomeDirectory()) -> [Row] {
        let groups = Dictionary(grouping: entries) { "\($0.provider.rawValue):\($0.session)" }
        return Self.ranked(
            groups.map { id, entries in
                let first = entries[0]
                let folder = entries.compactMap(\.folder).first
                let short = first.session.count > 8 ? String(first.session.prefix(8)) : first.session
                return Row(
                    id: "session:" + id,
                    title: (folder.map { (Self.root(of: $0, in: roots) as NSString).lastPathComponent } ?? "No folder") + " · " + short,
                    detail: folder.map { Self.tilde($0, home: home) }, provider: first.provider, spend: UsageSpend.of(Self.charges(entries)),
                    last: Self.last(entries))
            })
    }

    /// Spend by model, the most first.
    package func byModel() -> [Row] {
        let charges = Self.charges(entries)
        return Self.ranked(
            Set(charges.keys.map(\.model)).map { model in
                Row(
                    id: "model:" + model, title: model.isEmpty ? "No model named" : ModelPricing.shortName(model),
                    detail: model.isEmpty ? nil : model, provider: nil, spend: UsageSpend.of(charges.filter { $0.key.model == model }),
                    last: Self.last(entries.filter { $0.slices.keys.contains { $0.model == model } }))
            })
    }

    /// One bar a day, oldest first, from `start`'s day to `now`'s: every
    /// day there, a day nothing was spent an empty bar.
    package func byDay(from start: Date, to now: Date = Date(), calendar: Calendar = .current) -> [Day] {
        var days: [Day] = []
        var day = calendar.startOfDay(for: start)
        var guardCount = 0
        while day <= now, guardCount < 400 {
            guardCount += 1
            guard let next = calendar.date(byAdding: .day, value: 1, to: day) else { break }
            days.append(Day(day: day, spend: UsageSpend.of(Self.charges(entries, from: max(day, start), to: next))))
            day = next
        }
        return days
    }

    package struct Day: Equatable, Sendable, Identifiable {
        package let day: Date
        package let spend: UsageSpend
        package var id: Date { day }

        /// What its bar measures: money where every token has a price,
        /// else tokens — never money for some days and tokens for others.
        package func value(inDollars: Bool) -> Double {
            inDollars ? (spend.dollars ?? 0) : Double(spend.tokens.total)
        }
    }

    /// Bars in money only when every day's tokens have a price.
    package static func barsInDollars(_ days: [Day]) -> Bool {
        days.allSatisfy { $0.spend.unpriced == 0 } && days.contains { $0.spend.dollars != nil }
    }

    package static func + (a: UsageBreakdown, b: UsageBreakdown) -> UsageBreakdown {
        UsageBreakdown(entries: a.entries + b.entries)
    }

    private static func tilde(_ path: String, home: String) -> String {
        path == home ? "~" : path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
    }
}

/// The ways the pane cuts the spend (AGT-N3).
package enum UsageCut: String, CaseIterable, Identifiable, Sendable {
    case day, worktree, session, model

    package var id: String { rawValue }

    package var title: String {
        switch self {
        case .day: "By day"
        case .worktree: "Worktree"
        case .session: "Session"
        case .model: "Model"
        }
    }

    /// The cuts a scope offers: a day has no days to compare.
    package static func offered(for scope: UsageScope) -> [UsageCut] {
        scope == .today ? [.worktree, .session, .model] : allCases
    }
}
