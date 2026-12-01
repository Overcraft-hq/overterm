import Foundation

/// ⌘F's Tabs (TERM-N4): which panes of the window printed the query — a
/// row a pane, its tab and place named, how many lines matched and the
/// newest of them. Pure: the panes' text is read on the main thread once,
/// searched off it.
package struct PaneMatch: Equatable, Sendable {
    package let tabID: UUID
    /// Reading order within its tab.
    package let paneIndex: Int
    package let tabTitle: String
    /// How many of the tab's panes there are (one: no pane named).
    package let paneCount: Int
    /// Lines that hold the query.
    package let lines: Int
    /// The newest matching line, trimmed and cut — nil where the pane's
    /// text isn't shown (it printed Terraform's secrets).
    package let context: String?

    package init(tabID: UUID, paneIndex: Int, tabTitle: String, paneCount: Int, lines: Int, context: String?) {
        self.tabID = tabID
        self.paneIndex = paneIndex
        self.tabTitle = tabTitle
        self.paneCount = paneCount
        self.lines = lines
        self.context = context
    }

    /// The row's title: the tab, and the pane when it has others.
    package var title: String { paneCount > 1 ? "\(tabTitle) · pane \(paneIndex + 1) of \(paneCount)" : tabTitle }
}

package enum PaneTextSearch {
    /// One pane's text as ⌘F read it.
    package struct Source: Sendable {
        package let tabID: UUID
        package let paneIndex: Int
        package let tabTitle: String
        package let paneCount: Int
        package let text: String
        /// Its lines are counted, never shown.
        package let hidesText: Bool

        package init(tabID: UUID, paneIndex: Int, tabTitle: String, paneCount: Int, text: String, hidesText: Bool = false) {
            self.tabID = tabID
            self.paneIndex = paneIndex
            self.tabTitle = tabTitle
            self.paneCount = paneCount
            self.text = text
            self.hidesText = hidesText
        }
    }

    /// The longest context line shown.
    package static let contextLength = 160

    /// Every pane whose text holds `query` (case and diacritics aside), in
    /// the order given — the strip's. Under two characters, none.
    package static func matches(_ query: String, in sources: [Source]) -> [PaneMatch] {
        let needle = query.trimmingCharacters(in: .whitespaces)
        guard needle.count >= 2 else { return [] }
        var found: [PaneMatch] = []
        for source in sources {
            var count = 0
            var newest: Substring?
            for line in source.text.split(separator: "\n", omittingEmptySubsequences: true)
            where line.range(of: needle, options: [.caseInsensitive, .diacriticInsensitive]) != nil {
                count += 1
                newest = line
            }
            guard count > 0, let newest else { continue }
            found.append(
                PaneMatch(
                    tabID: source.tabID, paneIndex: source.paneIndex, tabTitle: source.tabTitle, paneCount: source.paneCount,
                    lines: count, context: source.hidesText ? nil : context(newest, around: needle)))
        }
        return found
    }

    /// The line trimmed, cut around the match when it is long.
    package static func context(_ line: Substring, around needle: String) -> String {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.count > contextLength else { return trimmed }
        guard let hit = trimmed.range(of: needle, options: [.caseInsensitive, .diacriticInsensitive]) else {
            return String(trimmed.prefix(contextLength)) + "…"
        }
        let lead = trimmed.distance(from: trimmed.startIndex, to: hit.lowerBound)
        let start = trimmed.index(trimmed.startIndex, offsetBy: max(0, lead - contextLength / 3))
        let end = trimmed.index(start, offsetBy: contextLength, limitedBy: trimmed.endIndex) ?? trimmed.endIndex
        return (start > trimmed.startIndex ? "…" : "") + String(trimmed[start..<end]) + (end < trimmed.endIndex ? "…" : "")
    }
}
