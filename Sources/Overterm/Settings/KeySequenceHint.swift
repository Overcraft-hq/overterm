import SwiftUI

/// While the first of two keys waits for the second: what may follow, at
/// the window's foot. It takes no press and no keyboard.
package struct KeySequenceHint: View {
    @ObservedObject private var model: KeySequenceModel
    @ObservedObject private var theme: ChromeTheme

    package init(model: KeySequenceModel, theme: ChromeTheme) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    /// As many as fit without covering the window; the rest counted.
    package static let limit = 12

    package var body: some View {
        if let pending = model.pending {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    key(pending.first.display)
                    Text(verbatim: "then…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                    Spacer(minLength: 20)
                    Text(verbatim: "esc cancels").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                }
                ForEach(pending.next.prefix(Self.limit)) { binding in
                    HStack(spacing: 8) {
                        key(binding.sequence.second.display)
                        Text(verbatim: binding.title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1)
                        Spacer(minLength: 0)
                    }
                }
                if pending.next.count > Self.limit {
                    Text(verbatim: "+\(pending.next.count - Self.limit) more").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                }
            }
            .padding(12)
            .frame(width: 300)
            .background(RoundedRectangle(cornerRadius: ChromeRadius.panel).fill(theme.strip))
            .overlay(RoundedRectangle(cornerRadius: ChromeRadius.panel).strokeBorder(theme.border))
            .shadow(color: .black.opacity(0.25), radius: 12, y: 4)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("keySequence.hint")
        }
    }

    private func key(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .rounded))
            .foregroundStyle(theme.text)
            .padding(.horizontal, 6)
            .frame(minWidth: 36, minHeight: ChromeMetrics.row(20))
            .background(RoundedRectangle(cornerRadius: ChromeRadius.badge).fill(theme.iconBg))
    }
}

/// Lets every press through to what is under it.
package final class KeySequenceHostingView: NSHostingView<KeySequenceHint> {
    package override var acceptsFirstResponder: Bool { false }
    package override func hitTest(_ point: NSPoint) -> NSView? { nil }
}
