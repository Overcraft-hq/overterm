import Foundation

/// A container's log as a follower reads it (`LogFollower`): the engine's
/// stream, its frames read and its lines parsed off the main actor; after
/// a time, from that second (`since` is whole seconds) — the follower
/// drops what it already has.
@MainActor
package final class DockerLogSource: LogSource {
    package let id: String
    /// Its compose service, in a project's merged logs.
    package let service: String?
    /// A TTY's output comes plain, the rest framed; the detail says, or
    /// the engine is asked once.
    package var tty: Bool?
    private let docker: DockerModel

    package init(id: String, service: String? = nil, tty: Bool? = nil, docker: DockerModel) {
        self.id = id
        self.service = service
        self.tty = tty
        self.docker = docker
    }

    package func follow(tail: Int, after: String?) async -> AsyncThrowingStream<[LogLine], any Error>? {
        guard let engine = docker.engine else { return nil }
        if tty == nil { tty = try? await engine.container(id).Config.Tty }
        // Stopped while that was read: no stream is opened after all.
        guard !Task.isCancelled else { return nil }
        let since = after.flatMap(LogFeed.seconds)
        let chunks = engine.logs(id, tty: tty ?? false, tail: since == nil ? tail : 1000, follow: true, since: since)
        return Self.lines(of: chunks, service: service, container: lineContainer)
    }

    /// One Load Older: the lines of this container older than `held` (its
    /// lines shown, oldest first — a run up to its log's end, as the
    /// follower read it), up to `wanted` of them. The daemon takes a
    /// request's last `tail` lines of the whole log before it cuts at
    /// `until`, so `until` can't ask for "the N before the oldest shown":
    /// the tail asked is what is held plus what is wanted, with no
    /// `until`, and the held ones are dropped (`older(_:than:)`). Fewer
    /// lines than that tail: the engine gave its whole log — the start.
    /// Lines written since the follower's last only make the answer longer,
    /// never a start said early. Not followed: the answer ends.
    package func lines(olderThan held: [LogLine], wanted: Int) async throws -> (lines: [LogLine], atStart: Bool) {
        guard let engine = docker.engine else { return ([], false) }
        if tty == nil { tty = try? await engine.container(id).Config.Tty }
        let tail = held.count + wanted
        var fetched: [LogLine] = []
        for try await lot in Self.lines(of: engine.logs(id, tty: tty ?? false, tail: tail, follow: false), service: service, container: lineContainer) {
            fetched += lot
        }
        return (Self.older(fetched, than: held), fetched.count < tail)
    }

    /// What its lines carry as their container: its ID in a project's
    /// merged logs (a service's replicas apart), nil in its own.
    private var lineContainer: String? { service == nil ? nil : id }

    /// `2026-10-27T10:00:00.123456789Z` → `1793095200.123456789`, the Unix
    /// time the engine's `until` takes, to the nanosecond. Nil when it is
    /// no time. Pure.
    package nonisolated static func until(_ stamp: String) -> String? {
        guard let seconds = LogFeed.seconds(stamp) else { return nil }
        guard let dot = stamp.range(of: #"\.\d+"#, options: .regularExpression) else { return String(seconds) }
        let digits = String(stamp[dot].dropFirst())
        return String(seconds) + "." + digits.padding(toLength: 9, withPad: "0", startingAt: 0)
    }

    /// What of `fetched` (an answer that may run past the oldest shown
    /// line, to the log's end) goes before `shown`: the lines older than its first, and those of that
    /// same time it doesn't show already (the same time and text, once
    /// each). All of them when nothing is shown. Pure.
    package nonisolated static func older(_ fetched: [LogLine], than shown: [LogLine]) -> [LogLine] {
        guard let first = shown.first?.timestamp.map(LogFeed.sortable) else { return fetched }
        var same = Array(shown.prefix { $0.timestamp.map(LogFeed.sortable) == first })
        var older: [LogLine] = []
        for line in fetched {
            let stamp = LogFeed.sortable(line.timestamp ?? "")
            if stamp > first { continue }
            if stamp == first, let at = same.firstIndex(of: line) {
                same.remove(at: at)
                continue
            }
            older.append(line)
        }
        return older
    }

    /// What Save As suggests: `ot-shop-web-1-20261104-153012.log`, the
    /// time it was saved, local. Pure.
    package nonisolated static func fileName(_ parts: [String], at date: Date = Date()) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        return String((parts + [formatter.string(from: date)]).joined(separator: "-").map { "/:\\".contains($0) ? "_" : $0 }) + ".log"
    }

    /// Ended by a restart whose start came first: followed again.
    package func followsAgain() async -> Bool {
        try? await Task.sleep(for: .milliseconds(300))
        guard !Task.isCancelled, let engine = docker.engine else { return false }
        return (try? await engine.container(id).State.Running) == true
    }

    /// `chunks` as lines — nonisolated, so parsed on the cooperative pool
    /// (JSON, nine patterns a line). Its consumer cancelled, the engine's
    /// stream is too.
    nonisolated private static func lines(
        of chunks: AsyncThrowingStream<[DockerLogChunk], any Error>, service: String?, container: String?
    ) -> AsyncThrowingStream<[LogLine], any Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    for try await piece in chunks {
                        continuation.yield(piece.flatMap { LogLine.lines(of: $0, timestamps: true, source: service, container: container) })
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
            continuation.onTermination = { @Sendable _ in task.cancel() }
        }
    }
}
