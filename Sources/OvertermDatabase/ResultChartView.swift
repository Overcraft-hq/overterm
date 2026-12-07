import Charts
import SwiftUI

/// A result drawn (DB-N7): what goes along the bottom, which numbers, a
/// column to split them by, line or bar — the rows fetched, never asked
/// for again.
struct ResultChartView: View {
    let result: QueryResult
    @ObservedObject var theme: ChromeTheme
    @State private var x: Int?
    @State private var values: [Int]?
    @State private var split: Int?
    @State private var mark: ResultChart.Mark?

    private var columns: ResultChart.Columns { ResultChart.columns(of: result) }

    private var chart: ResultChart? {
        guard let start = ResultChart.defaultChart(result) else { return nil }
        return ResultChart.make(result, x: x ?? start.x, values: values ?? start.values, split: split, mark: mark, columns: columns) ?? start
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let chart {
                controls(chart)
                drawing(chart).padding(.horizontal, 10).padding(.vertical, 6)
            } else {
                Text("Nothing here to draw: a chart wants a time, number or text column and a number beside it.")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .accessibilityIdentifier("resultChart")
    }

    private func controls(_ chart: ResultChart) -> some View {
        let columns = columns
        return HStack(spacing: 10) {
            Menu {
                ForEach(columns.time + columns.text + columns.numeric, id: \.self) { index in
                    Button(result.columns[index]) {
                        x = index
                        values = nil
                    }
                }
            } label: {
                Text(verbatim: "Along: \(result.columns[chart.x])").font(.system(size: ChromeMetrics.text(11)))
            }
            .menuStyle(.borderlessButton).fixedSize()
            Menu {
                ForEach(columns.numeric.filter { $0 != chart.x }, id: \.self) { index in
                    Toggle(
                        result.columns[index],
                        isOn: Binding(
                            get: { chart.values.contains(index) },
                            set: { on in
                                var picked = chart.values.filter { $0 != index }
                                if on { picked.append(index) }
                                // One value always drawn.
                                if !picked.isEmpty { values = picked }
                            }))
                }
            } label: {
                Text(verbatim: "Values: \(chart.values.map { result.columns[$0] }.joined(separator: ", "))").font(.system(size: ChromeMetrics.text(11))).lineLimit(1)
            }
            .menuStyle(.borderlessButton).fixedSize()
            Menu {
                Button("None") { split = nil }
                ForEach(columns.text.filter { $0 != chart.x }, id: \.self) { index in
                    Button(result.columns[index]) { split = index }
                }
            } label: {
                Text(verbatim: "Series by: \(chart.split.map { result.columns[$0] } ?? "none")").font(.system(size: ChromeMetrics.text(11)))
            }
            .menuStyle(.borderlessButton).fixedSize()
            Picker("", selection: Binding(get: { chart.mark }, set: { mark = $0 })) {
                ForEach(ResultChart.Mark.allCases) { Text(verbatim: $0.title).tag($0) }
            }
            .pickerStyle(.segmented).labelsHidden().controlSize(.small).fixedSize()
            .accessibilityLabel("Line or bar")
            Spacer(minLength: 0)
            if let note = chart.note {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1)
            }
        }
        .padding(.horizontal, 10).padding(.vertical, 5)
    }

    @ViewBuilder private func drawing(_ chart: ResultChart) -> some View {
        Chart {
            ForEach(Array(chart.points.enumerated()), id: \.offset) { _, point in
                switch (point.x, chart.mark) {
                case (.time(let date), .line):
                    LineMark(x: .value("X", date), y: .value("Value", point.value), series: .value("Series", point.series))
                        .foregroundStyle(by: .value("Series", point.series))
                case (.time(let date), .bar):
                    BarMark(x: .value("X", date), y: .value("Value", point.value)).foregroundStyle(by: .value("Series", point.series))
                case (.number(let number), .line):
                    LineMark(x: .value("X", number), y: .value("Value", point.value), series: .value("Series", point.series))
                        .foregroundStyle(by: .value("Series", point.series))
                case (.number(let number), .bar):
                    BarMark(x: .value("X", number), y: .value("Value", point.value)).foregroundStyle(by: .value("Series", point.series))
                case (.category(let name), .line):
                    LineMark(x: .value("X", name), y: .value("Value", point.value), series: .value("Series", point.series))
                        .foregroundStyle(by: .value("Series", point.series))
                case (.category(let name), .bar):
                    BarMark(x: .value("X", name), y: .value("Value", point.value)).foregroundStyle(by: .value("Series", point.series))
                }
            }
        }
        .chartForegroundStyleScale(domain: chart.series, range: chart.series.indices.map { ObservabilityResultView.color($0) })
        .chartLegend(chart.series.count > 1 ? .visible : .hidden)
        .chartXAxis {
            AxisMarks(values: .automatic(desiredCount: 6)) { _ in
                AxisGridLine().foregroundStyle(theme.border.opacity(0.5))
                AxisValueLabel()
            }
        }
        .chartYAxis {
            AxisMarks(position: .leading) { _ in
                AxisGridLine().foregroundStyle(theme.border.opacity(0.5))
                AxisValueLabel()
            }
        }
    }
}
