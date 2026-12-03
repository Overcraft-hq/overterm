import SwiftUI

/// `:` over a list page (`ResourceCommandBar`): what is typed, and the
/// sections the word completes to. The field is the palette's
/// (`PaletteField`); Kubernetes' bar looks the same (`KubeCommandBarView`).
package struct ResourceCommandBarView: View {
    @Binding package var bar: ResourceCommandBar?
    @ObservedObject package var theme: ChromeTheme
    package var placeholder: String
    /// The page's id: `docker.command`, `activity.command`.
    package var identifier: String
    package var onRun: () -> Void
    package var onClose: () -> Void

    package init(
        bar: Binding<ResourceCommandBar?>, theme: ChromeTheme, placeholder: String, identifier: String, onRun: @escaping () -> Void,
        onClose: @escaping () -> Void
    ) {
        _bar = bar
        self.theme = theme
        self.placeholder = placeholder
        self.identifier = identifier
        self.onRun = onRun
        self.onClose = onClose
    }

    package var body: some View {
        if let current = bar {
            ZStack(alignment: .top) {
                Color.black.opacity(0.001).onTapGesture { onClose() }
                card(current)
            }
        }
    }

    private func card(_ current: ResourceCommandBar) -> some View {
        let results = current.results
        return VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(verbatim: ":").font(.system(size: ChromeMetrics.text(15), weight: .semibold, design: .monospaced)).foregroundStyle(theme.accentText)
                PaletteField(
                    text: Binding(get: { bar?.text ?? "" }, set: { bar?.text = $0 }),
                    onMove: { bar?.move($0) },
                    onSubmit: { _ in onRun() },
                    onCancel: { onClose() },
                    onTab: { _ in bar?.complete() },
                    backtabSteps: false,
                    placeholder: placeholder,
                    textColor: NSColor(theme.text), focusesOnAppear: true, fontSize: 14
                )
                .accessibilityIdentifier(identifier + ".field")
            }
            .padding(.horizontal, 14)
            .frame(height: 42)
            if let problem = current.problem {
                Divider().opacity(0.4)
                Text(verbatim: problem).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.failed).padding(.horizontal, 14)
                    .padding(.vertical, 6)
                    .accessibilityIdentifier(identifier + ".problem")
            }
            if !results.isEmpty {
                Divider().opacity(0.4)
                VStack(alignment: .leading, spacing: 1) {
                    ForEach(Array(results.enumerated()), id: \.element.id) { offset, completion in
                        row(completion, highlighted: offset == current.index)
                            .onTapGesture {
                                bar?.index = offset
                                bar?.complete()
                            }
                    }
                }
                .padding(6)
            }
        }
        .frame(width: 440)
        .background(RoundedRectangle(cornerRadius: 12).fill(theme.menu).shadow(radius: 20))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(theme.menuEdge))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }

    private func row(_ completion: ResourceCommandBar.Completion, highlighted: Bool) -> some View {
        HStack(spacing: 8) {
            Text(verbatim: completion.text).font(.system(size: ChromeMetrics.text(12.5), design: .monospaced)).foregroundStyle(theme.text).lineLimit(1)
            Spacer(minLength: 8)
            Text(verbatim: completion.detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
        }
        .padding(.horizontal, 10)
        .frame(height: 26)
        .background(RoundedRectangle(cornerRadius: 7).fill(highlighted ? theme.selected : .clear))
        .contentShape(Rectangle())
    }
}
