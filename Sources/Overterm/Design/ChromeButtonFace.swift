import SwiftUI

/// How a page's button looks: its symbol, its word when there is room, on a
/// quiet fill — red when it destroys something. The label of a plain
/// `Button` or `Menu`, so both look the same.
package struct ChromeButtonFace: View {
    private let title: String
    private let symbol: String
    private let labelled: Bool
    private let destructive: Bool
    @ObservedObject private var theme: ChromeTheme

    package init(_ title: String, symbol: String, labelled: Bool = true, destructive: Bool = false, theme: ChromeTheme) {
        self.title = title
        self.symbol = symbol
        self.labelled = labelled
        self.destructive = destructive
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        HStack(spacing: ChromeSpace.tight) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10.5)))
            if labelled { Text(title).font(.system(size: ChromeMetrics.text(11.5))).lineLimit(1).fixedSize() }
        }
        .foregroundStyle(destructive ? TabStatusStyle.failed : theme.text)
        .padding(.horizontal, labelled ? ChromeSpace.regular : 0)
        .frame(minWidth: labelled ? nil : 26, minHeight: 24, maxHeight: 24)
        .background(RoundedRectangle(cornerRadius: ChromeRadius.control).fill(destructive ? TabStatusStyle.failed.opacity(0.12) : theme.rowHover))
        .contentShape(Rectangle())
    }
}
