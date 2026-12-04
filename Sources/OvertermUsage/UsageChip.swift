import SwiftUI

/// The strip's gauge: how much of the tightest quota is gone, at the right
/// end of the title bar. A click opens the usage pane, where the changes
/// open.
///
/// It is there as soon as an agent has written a limit down, even when
/// every window it knows about has rolled over: then it shows the gauge
/// and a dash, which is the truth — the figures are from before the
/// window started again. Nothing at all only when there is no agent on
/// this Mac, or when Settings ▸ General puts it away.
package struct UsageChip: View {
    @ObservedObject package var model: UsageModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    /// Settings ▸ General can put the gauge away.
    @ObservedObject package var settings: Settings = .shared
    package let action: () -> Void
    @State private var hovering = false

    package init(model: UsageModel, theme: ChromeTheme, settings: Settings = .shared, action: @escaping () -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self._settings = ObservedObject(wrappedValue: settings)
        self.action = action
    }

    /// "Usage (⌥⌘U)", with the key bound now.
    private var usage: String { KeyHints.help("Usage", command: "usage.show", keys: keys) }

    package var body: some View {
        if settings.usageChip, model.isAvailable {
            let shown = model.chipMeter()
            Button(action: action) {
                HStack(spacing: 5) {
                    Image(systemName: "gauge.with.needle")
                        .font(.system(size: ChromeMetrics.text(11), weight: .medium))
                        .foregroundStyle(shown.map { colour($0.meter) } ?? theme.dimText)
                    Text(verbatim: shown?.meter.reading() ?? "—")
                        .foregroundStyle(shown == nil ? theme.dimText : theme.text)
                }
                .font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .monospaced))
                .padding(.horizontal, 8)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.selected : theme.hover))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }
            // A11Y (AGT-U11): the gauge's name, and its reading in words.
            .accessibilityLabel(Text(verbatim: "Usage"))
            .accessibilityValue(
                Text(
                    verbatim: shown.map { "\($0.snapshot.provider.name) \($0.meter.name): \($0.meter.spoken())" }
                        ?? "every window the agents reported has started again since")
            )
            .accessibilityIdentifier("strip.usage")
            .help(
                shown.map { shown in
                    "\(shown.snapshot.provider.name) · \(shown.meter.name) \(shown.meter.reading()), \(shown.meter.resets()) — " + usage
                } ?? usage + " — every window the agents reported has started again since")
        }
    }

    private func colour(_ meter: UsageMeter) -> Color {
        switch meter.level() {
        case .easy: theme.dimText
        case .close: theme.orangeText
        case .spent: TabStatusStyle.failed
        }
    }
}
