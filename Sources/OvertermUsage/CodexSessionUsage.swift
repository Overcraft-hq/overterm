import Foundation

/// What one Codex session has spent, for Tab Info's session section
/// (ACT-G4): read off its rollout's end, never forwards. Every turn ends
/// with a `token_count` whose `total_token_usage` is the session's running
/// total, so the last one is the whole session — one line, walked back to
/// (`CodexUsageSource.lastLine`). Its `rate_limits` are the quota as Codex
/// last heard it, kept with the line's time: they go stale, and a window
/// whose reset has passed says nothing (`UsageMeter.isSpent`).
package struct CodexSessionUsage: Equatable, Sendable {
    /// The rollout's session id (`UsageLogHeads.codexSession`).
    package var session: String
    /// The session's tokens, as `ModelPricing` counts them: the cached
    /// part taken out of the input (Codex counts it inside).
    package var tokens = UsageTokens()
    /// Reasoning tokens, already inside `output`: said, never added.
    package var reasoning = 0
    package var model: String?
    package var started: Date?
    /// The last `token_count`'s time: when the totals were written.
    package var lastActivity: Date?
    /// The quota windows the last `token_count` carried, as of `lastActivity`.
    package var meters: [UsageMeter] = []

    /// An estimate at list prices; nil where the model has no price
    /// (then tokens only, never a made-up number).
    package var dollars: Double? { model.flatMap { ModelPricing.cost(tokens, model: $0) } }

    private static let totalKey = UsageBytes.key(#""total_token_usage":{"#)
    private static let inputKey = UsageBytes.key(#""input_tokens":"#)
    private static let cachedKey = UsageBytes.key(#""cached_input_tokens":"#)
    private static let cacheWriteKey = UsageBytes.key(#""cache_write_input_tokens":"#)
    private static let outputKey = UsageBytes.key(#""output_tokens":"#)
    private static let reasoningKey = UsageBytes.key(#""reasoning_output_tokens":"#)
    private static let timestampKey = UsageBytes.key(#""timestamp":""#)

    /// The session's totals from a `token_count` line; nil for a line
    /// without them (an event that carried only the limits). Pure.
    package static func totals(in line: UnsafeRawBufferPointer) -> (tokens: UsageTokens, reasoning: Int)? {
        guard let at = UsageBytes.find(totalKey, in: line) else { return nil }
        var object = UnsafeRawBufferPointer(rebasing: line[(at + totalKey.count)...])
        // Only the object's own keys: `last_token_usage` repeats them.
        if let end = object.firstIndex(of: UInt8(ascii: "}")) { object = UnsafeRawBufferPointer(rebasing: object[..<end]) }
        let input = UsageBytes.int(after: inputKey, in: object)
        let cached = UsageBytes.int(after: cachedKey, in: object)
        let tokens = UsageTokens(
            input: max(0, input - cached), output: UsageBytes.int(after: outputKey, in: object), cacheRead: cached,
            cacheWrite5m: UsageBytes.int(after: cacheWriteKey, in: object), cacheWrite1h: 0)
        return (tokens, UsageBytes.int(after: reasoningKey, in: object))
    }

    /// A rollout's session, read: the last `token_count` with totals, the
    /// model and start from its head. Nil when it has none yet. Blocking:
    /// off the main thread.
    package static func read(_ file: URL) -> CodexSessionUsage? {
        guard
            let line = CodexUsageSource.lastLine(
                in: file, where: { UsageBytes.has(totalKey, in: $0) && UsageBytes.has(UsageBytes.key(#""token_count""#), in: $0) })
        else { return nil }
        return line.withUnsafeBytes { raw -> CodexSessionUsage? in
            guard let totals = totals(in: raw) else { return nil }
            var usage = CodexSessionUsage(session: UsageLogHeads.codexSession(of: file))
            usage.tokens = totals.tokens
            usage.reasoning = totals.reasoning
            usage.lastActivity = UsageBytes.timestamp(timestampKey, in: raw)
            usage.meters = CodexUsageSource.limits(in: raw)?.meters ?? []
            let head = Heads.shared.head(of: file)
            usage.model = head.model
            usage.started = head.started
            return usage
        }
    }

    /// A rollout's head never changes once written: its model and first
    /// time are kept by path, so a refresh every 3 s reads it once.
    private final class Heads: @unchecked Sendable {
        static let shared = Heads()
        private let lock = NSLock()
        private var known = RecentlyUsed<URL, (model: String?, started: Date?)>(capacity: 64)

        func head(of file: URL) -> (model: String?, started: Date?) {
            if let found = lock.withLock({ known[file] }) { return found }
            let model = CodexUsageSource.model(of: file)
            var started: Date?
            if let handle = try? FileHandle(forReadingFrom: file) {
                let first = autoreleasepool { handle.readData(ofLength: 64 << 10) }
                try? handle.close()
                started = first.withUnsafeBytes { raw in
                    UsageBytes.find(timestampKey, in: raw).flatMap { _ in
                        UsageBytes.string(after: timestampKey, in: raw).flatMap(UsageBytes.instant)
                    }
                }
            }
            // Only an answer is kept: a head still being written may name more.
            if model != nil { lock.withLock { known[file] = (model, started) } }
            return (model, started)
        }
    }
}
