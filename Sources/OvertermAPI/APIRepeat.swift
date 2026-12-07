import Foundation

/// Repeat… (API-N6): one request sent N times, so many at once, and what
/// its times came to — p50, p95, max — and which statuses came back.
/// Bounded (`maxCount`, `maxConcurrency`); sent as Send makes it, without
/// its scripts. Without a question only to this Mac or to an environment
/// that isn't production; production is asked, its name typed (API-G1).
package enum APIRepeat {
    package static let maxCount = 500
    package static let maxConcurrency = 16

    /// What was asked, within its bounds.
    package struct Plan: Equatable, Sendable {
        package var count: Int
        package var concurrency: Int

        package init(count: Int, concurrency: Int) {
            self.count = min(max(count, 1), APIRepeat.maxCount)
            self.concurrency = min(max(concurrency, 1), APIRepeat.maxConcurrency, self.count)
        }
    }

    /// One send's outcome: its time in milliseconds and its status, or why
    /// it failed.
    package struct Sample: Equatable, Sendable {
        package var milliseconds: Double
        package var status: Int?
        package var error: String?

        package init(milliseconds: Double, status: Int? = nil, error: String? = nil) {
            self.milliseconds = milliseconds
            self.status = status
            self.error = error
        }
    }

    /// What the samples came to.
    package struct Stats: Equatable, Sendable {
        package var count = 0
        package var answered = 0
        package var p50: Double?
        package var p95: Double?
        package var min: Double?
        package var max: Double?
        package var mean: Double?
        /// Status → how many, in order of status.
        package var statuses: [(status: Int, count: Int)] = []
        /// Error → how many, the most first.
        package var errors: [(error: String, count: Int)] = []
        /// Wall time, start to end, in milliseconds.
        package var wall: Double = 0

        package static func == (a: Stats, b: Stats) -> Bool {
            a.count == b.count && a.answered == b.answered && a.p50 == b.p50 && a.p95 == b.p95 && a.min == b.min && a.max == b.max
                && a.statuses.map(\.status) == b.statuses.map(\.status) && a.statuses.map(\.count) == b.statuses.map(\.count)
                && a.errors.map(\.error) == b.errors.map(\.error)
        }

        /// Requests a second over the wall time.
        package var rate: Double? { wall > 0 ? Double(count) / (wall / 1000) : nil }
    }

    /// The nearest-rank percentile `p` (0…100) of sorted `values`.
    package static func percentile(_ sorted: [Double], _ p: Double) -> Double? {
        guard !sorted.isEmpty else { return nil }
        let rank = Int((p / 100 * Double(sorted.count)).rounded(.up))
        return sorted[Swift.min(Swift.max(rank, 1), sorted.count) - 1]
    }

    /// The samples' statistics: times of those answered only — a refused
    /// connection's time says nothing of the server.
    package static func stats(_ samples: [Sample], wall: Double = 0) -> Stats {
        var stats = Stats()
        stats.count = samples.count
        stats.wall = wall
        let times = samples.filter { $0.status != nil }.map(\.milliseconds).sorted()
        stats.answered = times.count
        stats.p50 = percentile(times, 50)
        stats.p95 = percentile(times, 95)
        stats.min = times.first
        stats.max = times.last
        stats.mean = times.isEmpty ? nil : times.reduce(0, +) / Double(times.count)
        var statuses: [Int: Int] = [:]
        var errors: [String: Int] = [:]
        for sample in samples {
            if let status = sample.status { statuses[status, default: 0] += 1 }
            if let error = sample.error { errors[error, default: 0] += 1 }
        }
        stats.statuses = statuses.keys.sorted().map { ($0, statuses[$0] ?? 0) }
        stats.errors = errors.sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }.map { ($0.key, $0.value) }
        return stats
    }

    /// The stats as a person copies them.
    package static func summary(_ stats: Stats, request: String) -> String {
        func ms(_ value: Double?) -> String { value.map { APIResponse.formatDuration($0) } ?? "—" }
        var lines = ["\(request): \(stats.count) sent, \(stats.answered) answered"]
        lines.append("p50 \(ms(stats.p50)) · p95 \(ms(stats.p95)) · max \(ms(stats.max)) · min \(ms(stats.min)) · mean \(ms(stats.mean))")
        if let rate = stats.rate { lines.append(String(format: "%.1f requests a second over %@", rate, APIResponse.formatDuration(stats.wall))) }
        if !stats.statuses.isEmpty { lines.append("Statuses: " + stats.statuses.map { "\($0.status) ×\($0.count)" }.joined(separator: ", ")) }
        for error in stats.errors { lines.append("Failed ×\(error.count): \(error.error)") }
        return lines.joined(separator: "\n")
    }

    /// Whether `url` is this Mac: a loopback name or address.
    package static func isLoopback(_ url: URL) -> Bool {
        guard let host = url.host?.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]")) else { return false }
        return host == "localhost" || host.hasSuffix(".localhost") || host == "::1" || host.hasPrefix("127.")
    }

    /// Whether a repeat goes without a question: only reads to an
    /// environment that isn't production. Production is always asked — a
    /// loopback address may be a tunnel or a forward to it —, and a write
    /// is asked anywhere, this Mac too: N of them change N things.
    package static func goesUnasked(method: String, production: Bool) -> Bool {
        !production && APIEnvironmentClass.reads(method)
    }

    /// Sends `plan`'s request `repeatPlan.count` times, `concurrency` at
    /// once; `progress` is told how many have come back.
    package static func run(
        _ plan: APIRequestPlan, repeatPlan: Plan, client: APIClient, options: APIClient.Options,
        progress: @escaping @Sendable (Int) -> Void = { _ in }
    ) async -> (samples: [Sample], wall: Double) {
        let started = Date()
        let send: @Sendable () async -> Sample = {
            let start = Date()
            do {
                let response = try await client.send(plan, options: options)
                return Sample(milliseconds: Date().timeIntervalSince(start) * 1000, status: response.status)
            } catch {
                return Sample(milliseconds: Date().timeIntervalSince(start) * 1000, error: error.localizedDescription)
            }
        }
        let samples = await withTaskGroup(of: Sample.self, returning: [Sample].self) { group in
            var samples: [Sample] = []
            var launched = 0
            while launched < repeatPlan.concurrency {
                group.addTask(operation: send)
                launched += 1
            }
            for await sample in group {
                samples.append(sample)
                progress(samples.count)
                if Task.isCancelled {
                    group.cancelAll()
                } else if launched < repeatPlan.count {
                    group.addTask(operation: send)
                    launched += 1
                }
            }
            return samples
        }
        return (samples, Date().timeIntervalSince(started) * 1000)
    }
}
