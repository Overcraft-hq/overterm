import Overterm
import SwiftUI

/// Settings ▸ General ▸ Security settings history (SET-N3): every change to
/// a security setting — kept or reverted from the banner, or changed in the
/// app, and where —, newest first, read from the file only while it is on
/// screen (`SecuritySettingsHistoryModel`). Read only: nothing here changes
/// a setting, and agents have no tool for it.
struct SecuritySettingsHistoryView: View {
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @ObservedObject var model: SecuritySettingsHistoryModel = .shared
    @State private var showsAll = false

    /// How many events show before Show All.
    static let firstShown = 30

    private static let dateFormat: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateStyle = .medium
        formatter.timeStyle = .medium
        return formatter
    }()

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Security settings history").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
            Text(
                "Every change to a setting held when settings.json is edited outside Overterm: kept or reverted from the banner, or changed here and where. Newest first; the last 1,000 are kept in settings-history.jsonl beside settings.json."
            )
            .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            if let problem = model.reading.problem {
                Label(problem, systemImage: "exclamationmark.triangle").font(.caption).foregroundStyle(.orange)
                    .accessibilityIdentifier("settings.securityHistory.problem")
            }
            let events = model.reading.events
            if events.isEmpty {
                Text("No change yet.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                    .accessibilityIdentifier("settings.securityHistory.empty")
            }
            let shown = showsAll ? events : Array(events.prefix(Self.firstShown))
            ForEach(Array(shown.enumerated()), id: \.offset) { index, event in
                row(event).accessibilityIdentifier("settings.securityHistory.row.\(index)")
                Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
            }
            if !showsAll, events.count > Self.firstShown {
                Button("Show All \(events.count)" as String) { showsAll = true }.buttonStyle(.link)
            }
        }
        .padding(.top, 6)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("settings.securityHistory")
        .onAppear { model.show(settings) }
        .onDisappear {
            model.hide()
            showsAll = false
        }
    }

    private func row(_ event: SecuritySettingEvent) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: event.key).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text)
                Text(verbatim: event.said).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text)
                Spacer()
                Text(verbatim: Self.dateFormat.string(from: event.date)).font(.caption).foregroundStyle(theme.dimText)
            }
            Text(verbatim: "\(event.from) → \(event.to)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
                .fixedSize(horizontal: false, vertical: true)
            ForEach(Array(event.changes.enumerated()), id: \.offset) { _, line in
                Text(verbatim: line).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .textSelection(.enabled)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}
