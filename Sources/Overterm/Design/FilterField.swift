import SwiftUI

/// A list page's filter: its symbol, the words, and a × once there are some,
/// on the quiet ground. What the keyboard does in it — focus, ↩, Esc — is the
/// page's, added to the text field by `field`.
package struct FilterField<Leading: View, Field: View>: View {
    package enum Width {
        case fixed(CGFloat)
        /// Narrower before the controls beside it are pushed out.
        case upTo(CGFloat)
    }

    private let prompt: String
    @Binding private var text: String
    private let width: Width
    private let clear: Clear?
    @ObservedObject private var theme: ChromeTheme
    private let leading: Leading
    private let field: (FilterFieldText) -> Field

    /// The ×: what it does, and what a scenario calls it.
    package struct Clear {
        package let identifier: String
        package let perform: () -> Void

        package init(identifier: String, perform: @escaping () -> Void) {
            self.identifier = identifier
            self.perform = perform
        }
    }

    package init(
        _ prompt: String, text: Binding<String>, width: Width, clear: Clear? = nil, theme: ChromeTheme,
        @ViewBuilder leading: () -> Leading, @ViewBuilder field: @escaping (FilterFieldText) -> Field
    ) {
        self.prompt = prompt
        self._text = text
        self.width = width
        self.clear = clear
        self._theme = ObservedObject(wrappedValue: theme)
        self.leading = leading()
        self.field = field
    }

    package var body: some View {
        sized(
            HStack(spacing: ChromeSpace.tight) {
                leading
                field(FilterFieldText(prompt: prompt, text: $text))
                if let clear, !text.isEmpty {
                    Button(action: clear.perform) {
                        Image(systemName: "xmark.circle.fill").font(ChromeText.supporting.font()).foregroundStyle(theme.text3)
                    }
                    .buttonStyle(.plain).help("Clear the filter").accessibilityLabel("Clear the filter")
                    .accessibilityIdentifier(clear.identifier)
                }
            }
            .padding(.horizontal, ChromeSpace.regular)
        )
        .quietGround(theme)
    }

    @ViewBuilder private func sized(_ content: some View) -> some View {
        switch width {
        case .fixed(let width): content.frame(width: width, height: 26)
        case .upTo(let width): content.frame(minWidth: 110, idealWidth: width, maxWidth: width, minHeight: 24, maxHeight: 24)
        }
    }
}

extension FilterField where Leading == FilterFieldSymbol {
    /// With the filter's own symbol before it.
    package init(
        _ prompt: String, text: Binding<String>, width: Width, clear: Clear? = nil, theme: ChromeTheme,
        @ViewBuilder field: @escaping (FilterFieldText) -> Field
    ) {
        self.init(prompt, text: text, width: width, clear: clear, theme: theme, leading: { FilterFieldSymbol(theme: theme) }, field: field)
    }
}

/// The text field itself, plain, in a row's size.
package struct FilterFieldText: View {
    let prompt: String
    @Binding var text: String

    package var body: some View {
        TextField(prompt, text: $text).textFieldStyle(.plain).font(ChromeText.body.font())
    }
}

package struct FilterFieldSymbol: View {
    @ObservedObject var theme: ChromeTheme

    package var body: some View {
        Image(systemName: "line.3.horizontal.decrease").font(ChromeText.label.font()).foregroundStyle(theme.text3)
    }
}
