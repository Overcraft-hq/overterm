import Charts
import SwiftUI

/// The Server page's numbers over time (DB-N2): a small line each, its
/// last value above it, its ceiling dashed — kept only while the page shows.
struct ServerTrendView: View {
    let trend: ServerTrend
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 220), spacing: 8)], spacing: 8) {
            ForEach(trend.drawable) { series in chart(series) }
        }
        .accessibilityIdentifier("serverTrends")
    }

    private func chart(_ series: ServerTrend.Series) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(verbatim: series.name).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).foregroundStyle(theme.text2)
                Spacer(minLength: 0)
                if let last = series.samples.last {
                    Text(verbatim: ServerMeasure.format(last.value, unit: series.unit)).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .foregroundStyle(theme.text)
                }
                if let limit = series.limit {
                    Text(verbatim: "of \(ServerMeasure.format(limit, unit: series.unit))").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.dimText)
                }
            }
            Chart {
                ForEach(Array(series.samples.enumerated()), id: \.offset) { _, sample in
                    LineMark(x: .value("Time", sample.time), y: .value(series.name, sample.value), series: .value("Stretch", sample.segment))
                        .foregroundStyle(ObservabilityResultView.color(0))
                        .lineStyle(StrokeStyle(lineWidth: 1.4))
                }
                if let limit = series.limit {
                    RuleMark(y: .value("Limit", limit)).foregroundStyle(theme.orangeText.opacity(0.7)).lineStyle(StrokeStyle(lineWidth: 1, dash: [3, 3]))
                }
            }
            .chartXAxis(.hidden)
            .chartYAxis {
                AxisMarks(position: .leading, values: .automatic(desiredCount: 3)) { _ in
                    AxisGridLine().foregroundStyle(theme.border.opacity(0.4))
                    AxisValueLabel()
                }
            }
            .chartYScale(domain: .automatic(includesZero: series.unit != .ratio))
            .frame(height: 64)
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.35)))
        .accessibilityElement(children: .combine)
        .accessibilityLabel(Text(verbatim: "\(series.name) over the last \(series.samples.count) readings"))
    }
}
