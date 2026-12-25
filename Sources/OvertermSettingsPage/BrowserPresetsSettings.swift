import Overterm
import SwiftUI

/// Settings ▸ Browser's top: the two postures, each writing ordinary
/// settings at once, and which one the settings match now — or Custom.
struct BrowserPresetsSettings: View {
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        let matching = BrowserPreset.matching { settings.value($0) }
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Set Up the Browser").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
                Spacer()
                Text(verbatim: matching.map { "Now: \($0.title)" } ?? "Now: Custom")
                    .font(.caption).foregroundStyle(theme.dimText)
                    .accessibilityIdentifier("browserPresetMatching")
            }
            HStack(alignment: .top, spacing: 12) {
                ForEach(BrowserPreset.allCases, id: \.self) { preset in
                    VStack(alignment: .leading, spacing: 4) {
                        Button(preset.title) {
                            for (key, value) in preset.values { settings.set(key, value, by: .settingsPage) }
                        }
                        .disabled(matching == preset)
                        .accessibilityIdentifier("browserPreset-\(preset.rawValue)")
                        Text(verbatim: preset.summary).font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: 260, alignment: .leading)
                }
            }
        }
        .padding(.bottom, 10)
    }
}
