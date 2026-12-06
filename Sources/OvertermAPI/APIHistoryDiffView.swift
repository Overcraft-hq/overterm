import SwiftUI

/// An earlier response against the latest (API-G3): the status, headers
/// and body, as a unified diff.
struct APIHistoryDiffView: View {
    let older: APIHistoryEntry
    let difference: (text: String, added: Int, removed: Int)?
    @ObservedObject var theme: ChromeTheme
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "The response at \(APIHistory.time(older.sent)) against the latest")
                .font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            if let difference, !difference.text.isEmpty {
                Text(verbatim: "+\(difference.added) −\(difference.removed) lines")
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(theme.text2)
                APICodeView(text: .constant(difference.text), language: nil, editable: false, accessibilityIdentifier: "apiHistoryDiff", findable: true)
                    .frame(minWidth: 560, minHeight: 360)
            } else {
                Text(difference == nil ? "There is no later response to compare it with." : "The same status, headers and body.")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text2)
                    .accessibilityIdentifier("apiHistoryDiff")
            }
            HStack {
                if older.cut {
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
