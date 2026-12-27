import Foundation
import SwiftUI

/// Tokens, as every provider counts them.
package struct UsageTokens: Equatable, Sendable {
    package var input = 0
    package var output = 0
    package var cacheRead = 0
    /// Written into a cache that lives five minutes, and one that lives an
    /// hour: they cost different money (`ModelPricing`).
    package var cacheWrite5m = 0
    package var cacheWrite1h = 0

    package init(input: Int = 0, output: Int = 0, cacheRead: Int = 0, cacheWrite5m: Int = 0, cacheWrite1h: Int = 0) {
        self.input = input
        self.output = output
        self.cacheRead = cacheRead
        self.cacheWrite5m = cacheWrite5m
        self.cacheWrite1h = cacheWrite1h
    }

    package var total: Int { input + output + cacheRead + cacheWrite5m + cacheWrite1h }

    package static func + (a: UsageTokens, b: UsageTokens) -> UsageTokens {
        UsageTokens(
            input: a.input + b.input, output: a.output + b.output, cacheRead: a.cacheRead + b.cacheRead,
            cacheWrite5m: a.cacheWrite5m + b.cacheWrite5m, cacheWrite1h: a.cacheWrite1h + b.cacheWrite1h)
    }

    /// What a running total grew by since `b`; never less than nothing.
    package static func - (a: UsageTokens, b: UsageTokens) -> UsageTokens {
        UsageTokens(
            input: max(0, a.input - b.input), output: max(0, a.output - b.output), cacheRead: max(0, a.cacheRead - b.cacheRead),
            cacheWrite5m: max(0, a.cacheWrite5m - b.cacheWrite5m), cacheWrite1h: max(0, a.cacheWrite1h - b.cacheWrite1h))
    }
}

/// One of a provider's quota windows: how much of it is gone, and when it
/// starts again.
package struct UsageMeter: Equatable, Sendable, Identifiable {
    /// "5-hour", "Weekly", "Extra usage".
    package let name: String
    /// 0…100, as the provider reports it.
    package let usedPercent: Double
    package let resetsAt: Date?
    /// The window you are inside right now — Claude's session, Codex's
    /// five hours. It is the one worth a glance in the strip: the weekly
    /// one moves slowly and you can do nothing about it today.
    package var isSession = false
    /// Set only where the provider gives money rather than a percentage.
    package var usedDollars: Double?
    package var limitDollars: Double?

    package var id: String { name }

    /// A window whose reset has passed: the percentage we have is from
    /// before it, so it says nothing about the one running now. Claude
    /// Code caches these figures and only refreshes them while it runs —
    /// eight hours old is normal.
    package func isSpent(_ now: Date = Date()) -> Bool { resetsAt.map { $0 <= now } ?? false }

    /// What the bar shows: nothing once the window has rolled over.
    package func fraction(_ now: Date = Date()) -> Double {
        isSpent(now) ? 0 : min(max(usedPercent / 100, 0), 1)
    }

    /// "90%", or "—" for a window that has started again.
    package func reading(_ now: Date = Date()) -> String {
        isSpent(now) ? "—" : "\(Int(usedPercent.rounded()))%"
    }

    /// "resets in 2 h 14 m", "rolled over", "resets in a moment".
    package func resets(_ now: Date = Date()) -> String {
        guard let resetsAt else { return "" }
        let seconds = resetsAt.timeIntervalSince(now)
        guard seconds > 0 else { return "rolled over" }
        let minutes = Int(seconds / 60)
        if minutes < 1 { return "resets in a moment" }
        if minutes < 60 { return "resets in \(minutes) m" }
        let hours = minutes / 60
        if hours < 24 { return "resets in \(hours) h\(minutes % 60 > 0 ? " \(minutes % 60) m" : "")" }
        return "resets in \(hours / 24) d\(hours % 24 > 0 ? " \(hours % 24) h" : "")"
    }

    /// What the gauge's value says aloud (AGT-U11): "90% used, near the
    /// limit, resets in 2 h" — the bar's length and colour in words; a
    /// window that has started again says so and gives no percentage.
    /// The meter's `name` is the gauge's label.
    package func spoken(_ now: Date = Date()) -> String {
        guard !isSpent(now) else { return "rolled over — no reading yet for the window running now" }
        var words = ["\(Int(usedPercent.rounded()))% used"]
        switch level(now) {
        case .spent: words.append("at the limit")
        case .close: words.append("near the limit")
        case .easy: break
        }
        let resets = resets(now)
        if !resets.isEmpty { words.append(resets) }
        return words.joined(separator: ", ")
    }

    /// How a meter reads as a warning: the chip and the bar take their
    /// colour from it.
    package enum Level { case easy, close, spent }

    package func level(_ now: Date = Date()) -> Level {
        if isSpent(now) { return .easy }
        if usedPercent >= 95 { return .spent }
        return usedPercent >= 80 ? .close : .easy
    }
}

/// What a provider's logs say was spent over a stretch of time.
package struct UsageSpend: Equatable, Sendable {
    package var tokens = UsageTokens()
    /// Nil where no model in the stretch has a price (then: tokens only,
    /// never a made-up number).
    package var dollars: Double?
    /// The models it came from, for the detail line.
    package var models: [String] = []
    /// Tokens from a model this build has no price for: shown, never
    /// guessed at.
    package var unpriced = 0

    /// Adds up what each model spent and prices what can be priced. A
    /// model with no rate in the table is counted in the tokens and left
    /// out of the money, and `unpriced` says how much was left out.
    package static func of(_ charges: [UsageCharge: UsageTokens]) -> UsageSpend {
        var spend = UsageSpend()
        for (charge, tokens) in charges {
            spend.tokens = spend.tokens + tokens
            if let cost = ModelPricing.cost(tokens, model: charge.model, isLong: charge.isLong) {
                spend.dollars = (spend.dollars ?? 0) + cost
            } else if tokens.total > 0 {
                spend.unpriced += tokens.total
            }
        }
        spend.models = Set(charges.filter { !$0.key.model.isEmpty && $0.value.total > 0 }.keys.map(\.model)).sorted()
        return spend
    }

    package static func + (a: UsageSpend, b: UsageSpend) -> UsageSpend {
        UsageSpend(
            tokens: a.tokens + b.tokens,
            dollars: a.dollars == nil && b.dollars == nil ? nil : (a.dollars ?? 0) + (b.dollars ?? 0),
            models: a.models + b.models.filter { !a.models.contains($0) }, unpriced: a.unpriced + b.unpriced)
    }
}

/// Everything the pane shows about one provider.
package struct UsageSnapshot: Equatable, Sendable, Identifiable {
    package let provider: Provider
    /// "plus", "max", "pro" — what the provider calls the plan, when it says.
    package var plan: String?
    package var meters: [UsageMeter] = []
    package var spend = UsageSpend()
    /// The same spend by log: its session and folder (AGT-N3).
    package var breakdown = UsageBreakdown()
    /// When the provider's own figures were taken. Nil when the numbers are
    /// ours, read from the logs just now.
    package var metersAsOf: Date?
    /// Why there is nothing to show, when there is nothing to show.
    package var note: String?

    package var id: String { provider.rawValue }

    /// Who is being counted. The two the app starts are read properly;
    /// the rest are here because they are on a lot of Macs and a pane
    /// that pretended they weren't would be lying by omission — they
    /// keep their usage on their own servers, and the row says so.
    package enum Provider: String, Sendable, CaseIterable {
        case claude, codex, cursor, copilot, gemini, antigravity

        package var name: String {
            switch self {
            // Claude's own figures count chat and the desktop app too,
            // not just Claude Code: the name has to be the account's.
            case .claude: "Claude"
            case .codex: "Codex"
            case .cursor: "Cursor"
            case .copilot: "GitHub Copilot"
            case .gemini: "Gemini"
            case .antigravity: "Antigravity"
            }
        }

        /// Its glyph in the pane. The two agents keep the ones their tabs
        /// already wear, so the same thing looks the same everywhere.
        package var symbol: String {
            switch self {
            case .claude: Agent.claude.symbol
            case .codex: Agent.codex.symbol
            case .cursor: "cursorarrow"
            case .copilot: "cpu"
            case .gemini: "diamond"
            case .antigravity: "arrow.up.forward"
            }
        }

        /// Its colour, near enough its own brand's to tell the rows apart
        /// at a glance without borrowing anybody's logo.
        package var tint: Color {
            switch self {
            case .claude: Color(red: 0.85, green: 0.47, blue: 0.34)
            case .codex: Color(red: 0.06, green: 0.64, blue: 0.50)
            case .cursor: Color(red: 0.35, green: 0.56, blue: 0.98)
            case .copilot: Color(red: 0.61, green: 0.45, blue: 0.93)
            case .gemini: Color(red: 0.27, green: 0.60, blue: 0.95)
            case .antigravity: Color(red: 0.93, green: 0.64, blue: 0.24)
            }
        }

        /// Where to look to know it is on this Mac. Nil for the two that
        /// are found by their own logs (`isPresent`), and for all of them
        /// in an isolated run — a scenario must not depend on what the
        /// person running it happens to have installed.
        package var home: URL? {
            guard !AppEnvironment.isIsolated else { return nil }
            let directory: String?
            switch self {
            case .claude, .codex: directory = nil
            case .cursor: directory = ".cursor"
            case .copilot: directory = ".copilot"
            case .gemini: directory = ".gemini"
            case .antigravity: directory = ".antigravity"
            }
            return directory.map { FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent($0) }
        }

        /// Why there are no numbers for it, for the ones there are none for.
        package var elsewhere: String {
            "Keeps its usage on its own servers — nothing to read on this Mac."
        }
    }

    /// Every window ended after these figures were written down: they say
    /// nothing about the ones running now, and only the agent itself can
    /// refresh them.
    package func isStale(_ now: Date = Date()) -> Bool {
        !meters.isEmpty && meters.allSatisfy { $0.isSpent(now) }
    }

    /// What the chip in the strip shows: the window you are in. Only
    /// when a provider reports no session window does the tightest of the
    /// others stand in for it.
    package func chipMeter(_ now: Date = Date()) -> UsageMeter? {
        let live = meters.filter { !$0.isSpent(now) }
        return live.first(where: \.isSession) ?? live.max { $0.usedPercent < $1.usedPercent }
    }
}

/// Which stretch of time the pane counts spend over.
package enum UsageScope: String, CaseIterable, Identifiable, Sendable {
    case today, week, month

    package var id: String { rawValue }

    package var title: String {
        switch self {
        case .today: "Today"
        case .week: "7 days"
        case .month: "30 days"
        }
    }

    /// The instant the stretch starts: midnight here for today, otherwise
    /// a round number of days back.
    package func start(_ now: Date = Date(), calendar: Calendar = .current) -> Date {
        switch self {
        case .today: calendar.startOfDay(for: now)
        case .week: now.addingTimeInterval(-7 * 86_400)
        case .month: now.addingTimeInterval(-30 * 86_400)
        }
    }
}
