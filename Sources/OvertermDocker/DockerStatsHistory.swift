import Foundation

/// One read of a container's stats, and when.
package struct DockerStatsSample: Equatable, Sendable {
    package var time: Date
    package var usage: DockerUsage

    package init(time: Date, usage: DockerUsage) {
        self.time = time
        self.usage = usage
    }
}

/// A container's Stats tab, kept while its detail is open (DOCK-U12): a
/// sample a second for the last 15 minutes at most, and its charts —
/// CPU, memory against its limit, network and disk as rates — for
/// `Charts/`' `TimeChartView`. Read only while the tab shows; a gap while
/// it didn't is a break in the lines, never zero. Pure.
package struct DockerStatsHistory: Equatable, Sendable {
    /// How far back it keeps.
    package static let span: TimeInterval = 15 * 60
    /// At most this many samples, whatever their spacing.
    package static let cap = 1_000
    /// The narrowest window a chart shows, so a minute old one isn't a smear.
    package static let shortest: TimeInterval = 60
    /// Samples a second apart: further than two is a gap.
    package static let step: TimeInterval = 1

    package private(set) var samples: [DockerStatsSample] = []
    /// Changed at every sample: what a chart's plot is keyed by.
    package private(set) var version = 0

    package init() {}

    package var latest: DockerUsage? { samples.last?.usage }

    /// When the engine took `sample`: its `read`, to the nanosecond — the
    /// rates are timed by it, not by when Overterm got to it (a `top`
    /// awaited between two samples would bunch them). `now` when it has
    /// none, or the zero time a stopped container's says. Pure.
    package static func time(of sample: ContainerStatsSample, else now: Date) -> Date {
        // After 2000: Go's zero time (`0001-01-01T00:00:00Z`) is none.
        guard let read = sample.read, let seconds = LogFeed.seconds(read), seconds > 946_684_800 else { return now }
        var fraction = 0.0
        if let dot = read.range(of: #"\.\d+"#, options: .regularExpression) { fraction = Double("0" + String(read[dot])) ?? 0 }
        return Date(timeIntervalSince1970: Double(seconds) + fraction)
    }

    /// A sample: older ones past the span, or past the cap, go. One no
    /// later than the last (a clock moved back) starts again.
    package mutating func add(_ usage: DockerUsage, at time: Date) {
        if let last = samples.last, time <= last.time { samples.removeAll() }
        samples.append(DockerStatsSample(time: time, usage: usage))
        let oldest = time.addingTimeInterval(-Self.span)
        if let keep = samples.firstIndex(where: { $0.time >= oldest }), keep > 0 { samples.removeFirst(keep) }
        if samples.count > Self.cap { samples.removeFirst(samples.count - Self.cap) }
        version &+= 1
    }

    /// A counter's rate between each two samples, bytes a second: none
    /// across a gap or where the counter went back (a restart).
    package func rates(_ counter: (DockerUsage) -> Int) -> [TimeChartPoint] {
        guard samples.count > 1 else { return [] }
        var points: [TimeChartPoint] = []
        for index in 1..<samples.count {
            let before = samples[index - 1]
            let now = samples[index]
            let seconds = now.time.timeIntervalSince(before.time)
            let change = counter(now.usage) - counter(before.usage)
            guard seconds > 0, seconds <= 2 * Self.step + 1, change >= 0 else { continue }
            points.append(TimeChartPoint(time: now.time, value: Double(change) / seconds))
        }
        return points
    }

    /// The window shown: the samples kept, at least a minute, ending at the last.
    package var window: (start: Date, end: Date)? {
        guard let first = samples.first?.time, let last = samples.last?.time else { return nil }
        return (min(first, last.addingTimeInterval(-Self.shortest)), last)
    }

    /// Its four charts, named after the container (`container.<id>.<measure>`).
    package func charts(id: String) -> [TimeChartData] {
        guard let window else { return [] }
        let subject = "container." + String(id.prefix(12))
        func chart(_ measure: String, _ title: String, _ unit: TimeChartUnit, _ series: [TimeChartSeries]) -> TimeChartData {
            var data = TimeChartData(
                id: subject + "." + measure, title: title, unit: unit, series: series, start: window.start, end: window.end, step: Self.step,
                source: "sampled while shown", version: version)
            data.scope = "docker"
            return data
        }
        let cpu = samples.map { TimeChartPoint(time: $0.time, value: $0.usage.cpuPercent / 100) }
        let memory = samples.map { TimeChartPoint(time: $0.time, value: Double($0.usage.memoryBytes)) }
        var memorySeries = [TimeChartSeries(id: "usage", name: "used", points: memory)]
        if let limit = latest?.memoryLimit, limit > 0 {
            memorySeries.append(
                TimeChartSeries(id: "limit", name: "limit", role: .limit, points: samples.map { TimeChartPoint(time: $0.time, value: Double($0.usage.memoryLimit)) }))
        }
        return [
            chart("cpu", "CPU", .ratio, [TimeChartSeries(id: "usage", name: "CPU", points: cpu)]),
            chart("memory", "Memory", .bytes, memorySeries),
            chart(
                "network", "Network", .bytesPerSecond,
                [
                    TimeChartSeries(id: "in", name: "received", points: rates(\.networkIn)),
                    TimeChartSeries(id: "out", name: "sent", points: rates(\.networkOut)),
                ]),
            chart(
                "disk", "Disk", .bytesPerSecond,
                [
                    TimeChartSeries(id: "read", name: "read", points: rates(\.diskRead)),
                    TimeChartSeries(id: "write", name: "written", points: rates(\.diskWrite)),
                ]),
        ]
    }
}
