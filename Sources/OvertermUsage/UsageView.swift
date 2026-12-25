import SwiftUI

/// The usage pane: what each agent has left of its quota, and what the
/// logs on this Mac say the day cost.
package struct UsageView: View {
    @ObservedObject package var model: UsageModel
    @ObservedObject package var theme: ChromeTheme
    @ObservedObject package var settings: Settings
    package let onClose: () -> Void

    package init(model: UsageModel, theme: ChromeTheme, settings: Settings, onClose: @escaping () -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self._settings = ObservedObject(wrappedValue: settings)
        self.onClose = onClose
    }

    private var showsCost: Bool { settings.usageCost }

    package var body: some View {
        VStack(spacing: 0) {
            header
            if model.providers.isEmpty {
                placeholder
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        if showsCost { scope }
                        ForEach(model.providers) { provider in
                            card(provider)
                        }
                        if showsCost, model.providers.count > 1 { total }
                        if showsCost, !model.breakdown.isEmpty { breakdown }
                        unreadable
                        footnote
                    }
                    .padding(12)
                }
            }
        }
        .background(theme.panelGround)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    private var header: some View {
        HStack(spacing: 6) {
            Text("Usage").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
            if model.isRefreshing { ProgressView().controlSize(.small).scaleEffect(0.6).frame(width: 12, height: 12) }
            Spacer(minLength: 0)
            Button(action: { model.refresh(force: true) }) {
                Image(systemName: "arrow.clockwise").font(.system(size: ChromeMetrics.text(10), weight: .medium))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .help("Ask the agents again")
            .accessibilityLabel(Text(verbatim: "Refresh Usage"))
            .accessibilityIdentifier("usage.refresh")
            Button(action: onClose) {
                Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(10), weight: .medium))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .help("Close")
            .accessibilityLabel(Text(verbatim: "Close Usage"))
            .accessibilityIdentifier("usage.close")
        }
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(30))
    }

    private var placeholder: some View {
        VStack(spacing: 6) {
            Image(systemName: "gauge.with.needle").font(.system(size: ChromeMetrics.text(20))).foregroundStyle(theme.text3)
            Text("Nothing to track yet")
                .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                .foregroundStyle(theme.text2)
            Text("Run an agent whose usage is read here and its limits show up.")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 24)
            readability(UsageReadability.all)
                .padding(.horizontal, 16)
                .padding(.top, 8)
                .accessibilityIdentifier("usage.readability")
            Spacer()
        }
        .padding(.top, 40)
        .frame(maxWidth: .infinity)
    }

    private var scope: some View {
        Picker("", selection: $model.scope) {
            ForEach(UsageScope.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
    }

    private func card(_ snapshot: UsageSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: snapshot.provider.symbol)
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(snapshot.provider.tint)
                    .frame(width: 16)
                Text(verbatim: snapshot.provider.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                if let plan = snapshot.plan {
                    Text(verbatim: plan.capitalized)
                        .font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                        .foregroundStyle(theme.text2)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(Capsule().fill(theme.iconBg))
                }
                Spacer(minLength: 0)
                if let asOf = snapshot.metersAsOf {
                    Text(verbatim: UsageFormat.age(asOf))
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.text3)
                        .help("What the provider last wrote down. It only refreshes while the agent runs.")
                }
            }
            ForEach(snapshot.meters) { meter in
                bar(meter)
            }
            if snapshot.isStale(), let asOf = snapshot.metersAsOf {
                Text(
                    verbatim: snapshot.provider == .claude
                        ? "Every window above ended after Claude wrote these down \(UsageFormat.age(asOf)). It only writes them when it asks — /usage in Claude Code refreshes them."
                        : "Written \(UsageFormat.age(asOf)); every window above has started again since."
                )
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            }
            if let note = snapshot.note {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            }
            if showsCost { spend(snapshot.spend) }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.card))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(theme.border))
    }

    private func bar(_ meter: UsageMeter) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text(verbatim: meter.name).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                Spacer(minLength: 0)
                if let used = meter.usedDollars, let limit = meter.limitDollars {
                    Text(verbatim: "\(UsageFormat.money(used)) of \(UsageFormat.money(limit))")
                        .font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                        .foregroundStyle(theme.text3)
                }
                Text(verbatim: meter.reading())
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                    .foregroundStyle(colour(meter))
            }
            GeometryReader { geometry in
                ZStack(alignment: .leading) {
                    Capsule().fill(theme.segIdle.opacity(0.35))
                    Capsule().fill(colour(meter)).frame(width: max(0, geometry.size.width * meter.fraction()))
                }
            }
            .frame(height: 5)
            Text(verbatim: meter.resets()).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
        }
        // A11Y (AGT-U11): one gauge, its name and what the bar and its colour say.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "\(meter.name): \(meter.spoken())"))
        .accessibilityIdentifier("usage.meter")
    }

    private func colour(_ meter: UsageMeter) -> Color {
        switch meter.level() {
        case .easy: theme.accentText
        case .close: theme.orangeText
        case .spent: TabStatusStyle.failed
        }
    }

    @ViewBuilder private func spend(_ spend: UsageSpend) -> some View {
        if spend.tokens.total > 0 {
            HStack(spacing: 6) {
                if let dollars = spend.dollars {
                    Text(verbatim: UsageFormat.money(dollars))
                        .font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                        .foregroundStyle(theme.text)
                }
                Text(verbatim: "\(TokenCount.text(spend.tokens.total)) tokens")
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    .foregroundStyle(theme.text2)
                Text(verbatim: "· everything on this Mac")
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(theme.text3)
                Spacer(minLength: 0)
                if !spend.models.isEmpty {
                    Text(verbatim: spend.models.map(ModelPricing.shortName).joined(separator: ", "))
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.text3)
                        .lineLimit(1)
                }
            }
            if spend.unpriced > 0 {
                Text(verbatim: "\(TokenCount.text(spend.unpriced)) tokens of a model with no price here")
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(theme.text3)
            }
        }
    }

    @ViewBuilder private var total: some View {
        let spend = model.providers.map(\.spend).reduce(UsageSpend(), +)
        if let dollars = spend.dollars {
            HStack {
                Text(verbatim: "\(model.scope.title), both").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                Spacer(minLength: 0)
                Text(verbatim: UsageFormat.money(dollars))
                    .font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                    .foregroundStyle(theme.text)
            }
            .padding(.horizontal, 10)
        }
    }

    private var breakdownTitle: some View {
        Text("Where it went").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text)
            .lineLimit(1)
            .fixedSize()
    }

    private func cutPicker(_ offered: [UsageCut]) -> some View {
        Picker("", selection: $model.cut) {
            ForEach(offered) { Text($0.title).tag($0) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
    }

    /// Where the spend went (AGT-N3): a day's bars, or the worktrees,
    /// sessions and models it went to — from the logs already read.
    @ViewBuilder private var breakdown: some View {
        let offered = UsageCut.offered(for: model.scope)
        let cut = offered.contains(model.cut) ? model.cut : .worktree
        let all = model.breakdown
        VStack(alignment: .leading, spacing: 8) {
            // The title beside the picker while both fit on one line, else
            // above it — never squeezed into a letter-wide column.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 6) {
                    breakdownTitle
                    Spacer(minLength: 0)
                    cutPicker(offered)
                }
                VStack(alignment: .leading, spacing: 6) {
                    breakdownTitle
                    cutPicker(offered)
                }
            }
            if cut == .day {
                days(all.byDay(from: model.scope.start()))
            } else {
                let rows: [UsageBreakdown.Row] =
                    switch cut {
                    case .session: all.bySession(roots: model.worktreeRoots)
                    case .model: all.byModel()
                    default: all.byWorktree(roots: model.worktreeRoots)
                    }
                ForEach(rows.prefix(Self.shownRows)) { row in breakdownRow(row) }
                if rows.count > Self.shownRows {
                    Text(verbatim: "and \(rows.count - Self.shownRows) more")
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.text3)
                }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.card))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(theme.border))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("usage.breakdown")
    }

    private static let shownRows = 8

    private func breakdownRow(_ row: UsageBreakdown.Row) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            if let provider = row.provider {
                Image(systemName: provider.symbol).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(provider.tint).frame(width: 14)
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: row.title).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                if let detail = row.detail {
                    Text(verbatim: detail).font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.middle)
                }
            }
            Spacer(minLength: 0)
            Text(verbatim: row.spend.dollars.map(UsageFormat.money) ?? "\(TokenCount.text(row.spend.tokens.total)) tokens")
                .font(.system(size: ChromeMetrics.text(11), weight: .medium, design: .monospaced))
                .foregroundStyle(theme.text)
        }
        .help(row.last.map { "Last spent \(UsageFormat.age($0))" } ?? "")
        .accessibilityIdentifier("usage.row.\(row.id)")
    }

    private func days(_ days: [UsageBreakdown.Day]) -> some View {
        let dollars = UsageBreakdown.barsInDollars(days)
        let top = max(days.map { $0.value(inDollars: dollars) }.max() ?? 0, 0.000_001)
        let label = DateFormatter()
        label.setLocalizedDateFormatFromTemplate(days.count > 8 ? "d" : "EEE")
        return VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .bottom, spacing: days.count > 8 ? 2 : 6) {
                ForEach(days) { day in
                    VStack(spacing: 2) {
                        RoundedRectangle(cornerRadius: 2)
                            .fill(theme.accentText.opacity(day.spend.tokens.total > 0 ? 0.85 : 0.2))
                            .frame(height: max(2, 60 * day.value(inDollars: dollars) / top))
                        if days.count <= 8 || Calendar.current.component(.weekday, from: day.day) == 2 {
                            Text(verbatim: label.string(from: day.day)).font(.system(size: ChromeMetrics.text(8))).foregroundStyle(theme.text3)
                        } else {
                            Text(verbatim: " ").font(.system(size: ChromeMetrics.text(8)))
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .help(
                        "\(label.string(from: day.day)): "
                            + (day.spend.dollars.map(UsageFormat.money) ?? "") + " \(TokenCount.text(day.spend.tokens.total)) tokens")
                }
            }
            .frame(height: 76, alignment: .bottom)
            .accessibilityIdentifier("usage.days")
            Text(verbatim: dollars ? "Each day at list prices." : "Tokens a day: some have no price here.")
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.text3)
        }
    }

    /// The agents without a card: a readable one that wrote nothing yet,
    /// the rest plainly "usage not readable" (AGT-U10).
    @ViewBuilder private var unreadable: some View {
        let lines = UsageReadability.missing(shown: model.providers.map(\.provider))
        if !lines.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("Not shown here")
                    .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    .foregroundStyle(theme.text2)
                readability(lines)
            }
            .accessibilityIdentifier("usage.unreadable")
        }
    }

    /// One line an agent, a tick for what is read and a dash for what isn't.
    private func readability(_ lines: [UsageReadability.Line]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(lines) { line in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: line.readable ? "checkmark" : "minus")
                        .font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                        .foregroundStyle(theme.text3)
                        .frame(width: 10)
                        .accessibilityHidden(true)
                    Text(verbatim: line.text)
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.text3)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var footnote: some View {
        Text(
            verbatim: showsCost
                ? "The percentages are the providers' own. The money is this Mac's logs at list API prices — an estimate, not your bill."
                : "The percentages are the providers' own, read from their logs on this Mac."
        )
        .font(.system(size: ChromeMetrics.text(10)))
        .foregroundStyle(theme.text3)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.top, 2)
    }
}
