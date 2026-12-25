import Foundation

/// What a waiting tab asks, in place of its title — the strip, the Tabs
/// panel and Tab Peek alike — until it is answered. Read from the mark's
/// note, which the window already holds; nothing is read for it.
package enum TabQuestion {
    /// The question on one line: nil unless the tab waits and its note says
    /// something. A notification's note starts with who sent it ("Claude
    /// Code — needs your permission"): the tab's icon says that already, so
    /// an agent's name is left out. Pure.
    package static func text(_ activity: TabActivity, limit: Int = 120) -> String? {
        guard activity.mark == .waiting, let note = activity.note else { return nil }
        var line = note.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        for name in Agent.allCases.flatMap({ [$0.productName, $0.name] }) {
            let sender = name + " — "
            guard line.hasPrefix(sender), line.count > sender.count else { continue }
            line = String(line.dropFirst(sender.count))
            line = line.prefix(1).uppercased() + line.dropFirst()
            break
        }
        guard !line.isEmpty else { return nil }
        return line.count > limit ? String(line.prefix(limit - 1)) + "…" : line
    }
}

extension Tab {
    /// The question shown in place of the title now: not with it switched
    /// off (`appearance.tabQuestion`), nor while presenting — a shared
    /// screen shows no agent's words.
    package var shownQuestion: String? {
        guard ChromeMetrics.tabQuestion, !SplitHostView.presenting else { return nil }
        return TabQuestion.text(activity)
    }
}
