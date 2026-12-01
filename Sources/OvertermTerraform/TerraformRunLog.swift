import AppKit
import SwiftUI

/// A run's log as the slot shows it (TF-U8): every line kept, in a log
/// view that selects and copies across lines, a filter over it, and what
/// the cap let go said — never cut silently. The lines arrive masked.
package enum TerraformRunLog {
    /// `lines` appended, the oldest let go past `max`; `dropped` counts them.
    package static func append(_ lines: [String], to log: inout [String], dropped: inout Int, max: Int) {
        log.append(contentsOf: lines)
        guard log.count > max else { return }
        let over = log.count - max
        log.removeFirst(over)
        dropped += over
    }

    /// The lines holding `filter`, case aside; all of them when it is blank.
    package static func filtered(_ lines: [String], _ filter: String) -> [String] {
        let needle = filter.trimmingCharacters(in: .whitespaces)
        guard !needle.isEmpty else { return lines }
        return lines.filter { $0.range(of: needle, options: .caseInsensitive) != nil }
    }

    /// What the header says of the lines let go.
    package static func droppedNote(_ dropped: Int) -> String? {
        guard dropped > 0 else { return nil }
        return dropped == 1 ? "1 earlier line not kept" : "\(dropped) earlier lines not kept"
    }

    /// What it says of the filter: how many of how many.
    package static func filterNote(shown: Int, of total: Int, filter: String) -> String? {
        filter.trimmingCharacters(in: .whitespaces).isEmpty ? nil : "\(shown) of \(total) lines"
    }
}

/// A run's log: the note, the filter, the lines in a `LogTextView`.
package struct TerraformLogView: View {
    let lines: [String]
    let dropped: Int
    @ObservedObject var theme: ChromeTheme
    let identifier: String
    @State private var filter = ""

    package init(lines: [String], dropped: Int, theme: ChromeTheme, identifier: String) {
        self.lines = lines
        self.dropped = dropped
        self.theme = theme
        self.identifier = identifier
    }

    package var body: some View {
        let shown = TerraformRunLog.filtered(lines, filter)
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text("LOG").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
                if let note = TerraformRunLog.droppedNote(dropped) {
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                        .accessibilityIdentifier(identifier + ".dropped")
                }
                if let note = TerraformRunLog.filterNote(shown: shown.count, of: lines.count, filter: filter) {
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                }
                Spacer(minLength: 0)
                TextField("Filter the log", text: $filter).textFieldStyle(.roundedBorder).font(.system(size: ChromeMetrics.text(11)))
                    .frame(maxWidth: 160).accessibilityIdentifier(identifier + ".filter")
            }
            .padding(.horizontal, 12)
            LogTextView(
                count: shown.count, revision: filter.hashValue &+ dropped,
                render: { range in
                    let color = NSColor(theme.text2)
                    return shown[range].map {
                        NSAttributedString(string: $0, attributes: [.font: LogStyle.font, .foregroundColor: color])
                    }
                }, wrap: true, follow: true, identifier: identifier)
        }
    }
}
