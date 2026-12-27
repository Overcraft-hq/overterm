import Foundation

/// Spend caps (ERA-N5): Settings ▸ General ▸ Usage's budget a day and a
/// task — a task being one agent session —, in dollars at list prices.
/// Pure: what is past a cap, from what the agents' own logs say they
/// spent (`UsageBreakdown`, read backwards by `UsageTailScanner`), each
/// said once a day or a session. The numbers are an estimate and every
/// sentence says so; tokens with no price are named, never guessed at.
package struct UsageBudget: Equatable, Sendable {
    /// Dollars a day, every agent together; nil: no cap.
    package var daily: Double?
    /// Dollars a session; nil: no cap.
    package var perTask: Double?

    package init(daily: Double? = nil, perTask: Double? = nil) {
        self.daily = daily.flatMap { $0 > 0 ? $0 : nil }
        self.perTask = perTask.flatMap { $0 > 0 ? $0 : nil }
    }

    package var isSet: Bool { daily != nil || perTask != nil }

    /// Settings ▸ General ▸ Usage's, now.
    @MainActor package static var current: UsageBudget {
        UsageBudget(daily: Settings.shared.usageDayBudget, perTask: Settings.shared.usageTaskBudget)
    }

    /// Whether an agent is one of those that spent it: by its session
    /// where that is known — another one in the same folder isn't —, else
    /// by its folder. Folders compare standardized, a subfolder counting
    /// under its folder. Pure.
    package static func concerns(_ breach: Breach, agent: Agent, session: String?, folder: String?) -> Bool {
        breach.by.contains { spent in
            guard spent.provider.rawValue == agent.rawValue else { return false }
            if let session { return session == spent.session }
            guard let folder, let spentIn = spent.folder else { return false }
            let mine = URL(fileURLWithPath: folder).standardizedFileURL.path
            let theirs = URL(fileURLWithPath: spentIn).standardizedFileURL.path
            return mine == theirs || theirs.hasPrefix(mine.hasSuffix("/") ? mine : mine + "/")
        }
    }

    /// How far back a session's spend is counted: a task outlives a day,
    /// and a week of logs read backwards is still cheap.
    package static let taskWindow: TimeInterval = 7 * 86_400

    /// An agent's session, and the folder its log names.
    package struct Spender: Equatable, Hashable, Sendable {
        package let provider: UsageSnapshot.Provider
        package let session: String
        package let folder: String?
    }

    /// A cap passed.
    package struct Breach: Equatable, Sendable, Identifiable {
        package enum Kind: Equatable, Sendable {
            case day
            /// A session: whose, its id, the folder its log names.
            case task(provider: UsageSnapshot.Provider, session: String, folder: String?)
        }
        package let kind: Kind
        /// What was said is kept by it: the day and cap, or the session and cap.
        package let key: String
        package let spent: Double
        package let limit: Double
        /// Tokens it couldn't price, left out of `spent`.
        package let unpriced: Int
        /// Who spent it: the tabs with these agents are the ones marked.
        package let by: [Spender]
        package let title: String
        package let body: String
        package var id: String { key }
    }

    /// "$12.40", "$0.83".
    package static func dollars(_ value: Double) -> String { String(format: "$%.2f", value) }

    /// The caps passed in `breakdown` (spend over at least the task window)
    /// that `sent` hasn't said yet. A session that nobody went on with today
    /// is no news, however much it cost: `sent` is as old as the app's run,
    /// and each start said a week of them again.
    package func breaches(
        _ breakdown: UsageBreakdown, sent: Set<String> = [], now: Date = Date(), calendar: Calendar = .current, home: String = NSHomeDirectory()
    ) -> [Breach] {
        var found: [Breach] = []
        let today = calendar.startOfDay(for: now)
        func isTodays(_ entry: UsageBreakdown.Entry) -> Bool {
            entry.slices.contains { $0.key.hour >= UsageTailScanner.hour(of: today) && $0.value.total > 0 }
        }
        if let daily {
            let spend = breakdown.byDay(from: today, to: now, calendar: calendar).last?.spend ?? UsageSpend()
            // Its date: counted in UTC's days, two were one where the clocks change.
            let date = calendar.dateComponents([.year, .month, .day], from: today)
            let key = "day|\(date.year ?? 0)-\(date.month ?? 0)-\(date.day ?? 0)|\(Self.dollars(daily))"
            if let spent = spend.dollars, spent >= daily, !sent.contains(key) {
                var known: Set<Spender> = []
                let by = breakdown.entries.filter(isTodays).map { Spender(provider: $0.provider, session: $0.session, folder: $0.folder) }
                    .filter { known.insert($0).inserted }
                found.append(
                    Breach(
                        kind: .day, key: key, spent: spent, limit: daily, unpriced: spend.unpriced, by: by,
                        title: "Agents today: ≈ \(Self.dollars(spent)), past your \(Self.dollars(daily)) a day",
                        body: Self.estimate(unpriced: spend.unpriced)))
            }
        }
        if let perTask {
            let groups = Dictionary(grouping: breakdown.entries) { "\($0.provider.rawValue):\($0.session)" }
            for (id, entries) in groups.sorted(by: { $0.key < $1.key }) where entries.contains(where: isTodays) {
                let spend = UsageBreakdown(entries: entries).spend
                guard let spent = spend.dollars, spent >= perTask else { continue }
                let key = "task|\(id)|\(Self.dollars(perTask))"
                guard !sent.contains(key) else { continue }
                let first = entries[0]
                let folder = entries.compactMap(\.folder).first
                let place = folder.map { " in " + ($0 as NSString).lastPathComponent } ?? ""
                found.append(
                    Breach(
                        kind: .task(provider: first.provider, session: first.session, folder: folder), key: key, spent: spent, limit: perTask,
                        unpriced: spend.unpriced, by: [Spender(provider: first.provider, session: first.session, folder: folder)],
                        title: "\(first.provider.name) session\(place): ≈ \(Self.dollars(spent)), past your \(Self.dollars(perTask)) a task",
                        body: Self.estimate(unpriced: spend.unpriced)))
            }
        }
        return found
    }

    /// The line under every budget notice: what the number is.
    package static func estimate(unpriced: Int) -> String {
        var words = "An estimate at list API prices from the agent's own logs — not your bill."
        if unpriced > 0 { words += " \(TokenCount.text(unpriced)) tokens have no price here and aren't counted." }
        return words
    }

    /// A session's spend against the task cap, for Tab Info: "≈ $3.10 of
    /// your $10 a task". Nil with no cap or no price.
    package static func ofTask(_ spent: Double?, cap: Double?) -> String? {
        guard let spent, let cap, cap > 0 else { return nil }
        return "≈ \(dollars(spent)) of your \(dollars(cap)) a task" + (spent >= cap ? " — past it" : "")
    }
}
