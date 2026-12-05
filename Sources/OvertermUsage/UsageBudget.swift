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

    /// Whether a tab is one a breach is about: a task's by its session id
    /// when the tab knows it, else by its agent and folder; the day's by
    /// any folder that spent today. Folders compare standardized, a
    /// subfolder counting under its folder. Pure.
    package static func concerns(
        _ breach: Breach, folder: String?, agent: Agent?, sessions: [String]
    ) -> Bool {
        if case .task(let provider, let session, _) = breach.kind {
            if sessions.contains(session) { return true }
            guard agent?.rawValue == provider.rawValue else { return false }
        }
        guard let folder else { return false }
        let mine = URL(fileURLWithPath: folder).standardizedFileURL.path
        return breach.folders.contains { spent in
            let theirs = URL(fileURLWithPath: spent).standardizedFileURL.path
            return mine == theirs || theirs.hasPrefix(mine.hasSuffix("/") ? mine : mine + "/")
        }
    }

    /// How far back a session's spend is counted: a task outlives a day,
    /// and a week of logs read backwards is still cheap.
    package static let taskWindow: TimeInterval = 7 * 86_400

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
        /// The folders the spend was made in, as the logs name them: the
        /// tabs whose agents work there are the ones marked.
        package let folders: [String]
        package let title: String
        package let body: String
        package var id: String { key }
    }

    /// "$12.40", "$0.83".
    package static func dollars(_ value: Double) -> String { String(format: "$%.2f", value) }

    /// The caps passed in `breakdown` (spend over at least the task window)
    /// that `sent` hasn't said yet.
    package func breaches(
        _ breakdown: UsageBreakdown, sent: Set<String> = [], now: Date = Date(), calendar: Calendar = .current, home: String = NSHomeDirectory()
    ) -> [Breach] {
        var found: [Breach] = []
        if let daily {
            let today = calendar.startOfDay(for: now)
            let spend = breakdown.byDay(from: today, to: now, calendar: calendar).last?.spend ?? UsageSpend()
            let day = Int(today.timeIntervalSince1970 / 86_400)
            let key = "day|\(day)|\(Self.dollars(daily))"
            if let spent = spend.dollars, spent >= daily, !sent.contains(key) {
                let folders = breakdown.entries.filter { entry in
                    entry.slices.contains { $0.key.hour >= UsageTailScanner.hour(of: today) && $0.value.total > 0 }
                }.compactMap(\.folder)
                found.append(
                    Breach(
                        kind: .day, key: key, spent: spent, limit: daily, unpriced: spend.unpriced, folders: Array(Set(folders)).sorted(),
                        title: "Agents today: ≈ \(Self.dollars(spent)), past your \(Self.dollars(daily)) a day",
                        body: Self.estimate(unpriced: spend.unpriced)))
            }
        }
        if let perTask {
            let groups = Dictionary(grouping: breakdown.entries) { "\($0.provider.rawValue):\($0.session)" }
            for (id, entries) in groups.sorted(by: { $0.key < $1.key }) {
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
                        unpriced: spend.unpriced, folders: folder.map { [$0] } ?? [],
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
