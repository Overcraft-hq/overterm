import Foundation

/// One tab closed in this window, enough to open it again (TERM-G4): its
/// layout, folders, title, colour, island and pins as the session keeps
/// them, and each shell pane's text taken as it closed. Memory only — the
/// text is written to a file only when the tab is reopened, for the
/// launcher to print, and it deletes it.
///
/// What comes back is a new shell in each folder with the text printed
/// again; nothing that ran in it does. An agent's pane comes back a shell
/// (its conversation isn't resumed), and a pane that printed Terraform's
/// secrets comes back without its text — the session's own rules.
package struct ClosedTab {
    /// The tab as the session saves it, its texts named by `token(_:)`
    /// instead of a file, no island index and no agent to resume.
    package var state: SessionState.TabState
    /// Each pane's text, in reading order; nil where none is kept.
    package var texts: [String?]
    /// The island it was in, joined again while it is still open.
    package var groupID: UUID?
    /// The tab before it in the strip, to go back next to.
    package var after: UUID?
    package var title: String

    package init(state: SessionState.TabState, texts: [String?], groupID: UUID? = nil, after: UUID? = nil, title: String) {
        self.state = state
        self.texts = texts
        self.groupID = groupID
        self.after = after
        self.title = title
    }

    /// The name a pane's text goes by until it is written out.
    package static func token(_ index: Int) -> String { "closed-pane-\(index)" }

    /// The pane `token` names, if it is one.
    package static func index(of token: String?) -> Int? {
        guard let token, token.hasPrefix("closed-pane-") else { return nil }
        return Int(token.dropFirst("closed-pane-".count))
    }

    /// Whether a pane's text is kept: a shell's, never an agent's, never
    /// one that printed what Terraform keeps secret (5.6 rule 6).
    package static func keepsText(agent: Bool, terraformSensitive: Bool) -> Bool {
        !agent && !terraformSensitive
    }

    /// The state to rebuild from: each token replaced by what `write`
    /// makes of its pane's text (a file's name, or nil).
    package func resolved(_ write: (String) -> String?) -> SessionState.TabState {
        func name(_ token: String?) -> String? {
            guard let i = Self.index(of: token), texts.indices.contains(i), let text = texts[i] else { return nil }
            return write(text)
        }
        var state = state
        state.scrollback = name(state.scrollback)
        state.panes = state.panes.map { $0.mappingScrollback(name) }
        return state
    }
}

/// The tabs closed in one window, newest last, `limit` at most.
package struct ClosedTabs {
    package static let limit = 10
    package private(set) var tabs: [ClosedTab] = []

    package init() {}

    package var isEmpty: Bool { tabs.isEmpty }
    package var last: ClosedTab? { tabs.last }

    package mutating func push(_ tab: ClosedTab) {
        tabs.append(tab)
        if tabs.count > Self.limit { tabs.removeFirst(tabs.count - Self.limit) }
    }

    package mutating func pop() -> ClosedTab? { tabs.popLast() }
}

extension SessionState.PaneLayout {
    /// The same layout, each pane's saved text renamed by `rename`.
    package func mappingScrollback(_ rename: (String?) -> String?) -> Self {
        switch self {
        case .pane(let directory, let scrollback):
            .pane(directory: directory, scrollback: rename(scrollback))
        case .split(let axis, let ratio, let first, let second):
            .split(axis: axis, ratio: ratio, first: first.mappingScrollback(rename), second: second.mappingScrollback(rename))
        }
    }
}
