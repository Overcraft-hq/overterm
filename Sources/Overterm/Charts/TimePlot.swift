import CoreGraphics
import Foundation

// A chart's data and its geometry, pure (docs/design/kubernetes/metrics.md,
// 5.1, 5.2; shared since Activity's stage 4, D-21): `TimeChartData` is what a chart shows — its series with their
// roles, the window, the unit —, `TimePlot` what it draws at a size, built
// off the main thread, cached by `(data.version, size, hidden series)`.
// `TimeChartView` draws a plot's paths in one Canvas pass; the crosshair,
// the hovered points and the tooltip are `TimeChartOverlay`'s, which alone
// redraws while the mouse moves.

/// What a series is to its chart: usage is drawn as a line (a band when
/// stacked); the others are reference lines — dashed and stepped, never
/// more series —, each fixed in colour by meaning and told apart by its
/// own dash too, colour never the only cue (metrics.md, 5.2). A peak
/// band (C1's, a step's highest rate) is neither: a faint area behind the
/// usage, never stacked, never summed into it. A projection (V1's fill
/// forecast) is a reference drawn straight from the last point to where
/// the trend reaches at the right edge, dotted — never stepped.
package enum TimeChartRole: String, Sendable, CaseIterable {
    case usage, request, limit, allocatable, capacity, quota, guide, peak, projection

    package var isReference: Bool { self != .usage && self != .peak }

    /// The reference's dash: request [3,3], limit [6,2], allocatable and capacity [1,2], quota [6,2,1,2].
    package var dash: [CGFloat] {
        switch self {
        case .request: [3, 3]
        case .limit: [6, 2]
        case .allocatable, .capacity: [1, 2]
        case .quota: [6, 2, 1, 2]
        case .guide: [2, 4]
        case .projection: [1, 3]
        case .usage, .peak: []
        }
    }

    /// What the line is called at its right end and in the tooltip.
    package var label: String {
        switch self {
        case .request: "request"
        case .limit: "limit"
        case .allocatable: "allocatable"
        case .capacity: "capacity"
        case .quota: "quota"
        case .guide: "guide"
        case .peak: "peak"
        case .projection: "forecast"
        case .usage: "usage"
        }
    }
}

/// A chart's unit: how its values are said.
package enum TimeChartUnit: String, Sendable {
    /// CPU cores, said in millicores as kubectl top does (`750m`).
    case cores
    case bytes
    /// Bytes a second: a pod's network.
    case bytesPerSecond
    /// A fraction, said as a percent.
    case ratio
    case count
    /// A GPU's power draw.
    case watts
    /// A GPU's temperature.
    case celsius
    /// Events a second: a saved query's request rate (M8d).
    case perSecond
    /// A duration: a saved query's latency (M8d).
    case seconds

    package func format(_ value: Double) -> String {
        // A saved query's numbers are anyone's (a process's 2⁶⁴ virtual
        // memory): past Int's range, `Int(…)` traps, so they are said plainly.
        guard value.isFinite else { return value.isNaN ? "NaN" : value > 0 ? "+Inf" : "-Inf" }
        // Bytes are scaled to Ei first, so only far past that (or negative).
        let bytesLike = self == .bytes || self == .bytesPerSecond
        if bytesLike ? value <= -1e15 || value >= 1e33 : abs(value) >= 1e15 {
            let plain = String(format: "%.3g", self == .ratio ? value * 100 : value)
            switch self {
            case .ratio: return plain + "%"
            case .perSecond: return plain + "/s"
            case .seconds: return plain + " s"
            case .cores: return plain + " cores"
            case .bytes: return plain + " B"
            case .bytesPerSecond: return plain + " B/s"
            case .watts: return plain + " W"
            case .celsius: return plain + " °C"
            case .count: return plain
            }
        }
        return switch self {
        case .cores: KubeMetricsFormat.cpu(value)
        case .bytes: KubeVolumeFormat.bytes(value)
        case .bytesPerSecond: KubeVolumeFormat.bytes(value) + "/s"
        case .ratio: "\(Int((value * 100).rounded()))%"
        case .count: value == value.rounded() ? "\(Int(value))" : String(format: "%.1f", value)
        case .watts: value >= 100 ? "\(Int(value.rounded())) W" : String(format: "%.1f W", value)
        case .celsius: "\(Int(value.rounded())) °C"
        case .perSecond:
            abs(value) >= 1000 ? String(format: "%.1fk/s", value / 1000) : abs(value) >= 10 || value == value.rounded() ? "\(Int(value.rounded()))/s" : String(format: "%.2f/s", value)
        case .seconds:
            abs(value) >= 1
                ? String(format: abs(value) >= 10 ? "%.0f s" : "%.2f s", value)
                : abs(value) >= 0.001 ? "\(Int((value * 1000).rounded())) ms" : value == 0 ? "0 s" : "\(Int((value * 1_000_000).rounded())) µs"
        }
    }

    /// The axis's top when every value is zero.
    package var emptyTop: Double {
        switch self {
        case .cores: 0.1
        case .bytes: 1_048_576
        case .bytesPerSecond: 1024
        case .ratio: 1
        case .count: 1
        case .watts, .celsius: 100
        case .perSecond, .seconds: 1
        }
    }
}

/// A stretch marked across a chart's plot — a node's pressure or its
/// cordon (K5), an HPA's ScalingLimited (H1): a faint band, hover saying it.
package struct TimeChartBand: Equatable, Sendable, Identifiable {
    package var id: String
    package var title: String
    package var start: Date
    package var end: Date

    package init(id: String, title: String, start: Date, end: Date) {
        self.id = id
        self.title = title
        self.start = start
        self.end = end
    }
}

/// One point of a series: Kubernetes' answers' (`KubeSeriesPoint`) and
/// Activity's history's alike.
package struct TimeChartPoint: Equatable, Sendable {
    package var time: Date
    package var value: Double

    package init(time: Date, value: Double) {
        self.time = time
        self.value = value
    }
}

/// One series: its points in time order, broken where they are more than
/// two steps apart.
package struct TimeChartSeries: Equatable, Sendable, Identifiable {
    package var id: String
    package var name: String
    package var role: TimeChartRole = .usage
    package var points: [TimeChartPoint]
    /// The points that start again after a break their source recorded
    /// (`KubeUsageRing`'s): a run ends before each, whatever the step.
    package var breaks: Set<Date> = []
    /// Hidden until its legend item is clicked (C2's RSS): never in the
    /// chart's totals.
    package var offByDefault = false

    package init(id: String, name: String, role: TimeChartRole = .usage, points: [TimeChartPoint], breaks: Set<Date> = [], offByDefault: Bool = false) {
        self.id = id
        self.name = name
        self.role = role
        self.points = points
        self.breaks = breaks
        self.offByDefault = offByDefault
    }
}

/// What one chart shows: its series over a window, in one unit.
package struct TimeChartData: Equatable, Sendable {
    /// The chart's identifier part: `<scope>.chart.<id>` (`<subject>.<measure>`,
    /// the subject naming its object: `cluster`, `pod.shop.web-8k2`, `volume.shop.data-db-0`).
    package var id: String
    package var title: String
    package var unit: TimeChartUnit
    package var series: [TimeChartSeries]
    package var start: Date
    package var end: Date
    /// The points' spacing: two points further apart than two steps are a gap.
    package var step: TimeInterval
    /// Usage series stacked, cumulative in legend order.
    package var stacked = false
    /// Where the numbers come from, as the caption and the dump say it.
    package var source = ""
    package var tier: String?
    /// Changed by whoever makes the data whenever it changes: what the plot cache is keyed by.
    package var version = 0
    /// The moments marked on it, oldest first.
    package var markers: [KubeChartMarker] = []
    /// Its series' breaks are marked (`breaks`): the step only spaces
    /// the points, it splits no run — the source's rule is the one.
    package var breaksMarked = false
    /// Stretches marked across it, oldest first.
    package var bands: [TimeChartBand] = []
    /// Its usage lines are counts that hold until the next reading (replicas, pods): drawn stepped.
    package var stepped = false
    /// Markers in the window past `KubeChartMarkers.cap`, the oldest: "+N earlier" at the left edge.
    package var earlierMarkers = 0
    /// What the legend says of the markers: "events: last hour".
    package var markerNote: String?
    /// The queries a Prometheus chart was drawn from, as sent: what "Copy
    /// PromQL" gives (`KubeChartExport`); none for a sampled one.
    package var queries: [KubeChartQuery] = []
    /// The feature whose chart it is: its identifier's first part —
    /// `kubernetes`, `activity`.
    package var scope = "kubernetes"

    package init(
        id: String, title: String, unit: TimeChartUnit, series: [TimeChartSeries], start: Date, end: Date, step: TimeInterval, stacked: Bool = false, source: String = "", tier: String? = nil,
        version: Int = 0, markers: [KubeChartMarker] = [], breaksMarked: Bool = false, bands: [TimeChartBand] = [], stepped: Bool = false, earlierMarkers: Int = 0, markerNote: String? = nil,
        queries: [KubeChartQuery] = [], scope: String = "kubernetes"
    ) {
        self.id = id
        self.title = title
        self.unit = unit
        self.series = series
        self.start = start
        self.end = end
        self.step = step
        self.stacked = stacked
        self.source = source
        self.tier = tier
        self.version = version
        self.markers = markers
        self.breaksMarked = breaksMarked
        self.bands = bands
        self.stepped = stepped
        self.earlierMarkers = earlierMarkers
        self.markerNote = markerNote
        self.queries = queries
        self.scope = scope
    }

    package var identifier: String { scope + ".chart." + id }
    /// The markers inside the window: the ones drawn.
    package var shownMarkers: [KubeChartMarker] { markers.filter { $0.time >= start && $0.time <= end } }
    package var usage: [TimeChartSeries] { series.filter { $0.role == .usage } }
    /// Its peak bands (C1's): drawn behind the usage, in the legend beside it.
    package var peaks: [TimeChartSeries] { series.filter { $0.role == .peak } }
    /// What the legend lists: the usage, then the peaks.
    package var legendSeries: [TimeChartSeries] { usage + peaks }
    /// The series hidden until clicked.
    package var hiddenByDefault: Set<String> { Set(series.filter(\.offByDefault).map(\.id)) }
    package var references: [TimeChartSeries] { series.filter(\.role.isReference) }
}

/// An immutable path, handed from the queue that built it to the main thread.
package struct TimePlotPath: @unchecked Sendable {
    package let cgPath: CGPath
}

/// A chart's geometry at one size: the scales, the ticks, a path per series
/// and per stacked band, the reference steps and the points hover searches.
/// Pure; built off the main thread (`TimeChartState`).
package struct TimePlot: Sendable {
    package struct Key: Hashable, Sendable {
        package var version: Int
        package var width: Int
        package var height: Int
        package var hidden: Set<String>
        package var hideReferences: Bool

        package init(version: Int, width: Int, height: Int, hidden: Set<String>, hideReferences: Bool) {
            self.version = version
            self.width = width
            self.height = height
            self.hidden = hidden
            self.hideReferences = hideReferences
        }
    }

    package struct Line: Sendable {
        package var id: String
        package var name: String
        package var role: TimeChartRole
        /// Its place in the palette (usage series, in legend order).
        package var colour: Int
        package var stroke: TimePlotPath
        package var fill: TimePlotPath?
        package var points: Int
    }

    package struct Reference: Sendable {
        package var id: String
        package var name: String
        package var role: TimeChartRole
        package var stroke: TimePlotPath
        package var last: Double
        /// Where its label sits: the line's right end.
        package var labelAt: CGPoint
        /// What its label says — `allocatable = capacity` for lines that
        /// coincide, the first of them; empty for the others — and its
        /// text's centre: above the line (under it at the very top), moved
        /// down past a neighbour's (`labelled`).
        package var label = ""
        package var labelY: CGFloat = 0
    }

    /// The height a reference's label takes, so that two never overlap.
    package static let labelHeight: CGFloat = 12

    /// The right-end labels laid out: lines at the same height said once
    /// (`allocatable = capacity`), each label above its line or under it
    /// at the top, then pushed down past the one above it — never drawn
    /// over another. A projection's (labelled where it ends) keeps its own.
    package static func labelled(_ references: [Reference], frame: CGRect) -> [Reference] {
        var references = references
        for index in references.indices {
            let y = references[index].labelAt.y
            references[index].label = references[index].name
            references[index].labelY = y < 16 ? y + 7 : y - 7
        }
        let right = references.indices.filter { references[$0].role != .projection && references[$0].labelAt.x >= frame.maxX - 1 }
            .sorted { (references[$0].labelAt.y, references[$0].id) < (references[$1].labelAt.y, references[$1].id) }
        var shown: [Int] = []
        for index in right {
            if let first = shown.last, abs(references[first].labelAt.y - references[index].labelAt.y) < 0.5 {
                references[first].label += " = " + references[index].name
                references[index].label = ""
                continue
            }
            if let above = shown.last, references[index].labelY - references[above].labelY < labelHeight {
                references[index].labelY = references[above].labelY + labelHeight
            }
            shown.append(index)
        }
        return references
    }

    /// A band where it is drawn.
    package struct Band: Sendable {
        package var band: TimeChartBand
        package var minX: CGFloat
        package var maxX: CGFloat
    }

    /// A marker where it is drawn.
    package struct Marker: Sendable {
        package var marker: KubeChartMarker
        package var x: CGFloat
    }

    /// One series' values as hover reads them, in time order.
    package struct Track: Sendable {
        package var id: String
        package var name: String
        package var role: TimeChartRole
        package var colour: Int
        package var times: [Double]
        package var values: [Double]
    }

    package static let gutter: CGFloat = 44
    package static let topInset: CGFloat = 8
    package static let rightInset: CGFloat = 4

    package var key: Key
    package var size: CGSize
    /// Where the lines are drawn, inside `size`; the gutter on its left holds the y labels.
    package var frame: CGRect
    package var start: Date
    package var end: Date
    package var unit: TimeChartUnit
    package var top: Double
    package var yTicks: [Double]
    package var timeTicks: [Date]
    package var lines: [Line]
    /// Peak bands: an area from 0 to each step's highest, behind the lines.
    package var peaks: [Line]
    package var references: [Reference]
    package var tracks: [Track]
    package var markers: [Marker]
    package var bands: [Band]
    package var stacked: Bool

    package var pointCount: Int { lines.reduce(0) { $0 + $1.points } }

    // MARK: Building

    package init(_ data: TimeChartData, size: CGSize, hidden: Set<String> = [], hideReferences: Bool = false, timeZone: TimeZone = .current) {
        key = Key(version: data.version, width: Int(size.width.rounded()), height: Int(size.height.rounded()), hidden: hidden, hideReferences: hideReferences)
        self.size = size
        frame = CGRect(
            x: Self.gutter, y: Self.topInset, width: max(1, size.width - Self.gutter - Self.rightInset),
            height: max(1, size.height - Self.topInset))
        start = data.start
        end = max(data.end, data.start.addingTimeInterval(1))
        unit = data.unit
        stacked = data.stacked
        let usage = data.usage
        let colours = Dictionary(uniqueKeysWithValues: data.legendSeries.enumerated().map { ($1.id, $0) })
        let peakSeries = data.peaks.filter { !hidden.contains($0.id) }
        let shown = usage.filter { !hidden.contains($0.id) }
        let references = hideReferences ? [] : data.references.filter { !hidden.contains($0.id) }
        let columns = max(2, Int(frame.width.rounded()))
        let startTime = start.timeIntervalSince1970
        let span = end.timeIntervalSince1970 - startTime

        // The values drawn: each series' own, or stacked — each band's top is the sum of those under it.
        var drawn: [(series: TimeChartSeries, lower: [Double]?, upper: [TimeChartPoint])] = []
        if data.stacked {
            var below: [Double: Double] = [:]
            for series in shown {
                var lower: [Double] = []
                var upper: [TimeChartPoint] = []
                for point in series.points {
                    let t = point.time.timeIntervalSince1970
                    let base = below[t] ?? 0
                    lower.append(base)
                    upper.append(TimeChartPoint(time: point.time, value: base + point.value))
                    below[t] = base + point.value
                }
                drawn.append((series, lower, upper))
            }
        } else {
            drawn = shown.map { ($0, nil, $0.points) }
        }
        let highest = (drawn.flatMap { $0.upper.map(\.value) } + peakSeries.flatMap { $0.points.map(\.value) }).max() ?? 0
        let referenceHighest = references.compactMap { $0.points.map(\.value).max() }.max() ?? 0
        (top, yTicks) = Self.niceScale(max(highest, referenceHighest), unit: data.unit)
        yTicks = Self.spaced(yTicks, height: self.frame.height)
        timeTicks = Self.timeTicks(start: start, end: end, width: frame.width, timeZone: timeZone)

        let frame = self.frame
        let top = self.top
        func x(_ time: Double) -> CGFloat { frame.minX + frame.width * CGFloat(span > 0 ? (time - startTime) / span : 0) }
        func y(_ value: Double) -> CGFloat { frame.maxY - frame.height * CGFloat(top > 0 ? min(max(value, 0), top) / top : 0) }

        var lines: [Line] = []
        for (series, lower, upper) in drawn {
            let stroke = CGMutablePath()
            let fill = CGMutablePath()
            var count = 0
            let runs = Self.runs(upper, lower: lower, step: data.breaksMarked ? 0 : data.step, breaks: series.breaks)
            for run in runs {
                let points = Self.decimate(run.upper, columns: columns, start: startTime, span: span)
                count += points.count
                for (index, point) in points.enumerated() {
                    let p = CGPoint(x: x(point.time.timeIntervalSince1970), y: y(point.value))
                    if index == 0 {
                        stroke.move(to: p)
                    } else {
                        // Stepped: the last value held up to this point's time.
                        if data.stepped { stroke.addLine(to: CGPoint(x: p.x, y: y(points[index - 1].value))) }
                        stroke.addLine(to: p)
                    }
                }
                // The area under it (a single series), or the band between it and those below (stacked).
                guard let first = points.first, let last = points.last, points.count >= 2 else { continue }
                fill.move(to: CGPoint(x: x(first.time.timeIntervalSince1970), y: y(0)))
                // Its edges as the stroke draws them: stepped, a value held up to the next point's time.
                func edge(_ edgePoints: [TimeChartPoint], reversed: Bool) {
                    let ordered = reversed ? Array(edgePoints.reversed()) : edgePoints
                    for (index, point) in ordered.enumerated() {
                        let p = CGPoint(x: x(point.time.timeIntervalSince1970), y: y(point.value))
                        if data.stepped, index > 0 {
                            let previous = ordered[index - 1]
                            // Forward, across at the earlier value, then up or down; backward, the other way round.
                            let corner =
                                reversed
                                ? CGPoint(x: x(previous.time.timeIntervalSince1970), y: p.y)
                                : CGPoint(x: p.x, y: y(previous.value))
                            fill.addLine(to: corner)
                        }
                        fill.addLine(to: p)
                    }
                }
                edge(points, reversed: false)
                if let base = run.lower {
                    edge(Self.decimate(base, columns: columns, start: startTime, span: span), reversed: true)
                } else {
                    fill.addLine(to: CGPoint(x: x(last.time.timeIntervalSince1970), y: y(0)))
                }
                fill.closeSubpath()
            }
            // Not stacked, only the first: areas over one another muddy every line.
            let filled = data.stacked || series.id == shown.first?.id
            lines.append(
                Line(
                    id: series.id, name: series.name, role: series.role, colour: colours[series.id] ?? 0, stroke: TimePlotPath(cgPath: stroke.copy() ?? stroke),
                    fill: filled ? TimePlotPath(cgPath: fill.copy() ?? fill) : nil, points: count))
        }
        self.lines = lines
        peaks = peakSeries.map { series in
            let fill = CGMutablePath()
            var count = 0
            for run in Self.runs(series.points, lower: nil, step: data.breaksMarked ? 0 : data.step, breaks: series.breaks) {
                let points = Self.decimate(run.upper, columns: columns, start: startTime, span: span)
                guard let first = points.first, let last = points.last, points.count >= 2 else { continue }
                count += points.count
                fill.move(to: CGPoint(x: x(first.time.timeIntervalSince1970), y: y(0)))
                for point in points { fill.addLine(to: CGPoint(x: x(point.time.timeIntervalSince1970), y: y(point.value))) }
                fill.addLine(to: CGPoint(x: x(last.time.timeIntervalSince1970), y: y(0)))
                fill.closeSubpath()
            }
            let path = TimePlotPath(cgPath: fill.copy() ?? fill)
            return Line(id: series.id, name: series.name, role: .peak, colour: colours[series.id] ?? 0, stroke: path, fill: path, points: count)
        }

        // References: stepped across the window — a value holds until the next one; one value, flat across.
        self.references = references.compactMap { series in
            guard let lastPoint = series.points.last else { return nil }
            let path = CGMutablePath()
            // A projection: straight from its first point to its last, ending there.
            if series.role == .projection {
                guard series.points.count >= 2 else { return nil }
                for (index, point) in series.points.enumerated() {
                    let p = CGPoint(x: x(point.time.timeIntervalSince1970), y: y(point.value))
                    if index == 0 { path.move(to: p) } else { path.addLine(to: p) }
                }
                let end = CGPoint(x: x(lastPoint.time.timeIntervalSince1970), y: y(lastPoint.value))
                return Reference(
                    id: series.id, name: series.name, role: series.role, stroke: TimePlotPath(cgPath: path.copy() ?? path), last: lastPoint.value, labelAt: end)
            }
            let points = series.points.count == 1 ? [TimeChartPoint(time: data.start, value: lastPoint.value)] : series.points
            for (index, point) in points.enumerated() {
                let px = index == 0 ? frame.minX : x(point.time.timeIntervalSince1970)
                let py = y(point.value)
                if index == 0 {
                    path.move(to: CGPoint(x: px, y: py))
                } else {
                    path.addLine(to: CGPoint(x: px, y: y(points[index - 1].value)))
                    path.addLine(to: CGPoint(x: px, y: py))
                }
            }
            let endY = y(lastPoint.value)
            path.addLine(to: CGPoint(x: frame.maxX, y: endY))
            return Reference(
                id: series.id, name: series.name, role: series.role, stroke: TimePlotPath(cgPath: path.copy() ?? path), last: lastPoint.value,
                labelAt: CGPoint(x: frame.maxX, y: endY))
        }

        self.references = Self.labelled(self.references, frame: frame)

        markers = data.shownMarkers.map { Marker(marker: $0, x: x($0.time.timeIntervalSince1970)) }
        let windowEnd = self.end
        bands = data.bands.compactMap { band in
            let from = max(band.start, data.start)
            let to = min(band.end, windowEnd)
            guard to > from else { return nil }
            return Band(band: band, minX: x(from.timeIntervalSince1970), maxX: x(to.timeIntervalSince1970))
        }

        tracks =
            drawn.map { series, _, _ in
                Track(
                    id: series.id, name: series.name, role: series.role, colour: colours[series.id] ?? 0,
                    times: series.points.map { $0.time.timeIntervalSince1970 }, values: series.points.map(\.value))
            }
            + peakSeries.map { series in
                Track(
                    id: series.id, name: series.name, role: .peak, colour: colours[series.id] ?? 0, times: series.points.map { $0.time.timeIntervalSince1970 },
                    values: series.points.map(\.value))
            }
            + references.map { series in
                Track(
                    id: series.id, name: series.name, role: series.role, colour: 0, times: series.points.map { $0.time.timeIntervalSince1970 },
                    values: series.points.map(\.value))
            }
    }

    /// A series' runs, broken where two points are more than two steps
    /// apart (no step: never) and before each of `breaks`, with the band's base beside each.
    package static func runs(
        _ upper: [TimeChartPoint], lower: [Double]?, step: TimeInterval, breaks: Set<Date> = []
    ) -> [(upper: [TimeChartPoint], lower: [TimeChartPoint]?)] {
        var out: [(upper: [TimeChartPoint], lower: [TimeChartPoint]?)] = []
        for (index, point) in upper.enumerated() {
            let base = lower.map { TimeChartPoint(time: point.time, value: $0[index]) }
            if let last = out.last?.upper.last, !breaks.contains(point.time), step <= 0 || point.time.timeIntervalSince(last.time) <= 2 * step {
                out[out.count - 1].upper.append(point)
                if let base { out[out.count - 1].lower?.append(base) }
            } else {
                out.append(([point], base.map { [$0] }))
            }
        }
        return out
    }

    // MARK: Pure parts

    /// Min/max decimation: past one point a pixel column, each column keeps
    /// its lowest and its highest in time order — two a column, peaks kept.
    package static func decimate(_ points: [TimeChartPoint], columns: Int, start: Double, span: Double) -> [TimeChartPoint] {
        guard columns > 0, points.count > columns, span > 0 else { return points }
        var out: [TimeChartPoint] = []
        out.reserveCapacity(2 * columns + 2)
        var column = -1
        var low: TimeChartPoint?
        var high: TimeChartPoint?
        var lowIndex = 0
        var highIndex = 0
        func flush() {
            guard let low, let high else { return }
            if lowIndex == highIndex {
                out.append(low)
            } else if lowIndex < highIndex {
                out.append(low)
                out.append(high)
            } else {
                out.append(high)
                out.append(low)
            }
        }
        for (index, point) in points.enumerated() {
            let at = Int(((point.time.timeIntervalSince1970 - start) / span * Double(columns)).rounded(.down))
            if at != column {
                flush()
                column = at
                low = point
                high = point
                lowIndex = index
                highIndex = index
                continue
            }
            if point.value < (low?.value ?? .infinity) {
                low = point
                lowIndex = index
            }
            if point.value > (high?.value ?? -.infinity) {
                high = point
                highIndex = index
            }
        }
        flush()
        return out
    }

    /// The axis's top rounded up to a nice value and its 3–5 ticks from 0;
    /// bytes in steps of a binary unit (Ki, Mi, Gi, Ti).
    package static func niceScale(_ highest: Double, unit: TimeChartUnit) -> (top: Double, ticks: [Double]) {
        let highest = highest.isFinite && highest > 0 ? highest : unit.emptyTop
        var scale = 1.0
        if unit == .bytes || unit == .bytesPerSecond {
            while scale * 1024 <= highest, scale < 1_099_511_627_776 { scale *= 1024 }
        }
        let value = highest / scale
        let raw = value / 4
        let magnitude = pow(10, (log10(raw)).rounded(.down))
        let step = [1, 2, 2.5, 5, 10].map { $0 * magnitude }.first { $0 >= raw * (1 - 1e-9) } ?? 10 * magnitude
        let top = (value / step * (1 - 1e-9)).rounded(.up) * step
        let count = Int((top / step).rounded())
        return (top * scale, (0...count).map { Double($0) * step * scale })
    }

    /// The least room between two y labels: a 10 pt monospaced line and a
    /// little air. A short chart (Activity's meters) had five labels in
    /// 60 pt, drawn over each other.
    package static let yLabelGap: CGFloat = 13

    /// The ticks a chart of `height` has room for: every other one, every
    /// third…, from 0, so no two labels are closer than `yLabelGap`; the
    /// top stays when it falls on the stride, else the last kept is the
    /// highest. Never fewer than two (0 and one above it).
    package static func spaced(_ ticks: [Double], height: CGFloat) -> [Double] {
        guard ticks.count > 2, height > 0 else { return ticks }
        let pitch = height / CGFloat(ticks.count - 1)
        guard pitch < yLabelGap else { return ticks }
        let stride = Int((yLabelGap / max(pitch, 0.1)).rounded(.up))
        var kept = Swift.stride(from: 0, to: ticks.count, by: stride).map { ticks[$0] }
        if kept.count < 2, let last = ticks.last { kept = [ticks[0], last] }
        return kept
    }

    /// The time ticks: the smallest interval that keeps them 70 pt apart, on whole local minutes, hours or days.
    package static func timeTicks(start: Date, end: Date, width: CGFloat, timeZone: TimeZone) -> [Date] {
        let span = end.timeIntervalSince(start)
        guard span > 0, width > 0 else { return [] }
        let most = max(1, Int(width / 70))
        let intervals: [TimeInterval] = [15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 10800, 21600, 43200, 86400, 172_800, 604_800]
        let interval = intervals.first { span / $0 <= Double(most) } ?? 604_800
        let offset = Double(timeZone.secondsFromGMT(for: start))
        let first = ((start.timeIntervalSince1970 + offset) / interval).rounded(.up) * interval - offset
        var ticks: [Date] = []
        var t = first
        while t <= end.timeIntervalSince1970, ticks.count < 50 {
            ticks.append(Date(timeIntervalSince1970: t))
            t += interval
        }
        return ticks
    }

    // MARK: Reading it back

    package func x(of time: Date) -> CGFloat {
        let span = end.timeIntervalSince(start)
        return frame.minX + frame.width * CGFloat(span > 0 ? time.timeIntervalSince(start) / span : 0)
    }

    package func y(of value: Double) -> CGFloat { frame.maxY - frame.height * CGFloat(top > 0 ? min(max(value, 0), top) / top : 0) }

    package func time(atX x: CGFloat) -> Date {
        let fraction = Double(min(max((x - frame.minX) / max(frame.width, 1), 0), 1))
        return start.addingTimeInterval(end.timeIntervalSince(start) * fraction)
    }

    /// The point of a usage series nearest to `x`, by binary search in each one's times: the time hover snaps to.
    package func nearestTime(toX x: CGFloat) -> Date? {
        let target = time(atX: x).timeIntervalSince1970
        var best: Double?
        for track in tracks where !track.role.isReference {
            guard let index = Self.nearest(track.times, target) else { continue }
            let t = track.times[index]
            if best.map({ abs(t - target) < abs($0 - target) }) ?? true { best = t }
        }
        return best.map { Date(timeIntervalSince1970: $0) }
    }

    /// The index of the time nearest `target` in sorted `times`.
    package static func nearest(_ times: [Double], _ target: Double) -> Int? {
        guard !times.isEmpty else { return nil }
        var low = 0
        var high = times.count - 1
        while low < high {
            let mid = (low + high) / 2
            if times[mid] < target { low = mid + 1 } else { high = mid }
        }
        if low > 0, abs(times[low - 1] - target) <= abs(times[low] - target) { return low - 1 }
        return low
    }

    /// Each series' value at `time`: the point there, or within a step of
    /// it — none in a gap. A reference holds its last value before `time`.
    package func values(at time: Date, step: TimeInterval) -> [(track: Track, value: Double)] {
        let target = time.timeIntervalSince1970
        return tracks.compactMap { track in
            if track.role.isReference {
                guard let first = track.values.first else { return nil }
                var value = first
                for (t, v) in zip(track.times, track.values) where t <= target { value = v }
                return (track, value)
            }
            guard let index = Self.nearest(track.times, target), abs(track.times[index] - target) <= max(step, 1) else { return nil }
            return (track, track.values[index])
        }
    }
}

/// The tooltip at a time: the time with its zone, each series by value,
/// then the reference lines with the usage's share of each (metrics.md, 3.1)
/// — but beside lines that stand each for itself (a workload's pods against
/// one pod's limit, an autoscaler's current and desired): three pods at 90 %
/// are not at 270 %.
package struct TimeChartTooltip: Equatable, Sendable {
    package struct Row: Equatable, Sendable {
        package var name: String
        package var value: String
        package var colour: Int?
        package var role: TimeChartRole
    }

    package var time: String
    package var rows: [Row]

    package var text: String { ([time] + rows.map { "\($0.name) \($0.value)" }).joined(separator: "\n") }

    package static func at(_ time: Date, plot: TimePlot, step: TimeInterval, timeZone: TimeZone = .current) -> TimeChartTooltip {
        let values = plot.values(at: time, step: step)
        let usage = values.filter { $0.track.role == .usage }.sorted { $0.value > $1.value }
        // Stacked, a band's own value is what it adds, not the sum under it.
        let total = plot.stacked || usage.count < 2 ? usage.reduce(0) { $0 + $1.value } : nil
        var rows = usage.map { Row(name: $0.track.name, value: plot.unit.format($0.value), colour: $0.track.colour, role: .usage) }
        // A peak band's highest, beside the usage, never in its total.
        for (track, value) in values where track.role == .peak {
            rows.append(Row(name: track.name, value: plot.unit.format(value), colour: track.colour, role: .peak))
        }
        for (track, value) in values where track.role.isReference {
            let share = total.flatMap { KubeMetricsFormat.percent($0, of: value) }.map { " · \($0)%" } ?? ""
            rows.append(Row(name: track.name, value: plot.unit.format(value) + share, colour: nil, role: track.role))
        }
        return TimeChartTooltip(time: TimeChartTime.full(time, timeZone: timeZone), rows: rows)
    }
}

/// Times as the charts say them: local, the zone in the tooltip (decision 14).
package enum TimeChartTime {
    private static let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

    private static func parts(_ date: Date, _ timeZone: TimeZone) -> DateComponents {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        return calendar.dateComponents([.month, .day, .hour, .minute, .second], from: date)
    }

    private static func two(_ value: Int?) -> String { String(format: "%02d", value ?? 0) }

    /// `Nov 7, 14:32:15 GMT+3`.
    package static func full(_ date: Date, timeZone: TimeZone = .current) -> String {
        let p = parts(date, timeZone)
        return "\(months[((p.month ?? 1) - 1) % 12]) \(p.day ?? 1), \(two(p.hour)):\(two(p.minute)):\(two(p.second)) \(zone(timeZone, at: date))"
    }

    /// An axis tick: `14:30`, a day's start `Nov 8`; ticks a day or more apart are days.
    package static func tick(_ date: Date, interval: TimeInterval, timeZone: TimeZone = .current) -> String {
        let p = parts(date, timeZone)
        let day = "\(months[((p.month ?? 1) - 1) % 12]) \(p.day ?? 1)"
        if interval >= 86400 || (p.hour == 0 && p.minute == 0) { return day }
        return "\(two(p.hour)):\(two(p.minute))"
    }

    /// `14:32`, for the summary.
    package static func clock(_ date: Date, timeZone: TimeZone = .current) -> String {
        let p = parts(date, timeZone)
        return "\(two(p.hour)):\(two(p.minute))"
    }

    /// `GMT+3`, `GMT+5:30`, `GMT-4`, `GMT`.
    package static func zone(_ timeZone: TimeZone, at date: Date) -> String {
        let seconds = timeZone.secondsFromGMT(for: date)
        guard seconds != 0 else { return "GMT" }
        let sign = seconds < 0 ? "-" : "+"
        let hours = abs(seconds) / 3600
        let minutes = abs(seconds) % 3600 / 60
        return "GMT\(sign)\(hours)" + (minutes > 0 ? ":" + two(minutes) : "")
    }
}

/// A chart said in a sentence, for VoiceOver and the dump:
/// "CPU, last 1h: 120m now, peak 480m at 14:10, request 250m, limit 1000m";
/// lines that stand each for itself, each by its name:
/// "Replicas, last 1h: current 3 now, desired 5 now, max 10".
package enum TimeChartSummary {
    package static func of(_ data: TimeChartData, span: String, timeZone: TimeZone = .current) -> String {
        var parts: [String] = []
        if let total = totals(data) {
            if let last = total.last { parts.append("\(data.unit.format(last.value)) now") }
            if let peak = total.max(by: { $0.value < $1.value }) {
                parts.append("peak \(data.unit.format(peak.value)) at \(TimeChartTime.clock(peak.time, timeZone: timeZone))")
            }
        } else {
            for series in data.usage where !series.offByDefault {
                if let last = series.points.last { parts.append("\(series.name) \(data.unit.format(last.value)) now") }
            }
        }
        if parts.isEmpty { parts.append("no samples") }
        for reference in data.references {
            if let value = reference.points.last?.value { parts.append("\(reference.name) \(data.unit.format(value))") }
        }
        return "\(data.title), \(span): " + parts.joined(separator: ", ")
    }

    /// The usage series summed at each time they share (one series: itself);
    /// nil where they aren't stacked, and so add up to nothing.
    package static func totals(_ data: TimeChartData) -> [TimeChartPoint]? {
        let usage = data.usage.filter { !$0.offByDefault }
        guard usage.count > 1 else { return usage.first?.points ?? [] }
        guard data.stacked else { return nil }
        var sums: [Double: Double] = [:]
        for series in usage { for point in series.points { sums[point.time.timeIntervalSince1970, default: 0] += point.value } }
        return sums.keys.sorted().map { TimeChartPoint(time: Date(timeIntervalSince1970: $0), value: sums[$0] ?? 0) }
    }

    /// What `OVERTERM_DUMP_LAYOUT` and the scenarios read of a chart: its
    /// series and points, the axis's top, the references, the markers, the source and the tier.
    package static func dump(_ data: TimeChartData, plot: TimePlot?) -> String {
        let references = data.references.map { "\($0.role.label)=\(data.unit.format($0.points.last?.value ?? 0))" }
        let points = data.usage.reduce(0) { $0 + $1.points.count }
        return "chart \(data.identifier) series=\(data.usage.count) points=\(points)"
            + " drawn=\(plot?.pointCount ?? 0) ymax=\(plot.map { data.unit.format($0.top) } ?? "-") refs=[\(references.joined(separator: " "))] markers=\(data.shownMarkers.count)"
            + (data.shownMarkers.isEmpty ? "" : "[\(data.shownMarkers.map(\.kind.rawValue).joined(separator: ","))]")
            + (data.earlierMarkers > 0 ? " earlier=\(data.earlierMarkers)" : "")
            + (data.bands.isEmpty ? "" : " bands=[\(data.bands.map(\.title).joined(separator: ","))]")
            + " source=\(data.source.isEmpty ? "-" : data.source) tier=\(data.tier ?? "-")"
    }
}

/// The charts' categorical colours, ten a theme, each at least 3:1
/// against its card (WCAG's non-text contrast), checked in both
/// appearances (`KubePlotTests`); and the reference lines' fixed ones.
package enum TimeChartPalette {
    package struct RGB: Hashable, Sendable {
        package var red: Double
        package var green: Double
        package var blue: Double

        package init(_ hex: UInt32) {
            red = Double(hex >> 16 & 0xFF) / 255
            green = Double(hex >> 8 & 0xFF) / 255
            blue = Double(hex & 0xFF) / 255
        }

        /// WCAG's relative luminance.
        package var luminance: Double {
            func linear(_ c: Double) -> Double { c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
            return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
        }

        package func contrast(_ other: RGB) -> Double {
            let a = luminance
            let b = other.luminance
            return (max(a, b) + 0.05) / (min(a, b) + 0.05)
        }
    }

    package static let light: [RGB] = [0x2167C9, 0xC2570C, 0x0E8A7E, 0xB8327A, 0x6B4FD0, 0x8C5A2B, 0x6F7F12, 0x0F7FA8, 0xC23B4E, 0x59657A].map(RGB.init)
    package static let dark: [RGB] = [0x5AA3FF, 0xFF9A4D, 0x3DD6C3, 0xFF79C1, 0xA893FF, 0xD9A066, 0xB8CC4A, 0x4FC7EE, 0xFF7A8A, 0xA3B1C7].map(RGB.init)

    /// A marker's colour by kind: an OOMKill red, as a limit is; a restart orange.
    /// A rollout and a Helm revision blue, a scale grey, a warning yellow.
    package static func marker(_ kind: KubeChartMarker.Kind, dark: Bool) -> RGB {
        switch kind {
        case .oom: reference(.limit, dark: dark)
        case .restart: RGB(dark ? 0xFF9A4D : 0xC2570C)
        case .rollout, .helm: RGB(dark ? 0x5AA3FF : 0x2167C9)
        case .scale: reference(.allocatable, dark: dark)
        case .warning: RGB(dark ? 0xF2C94C : 0x9A7400)
        }
    }

    /// A reference line's colour by meaning: request green, limit red, allocatable and capacity grey, quota purple.
    package static func reference(_ role: TimeChartRole, dark: Bool) -> RGB {
        switch role {
        case .request: RGB(dark ? 0x4CC774 : 0x1C7F3C)
        case .limit: RGB(dark ? 0xFF6B6B : 0xC62828)
        case .quota: RGB(dark ? 0xC08CFF : 0x7B3FC4)
        case .guide: RGB(dark ? 0xFFB347 : 0xA35A00)
        case .projection: RGB(dark ? 0x5AA3FF : 0x2167C9)
        default: RGB(dark ? 0x9AA0A6 : 0x6B7075)
        }
    }
}
