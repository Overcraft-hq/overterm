import SwiftUI

/// Two responses of a request compared, in a sheet: an earlier one
/// against the latest (API-G3), or the baseline against the latest
/// (API-N1) — the status, headers and body as a unified diff.
package struct APIComparison: Identifiable {
    package let id = UUID()
    /// "The response at 10:02:11 against the latest".
    package let title: String
    /// Nil: there was nothing to compare with.
    package let difference: (text: String, added: Int, removed: Int)?
    /// A body was cut at `APIHistory.bodyLimit`.
    package let cut: Bool
    /// What the comparison leaves out, said under it.
    package let note: String?

    package init(title: String, difference: (text: String, added: Int, removed: Int)?, cut: Bool, note: String? = nil) {
        self.title = title
        self.difference = difference
        self.cut = cut
        self.note = note
    }
}

struct APIHistoryDiffView: View {
    let comparison: APIComparison
    @ObservedObject var theme: ChromeTheme
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: comparison.title)
                .font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            if let note = comparison.note {
                Text(verbatim: note)
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(theme.text3)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let difference = comparison.difference, !difference.text.isEmpty {
                Text(verbatim: "+\(difference.added) −\(difference.removed) lines")
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(theme.text2)
                APICodeView(text: .constant(difference.text), language: nil, editable: false, accessibilityIdentifier: "apiHistoryDiff", findable: true)
                    .frame(minWidth: 560, minHeight: 360)
            } else {
                Text(comparison.difference == nil ? "There is no later response to compare it with." : "The same status, headers and body.")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text2)
                    .accessibilityIdentifier("apiHistoryDiff")
            }
            HStack {
                if comparison.cut {
                    Text(verbatim: "Bodies are kept up to \(APIHistory.bodyLimit) characters.")
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.text3)
                }
                Spacer()
                Button("Done", action: close).keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
    }
}
