import SwiftUI

/// How hot a cell is: under half of allocatable, under 80%, under all
/// of it, and over (CPU can be, memory nearly).
package enum HeatStripLevel: Int, CaseIterable, Sendable {
    case low, mid, high, over

    package init(_ percent: Double) {
        switch percent {
        case ..<50: self = .low
        case ..<80: self = .mid
        case ..<100: self = .high
        default: self = .over
        }
    }
}

extension TimeChartPalette {
    /// A heat cell's colour by level: teal and blue for calm, orange near
    /// allocatable, red past it — the series palette's own, each reading
    /// on the card in both appearances.
    package static func heat(_ level: HeatStripLevel, dark: Bool) -> RGB {
        switch level {
        case .low: RGB(dark ? 0x3DD6C3 : 0x0E8A7E)
        case .mid: RGB(dark ? 0x5AA3FF : 0x2167C9)
        case .high: RGB(dark ? 0xFF9A4D : 0xC2570C)
        case .over: reference(.limit, dark: dark)
        }
    }
}

/// A heat strip's cells as bars (Kubernetes' node rows, Activity's rows).
package enum HeatStripBars {
    /// Where `draw` puts each cell in `rect`, y down: a sampled one a bar
    /// from the foot, as tall as its share (at least 2) in its level; an
    /// unsampled one a 1-point tick at the foot, no level. Pure: the Canvas
    /// and Activity's AppKit strip draw the same rects.
    package nonisolated static func bars(_ percents: [Double?], in rect: CGRect) -> [(rect: CGRect, level: HeatStripLevel?)] {
        let cell = rect.width / CGFloat(max(1, percents.count))
        var bars: [(rect: CGRect, level: HeatStripLevel?)] = []
        bars.reserveCapacity(percents.count)
        for (index, percent) in percents.enumerated() {
            let x = rect.minX + CGFloat(index) * cell
            guard let percent else {
                bars.append((CGRect(x: x, y: rect.maxY - 1, width: cell, height: 1), nil))
                continue
            }
            let height = max(2, rect.height * CGFloat(min(percent, 100) / 100))
            bars.append((CGRect(x: x, y: rect.maxY - height, width: cell, height: height), HeatStripLevel(percent)))
        }
        return bars
    }
}

/// A CPU history strip beside a number (ACT-G3: Tab Info's Total, an
/// Agents card): Activity's ring's 60 cells of 15 s, oldest first, a
/// sampled cell a bar as Kubernetes' node rows draw it, a cell nothing
/// sampled a gap — never a zero. One Canvas.
package struct CPUStripView: View {
    package let percents: [Double?]
    package let dark: Bool
    package let track: Color
    package let identifier: String

    package nonisolated static let width: CGFloat = 75
    package nonisolated static let height: CGFloat = 14

    package init(percents: [Double?], dark: Bool, track: Color, identifier: String) {
        self.percents = percents
        self.dark = dark
        self.track = track
        self.identifier = identifier
    }

    package var body: some View {
        let colours = HeatStripLevel.allCases.map { TimeChartPalette.heat($0, dark: dark).color }
        let percents = percents
        let track = track
        let summary = Self.summary(percents)
        Canvas { context, size in
            let rect = CGRect(origin: .zero, size: size)
            context.fill(Path(rect), with: .color(track.opacity(0.08)))
            for bar in HeatStripBars.bars(percents, in: rect) {
                context.fill(Path(bar.rect), with: .color(bar.level.map { colours[$0.rawValue] } ?? track.opacity(0.3)))
            }
        }
        .frame(width: Self.width, height: Self.height)
        .help(summary)
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: summary))
        .accessibilityIdentifier(identifier)
    }

    /// What its help and VoiceOver say: "CPU, the last 15 min in 15 s
    /// cells: 12% now, peak 140% — 100% is one core (20 of 60 cells not
    /// sampled)". Pure.
    package nonisolated static func summary(_ percents: [Double?]) -> String {
        var parts: [String] = []
        if let now = percents.last ?? nil { parts.append("\(Int(now.rounded()))% now") }
        if let peak = percents.compactMap({ $0 }).max() { parts.append("peak \(Int(peak.rounded()))%") }
        let said = parts.isEmpty ? ": nothing sampled yet" : ": " + parts.joined(separator: ", ")
        let filled = percents.count { $0 != nil }
        let gaps = filled < percents.count && filled > 0 ? " (\(percents.count - filled) of \(percents.count) cells not sampled)" : ""
        return "CPU, the last 15 min in 15 s cells\(said) — 100% is one core\(gaps)"
    }
}

/// A memory history strip beside a number (ACT-G3: Tab Info's Total, an
/// Agents card, an ended process's row): Activity's ring's 60 cells of
/// 15 s, oldest first, each cell's footprint a bar as tall as its share of
/// the strip's own peak — memory has no 100% — and a cell nothing sampled
/// a gap, never a zero. One Canvas.
package struct MemoryStripView: View {
    package let bytes: [Double?]
    package let dark: Bool
    package let track: Color
    package let identifier: String

    package init(bytes: [Double?], dark: Bool, track: Color, identifier: String) {
        self.bytes = bytes
        self.dark = dark
        self.track = track
        self.identifier = identifier
    }

    package var body: some View {
        let colour = TimeChartPalette.heat(.mid, dark: dark).color
        let bars = Self.bars(bytes, in: CGRect(x: 0, y: 0, width: CPUStripView.width, height: CPUStripView.height))
        let track = track
        let summary = Self.summary(bytes)
        Canvas { context, size in
            let rect = CGRect(origin: .zero, size: size)
            context.fill(Path(rect), with: .color(track.opacity(0.08)))
            for bar in bars { context.fill(Path(bar.rect), with: .color(bar.sampled ? colour : track.opacity(0.3))) }
        }
        .frame(width: CPUStripView.width, height: CPUStripView.height)
        .help(summary)
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: summary))
        .accessibilityIdentifier(identifier)
    }

    /// Where each cell goes in `rect`, y down: a sampled one a bar from the
    /// foot, its share of the peak (at least 2), an unsampled one a 1-point
    /// tick. Pure.
    package nonisolated static func bars(_ bytes: [Double?], in rect: CGRect) -> [(rect: CGRect, sampled: Bool)] {
        let peak = bytes.compactMap { $0 }.max() ?? 0
        let cell = rect.width / CGFloat(max(1, bytes.count))
        return bytes.enumerated().map { index, value in
            let x = rect.minX + CGFloat(index) * cell
            guard let value else { return (CGRect(x: x, y: rect.maxY - 1, width: cell, height: 1), false) }
            let height = max(2, peak > 0 ? rect.height * CGFloat(value / peak) : 2)
            return (CGRect(x: x, y: rect.maxY - height, width: cell, height: height), true)
        }
    }

    /// "Memory, the last 15 min in 15 s cells: 1.2 GB now, peak 1.5 GB (20
    /// of 60 cells not sampled)". Pure.
    package nonisolated static func summary(_ bytes: [Double?]) -> String {
        var parts: [String] = []
        if let now = bytes.last ?? nil { parts.append("\(size(now)) now") }
        if let peak = bytes.compactMap({ $0 }).max() { parts.append("peak \(size(peak))") }
        let said = parts.isEmpty ? ": nothing sampled yet" : ": " + parts.joined(separator: ", ")
        let filled = bytes.count { $0 != nil }
        let gaps = filled < bytes.count && filled > 0 ? " (\(bytes.count - filled) of \(bytes.count) cells not sampled)" : ""
        return "Memory, the last 15 min in 15 s cells\(said) — the footprint, as Activity Monitor counts it\(gaps)"
    }

    /// "812 MB", "1.2 GB": 1,024s, one decimal past a GB, never localized.
    package nonisolated static func size(_ bytes: Double) -> String {
        let mb = bytes / 1_048_576
        if mb < 1_024 { return "\(Int(mb.rounded())) MB" }
        return String(format: "%.1f GB", mb / 1_024)
    }
}
