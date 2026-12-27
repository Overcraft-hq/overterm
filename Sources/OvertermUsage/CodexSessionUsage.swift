import Foundation

/// What one Codex session has spent, for Tab Info's session section
/// (ACT-G4): read off its rollout's end, never forwards. Every turn ends
/// with a `token_count` whose `total_token_usage` is the session's running
/// total, so the last one is the whole session — one line, walked back to
/// (`CodexUsageSource.lastLine`). What it cost isn't in it: a session may
/// change its model, so each turn is priced by its own (`UsageTailScanner`,
/// the file read once and then what it grew by). Its `rate_limits` are the
/// quota as Codex last heard it, kept with the line's time: they go stale,
/// and a window whose reset has passed says nothing (`UsageMeter.isSpent`).
/// A forked session's total goes on from its parent's, which is taken off.
package struct CodexSessionUsage: Equatable, Sendable {
    /// The rollout's session id (`UsageLogHeads.codexSession`).
    package var session: String
    /// The session's tokens, as `ModelPricing` counts them: what a cache
    /// had and what went into one taken out of the input (Codex counts them
    /// inside).
    package var tokens = UsageTokens()
    /// Reasoning tokens, already inside `output`: said, never added.
    package var reasoning = 0
    /// The model it runs now: the one named last.
    package var model: String?
    package var started: Date?
    /// The last `token_count`'s time: when the totals were written.
    package var lastActivity: Date?
    /// The quota windows the last `token_count` carried, as of `lastActivity`.
    package var meters: [UsageMeter] = []

    /// An estimate at list prices, each turn at its model's; nil where one
    /// of them has no price (then tokens only, never a made-up number).
    package var dollars: Double?

    private static let scanner = UsageTailScanner()
    private static let totalKey = UsageBytes.key(#""total_token_usage":{"#)
    private static let countKey = UsageBytes.key(#""token_count""#)
    private static let timestampKey = UsageBytes.key(#""timestamp":""#)

    /// A rollout's last `token_count` with totals, no later than `until`.
    private static func lastTotals(in file: URL, until: Date? = nil) -> Data? {
        CodexUsageSource.lastLine(in: file) { line in
            guard UsageBytes.has(totalKey, in: line), UsageBytes.has(countKey, in: line) else { return false }
            guard let until else { return true }
            return UsageBytes.timestamp(timestampKey, in: line).map { $0 <= until } ?? false
        }
    }

    /// A rollout's session, read: the last `token_count` with totals, what
    /// its turns cost, the start from its head. Nil when it has none of its
    /// own yet.
    /// Blocking: off the main thread.
    package static func read(_ file: URL) -> CodexSessionUsage? {
        guard let line = lastTotals(in: file) else { return nil }
        return line.withUnsafeBytes { raw -> CodexSessionUsage? in
            guard let totals = CodexUsageSource.totals(in: raw) else { return nil }
            let head = Heads.shared.head(of: file)
            var usage = CodexSessionUsage(session: UsageLogHeads.codexSession(of: file))
            usage.lastActivity = UsageBytes.timestamp(timestampKey, in: raw)
            if let copied = head.copiedUntil, let last = usage.lastActivity, last <= copied { return nil }
            usage.tokens = totals.tokens - head.parent
            usage.reasoning = max(0, totals.reasoning - head.parentReasoning)
            usage.meters = CodexUsageSource.limits(in: raw)?.meters ?? []
            usage.started = head.started
            let slices = CodexUsageSource.slices(
                of: file, head: CodexUsageSource.Head(model: head.model, copiedUntil: head.copiedUntil), since: Date(timeIntervalSince1970: 0),
                scanner: scanner)
            usage.model = scanner.model(of: file) ?? head.model
            let spend = UsageBreakdown(entries: [.init(provider: .codex, session: usage.session, folder: nil, slices: slices)]).spend
            usage.dollars = spend.unpriced == 0 ? spend.dollars : nil
            return usage
        }
    }

    /// What is known of a rollout from its beginning.
    private struct Head {
        var model: String?
        var started: Date?
        /// A fork's: until when its lines are its parent's, and what the
        /// running total was by then.
        var copiedUntil: Date?
        var parent = UsageTokens()
        var parentReasoning = 0
    }

    /// A rollout's head never changes once written: its model and first
    /// time are kept by path, so a refresh every 3 s reads it once.
    private final class Heads: @unchecked Sendable {
        static let shared = Heads()
        private let lock = NSLock()
        private var known = RecentlyUsed<URL, Head>(capacity: 64)

        func head(of file: URL) -> Head {
            if let found = lock.withLock({ known[file] }) { return found }
            let start = CodexUsageSource.head(of: file)
            var head = Head(model: start.model, copiedUntil: start.copiedUntil)
            if let copied = start.copiedUntil, let line = CodexSessionUsage.lastTotals(in: file, until: copied),
                let parent = line.withUnsafeBytes({ CodexUsageSource.totals(in: $0) })
            {
                (head.parent, head.parentReasoning) = (parent.tokens, parent.reasoning)
            }
            if let handle = try? FileHandle(forReadingFrom: file) {
                let first = autoreleasepool { handle.readData(ofLength: 64 << 10) }
                try? handle.close()
                head.started = first.withUnsafeBytes { raw in
                    UsageBytes.find(timestampKey, in: raw).flatMap { _ in
                        UsageBytes.string(after: timestampKey, in: raw).flatMap(UsageBytes.instant)
                    }
                }
            }
            // Only an answer is kept: a head still being written may name
            // more, and a fork may still be copying.
            if head.model != nil, (head.copiedUntil ?? .distantPast) < Date() { lock.withLock { known[file] = head } }
            return head
        }
    }
}
