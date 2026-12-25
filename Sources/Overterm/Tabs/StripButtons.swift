import SwiftUI

/// The buttons at the strip's right end a person can do without: each a
/// setting, hidden by right-click as the rail's icons are and brought back
/// by the same menu or Settings ▸ Appearance ▸ Toolbar. What needs somebody
/// — an agent waiting, an update, suspended tabs, a group put away — has no
/// Hide: its chip is the only sign of it.
package enum StripButton: String, CaseIterable, Sendable {
    case pullRequest, branchNote, browser, simulator, changes, usage

    package var title: String {
        switch self {
        case .pullRequest: "Pull Request"
        case .branchNote: "Branch Note"
        case .browser: "Browser"
        case .simulator: "Simulator"
        case .changes: "Changes"
        case .usage: "Usage"
        }
    }

    /// The setting that shows it; the gauge had one already.
    package var key: String {
        switch self {
        case .pullRequest: "appearance.stripPullRequest"
        case .branchNote: "appearance.stripBranchNote"
        case .browser: "appearance.stripBrowser"
        case .simulator: "appearance.stripSimulator"
        case .changes: "appearance.stripChanges"
        case .usage: "general.usageChip"
        }
    }

    @MainActor package var isShown: Bool { Settings.shared.bool(key) }
    @MainActor package static var hidden: [StripButton] { allCases.filter { !$0.isShown } }
}

/// What a right-click at the strip's right end lands on: a button, or the
/// rest of the end (the +), where only the hidden ones are offered.
package enum StripEnd: Hashable {
    case button(StripButton)
    case whole
}

/// Where each is drawn, for the window's right-click monitor.
package struct StripEndFramesKey: PreferenceKey {
    package static let defaultValue: [StripEnd: CGRect] = [:]

    package static func reduce(value: inout [StripEnd: CGRect], nextValue: () -> [StripEnd: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

extension View {
    func stripEnd(_ place: StripEnd) -> some View {
        background {
            GeometryReader { proxy in
                Color.clear.preference(key: StripEndFramesKey.self, value: [place: proxy.frame(in: .named(TabFramesKey.space))])
            }
        }
    }
}
