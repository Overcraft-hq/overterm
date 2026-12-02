import SwiftUI

/// The Metrics tab's Sizing card (metrics.md 2.10; M10): while asked, what
/// is asked; then a container each — CPU's p50, p95 and max and memory's
/// p95 and max as bars against its request (green, dashed) and limit (red,
/// long dashes), the suggestion beside — or why nothing was sized. Its
/// queries copied as sent; Hide closes it. Its suggestion copied as
/// `resources:` YAML, or typed into a pod's Resize in Place sheet — which
/// asks before anything is written (K8S-G11).
package struct KubeSizingView: View {
    package static let identifier = "kubernetes.metrics.sizing.card"

    package var reading: KubeSizingReading
    package var card: KubeSizingCard?
    @ObservedObject package var theme: ChromeTheme
    package var copy: ((String) -> Void)?
    package var again: () -> Void
    package var hide: () -> Void
    /// Copy as YAML; nil, nothing suggested.
    package var copyYAML: (() -> Void)? = nil
    /// Resize…, and why it can't be pressed (nil, it can); nil, not offered.
    package var resize: (() -> Void)? = nil
    package var resizeUnavailable: String? = nil
    /// Write to Checkout… (K8S-N4) and the bound checkout's folder name; nil, not offered.
    package var writeToCheckout: (() -> Void)? = nil
    package var checkoutName: String? = nil
    /// A hand-off being read (its files, the object): the button waits.
    package var handingOff = false
    /// A namespace's table: its Save as CSV… and a row's press (K8S-N4).
    package var saveTable: ((KubeSizingTable.Order) -> Void)? = nil
    package var openRow: ((KubeSizingTableRow) -> Void)? = nil

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(verbatim: card?.title ?? "Sizing").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
                    .lineLimit(1)
                Spacer(minLength: 0)
                if reading.done {
                    if let copy, !reading.queries.isEmpty {
                        Button("Copy PromQL") { copy(reading.queries.map(\.promql).joined(separator: "\n\n")) }
                            .controlSize(.small)
                            .help("The queries asked, exactly as sent: to try them in Grafana")
                            .accessibilityIdentifier("kubernetes.metrics.sizing.copy")
                    }
                    Button("Ask Again") { again() }
                        .controlSize(.small)
                        .help("Seven days read again, once")
                        .accessibilityIdentifier("kubernetes.metrics.sizing.again")
                }
                Button("Hide") { hide() }
                    .controlSize(.small)
                    .accessibilityIdentifier("kubernetes.metrics.sizing.hide")
            }
            content
            if reading.done, copyYAML != nil || resize != nil || writeToCheckout != nil {
                // What the suggestion is handed on as: under it, the title keeps the header.
                HStack(spacing: 8) {
                    if let copyYAML {
                        Button("Copy as YAML") { copyYAML() }
                            .controlSize(.small)
                            .help("The suggested requests and limits as each container's resources: — to merge into the workload's template")
                            .accessibilityIdentifier("kubernetes.metrics.sizing.copyYAML")
                    }
                    if let resize {
                        Button("Resize…") { resize() }
                            .controlSize(.small)
                            .disabled(resizeUnavailable != nil)
                            .help(resizeUnavailable ?? "This pod's Resize in Place sheet with the suggestion typed in: checked, then asked before it is sent")
                            .accessibilityIdentifier("kubernetes.metrics.sizing.resize")
                    }
                    if let writeToCheckout, let checkoutName {
                        if handingOff {
                            ProgressView().controlSize(.mini)
                        } else {
                            Button("Write to Checkout…") { writeToCheckout() }
                                .controlSize(.small)
                                .help(
                                    "Hand the suggestion to \(checkoutName)'s agent with the committed files that name this workload: the edit a diff in the changes pane, never written to the cluster"
                                )
                                .accessibilityIdentifier("kubernetes.metrics.sizing.writeToCheckout")
                        }
                    }
                    Spacer(minLength: 0)
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(Self.identifier)
    }

    @ViewBuilder private var content: some View {
        if !reading.done {
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text(verbatim: "Asking Prometheus for seven days of usage, once…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
            }
        } else if let why = reading.unavailable ?? reading.refused {
            sentence(why)
        } else if !reading.table.isEmpty {
            KubeSizingTableView(reading: reading, theme: theme, save: saveTable, open: openRow)
            if let problem = reading.problem { sentence("Part of it couldn't be read: \(problem)") }
            ForEach(reading.notes, id: \.self) { sentence($0) }
        } else if let card, !card.rows.isEmpty {
            ForEach(card.rows) { row in rowView(row) }
            if let problem = reading.problem { sentence("Part of it couldn't be read: \(problem)") }
            ForEach(reading.notes, id: \.self) { sentence($0) }
            Text(verbatim: KubeSizingCard.advice).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
        } else if let problem = reading.problem {
            sentence("Sizing couldn't be read: \(problem)")
        } else {
            sentence("Prometheus has no usage for it over \(KubeSizing.said(window: reading.window ?? KubeSizing.span)).")
        }
    }

    private func sentence(_ text: String) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).fixedSize(horizontal: false, vertical: true)
            .textSelection(.enabled)
            .accessibilityIdentifier("kubernetes.metrics.sizing.said")
    }

    private func rowView(_ row: KubeSizingCard.Row) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: row.container).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
            if let cpu = row.cpu { measureView(cpu) }
            if let memory = row.memory { measureView(memory) }
            if let note = row.note {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.failed).fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("kubernetes.metrics.sizing.oom")
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("kubernetes.metrics.sizing.\(row.container)")
    }

    private func measureView(_ measure: KubeSizingCard.Measure) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(verbatim: measure.title).font(.system(size: ChromeMetrics.text(11), weight: .medium)).foregroundStyle(theme.text2)
                Text(verbatim: measure.suggestion).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text).textSelection(.enabled)
            }
            KubeSizingBars(measure: measure, theme: theme)
            Text(verbatim: measure.now).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
        }
    }
}

/// A measure's bars on one scale, its request and limit lines across them.
private struct KubeSizingBars: View {
    var measure: KubeSizingCard.Measure
    @ObservedObject var theme: ChromeTheme

    static let label: CGFloat = 32
    static let value: CGFloat = 64
    static let height: CGFloat = 10

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            ForEach(measure.bars) { bar in
                HStack(spacing: 6) {
                    Text(verbatim: bar.label).font(.system(size: ChromeMetrics.text(10.5)).monospacedDigit()).foregroundStyle(theme.text3).frame(width: Self.label, alignment: .trailing)
                    GeometryReader { geometry in
                        RoundedRectangle(cornerRadius: 2).fill(theme.selected)
                            .overlay(alignment: .leading) {
                                RoundedRectangle(cornerRadius: 2).fill(Color.accentColor.opacity(0.75))
                                    .frame(width: max(1, geometry.size.width * bar.value / measure.scale))
                            }
                    }
                    .frame(height: Self.height)
                    Text(verbatim: bar.text).font(.system(size: ChromeMetrics.text(10.5)).monospacedDigit()).foregroundStyle(theme.text2).frame(width: Self.value, alignment: .leading)
                }
            }
        }
        .overlay {
            GeometryReader { geometry in
                let width = geometry.size.width - Self.label - Self.value - 12
                let lines = [(measure.request, Color.green, [3.0, 3.0]), (measure.limit, Color.red, [6.0, 2.0]), (Optional(measure.suggested), theme.text2, [1.0, 2.0])]
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    if let value = line.0 {
                        let x = Self.label + 6 + width * value / measure.scale
                        Path { path in
                            path.move(to: CGPoint(x: x, y: 0))
                            path.addLine(to: CGPoint(x: x, y: geometry.size.height))
                        }
                        .stroke(line.1, style: StrokeStyle(lineWidth: 1.25, dash: line.2.map { CGFloat($0) }))
                    }
                }
            }
            .allowsHitTesting(false)
        }
        .clipped()
    }
}

/// A namespace's Sizing as a table (K8S-N4): its workloads' containers,
/// the most requested over need first — by CPU or by memory —, each row
/// its request, the week's figure and the suggestion; 50 drawn, every one
/// in the CSV. A row opens its workload.
package struct KubeSizingTableView: View {
    package static let identifier = "kubernetes.metrics.sizing.table"

    package var reading: KubeSizingReading
    @ObservedObject package var theme: ChromeTheme
    package var save: ((KubeSizingTable.Order) -> Void)?
    package var open: ((KubeSizingTableRow) -> Void)?
    @State private var order: KubeSizingTable.Order = .cpu

    package var body: some View {
        let rows = reading.table.sorted { KubeSizingTable.ordered($0, $1, by: order) }
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Picker("", selection: $order) {
                    ForEach(KubeSizingTable.Order.allCases, id: \.self) { Text(verbatim: $0.title).tag($0) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                .accessibilityIdentifier("kubernetes.metrics.sizing.table.order")
                Spacer(minLength: 0)
                if let save {
                    Button("Save as CSV…") { save(order) }
                        .controlSize(.small)
                        .help("Every row, in this order: CPU in cores, memory in bytes")
                        .accessibilityIdentifier("kubernetes.metrics.sizing.table.csv")
                }
            }
            if let total = KubeSizingTable.total(reading.table) {
                Text(verbatim: total).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .accessibilityIdentifier("kubernetes.metrics.sizing.table.total")
            }
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 3) {
                GridRow {
                    ForEach(["Workload · container", "Pods", "CPU req → p95 → suggested", "Over", "Memory req → max → suggested", "Over"], id: \.self) { title in
                        Text(verbatim: title).font(.system(size: ChromeMetrics.text(10.5), weight: .medium)).foregroundStyle(theme.text3).fixedSize()
                    }
                }
                ForEach(rows.prefix(KubeSizingTable.shown)) { row in
                    GridRow {
                        Button {
                            open?(row)
                        } label: {
                            Text(verbatim: "\(row.said) · \(row.container)").font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                                .foregroundStyle(row.kind.isEmpty ? theme.text : theme.accentText).lineLimit(1).truncationMode(.middle)
                                .frame(minWidth: 150, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                        .disabled(row.kind.isEmpty || open == nil)
                        .help(row.kind.isEmpty ? "A pod no workload owns" : "Open its detail")
                        cell(String(row.pods))
                        cell(Self.chain(row.cpuRequest, row.cpu95, row.cpuSuggested, KubeMetricsFormat.cpu))
                        over(row.cpuSpare, KubeMetricsFormat.cpu)
                        cell(Self.chain(row.memoryRequest, row.memoryMax, row.memorySuggested, KubeMetricsFormat.memory))
                        over(row.memorySpare, KubeMetricsFormat.memory)
                    }
                    .accessibilityIdentifier("kubernetes.metrics.sizing.table.\(row.id)")
                }
            }
            if rows.count > KubeSizingTable.shown {
                Text(verbatim: "and \(rows.count - KubeSizingTable.shown) more — every row is in the CSV").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
            Text(verbatim: "Advice only: nothing is changed. Per pod — each pod's own usage, the highest pod's figure; requests as kube-state-metrics says them.")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(Self.identifier)
    }

    /// `1000m → 60m → 70m`, a dash for what wasn't read.
    package static func chain(_ request: Double?, _ figure: Double?, _ suggested: Double?, _ format: (Double) -> String) -> String {
        [request, figure, suggested].map { $0.map(format) ?? "—" }.joined(separator: " → ")
    }

    private func cell(_ text: String) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(11.5)).monospacedDigit()).foregroundStyle(theme.text2).lineLimit(1)
            .fixedSize()
    }

    private func over(_ spare: Double?, _ format: (Double) -> String) -> some View {
        let text = spare.map { $0 >= 0 ? "+" + format($0) : "−" + format(-$0) } ?? "—"
        return Text(verbatim: text).font(.system(size: ChromeMetrics.text(11.5)).monospacedDigit())
            .foregroundStyle((spare ?? 0) > 0 ? theme.orangeText : (spare ?? 0) < 0 ? TabStatusStyle.failed : theme.text3).lineLimit(1).fixedSize()
    }
}
