import Foundation

package struct PaletteItem: Identifiable {
    package enum Group: String, CaseIterable {
        case history = "History"
        case snippet = "Snippet"
        case action = "Action"
        case tab = "Tab"
        case worktree = "Worktree"
        /// Containers and compose projects (⌃⌘P scopes the palette to them).
        case container = "Docker"
        /// Contexts, namespaces and pods (⌃⌘J scopes the palette to them).
        case kubernetes = "Kubernetes"
        /// Roots and their workspaces (⌃⌘E scopes the palette to them).
        case terraform = "Terraform"
        /// Listening ports and the busiest processes (⌃⌘A scopes the palette to them).
        case activity = "Activity"
        /// The API client's requests, of the collection it has read already.
        case api = "API"
        /// The vault's notes by name or alias, and Create Note (NOTE-N5).
        case note = "Note"
        /// Settings, each opening ⌘, on its row — a plain on/off one
        /// turned on or off in place (`PaletteSettings`).
        case setting = "Setting"
        /// Settings ▸ Themes' themes: Return applies one, as the gallery does.
        case theme = "Theme"
        /// The verbs of the row selected on the page that shows (Docker's,
        /// Kubernetes', Activity's): its right-click menu as rows.
        case selection = "Selected"
        /// The browser's history: pages visited, by frecency (daily driver).
        case webHistory = "Web History"

        /// The scopes the field offers, in the order the designs have them.
        package static let scopes: [Group] = [.history, .snippet, .action, .setting, .container, .kubernetes, .terraform, .activity]
    }

    package let id: String
    package let group: Group
    package let title: String
    /// What it is, and the key that does it now (`PaletteCommands.withLiveKeys`).
    package var subtitle: String?
    /// The command it does (`KeyCommands`): the key its row says is that
    /// command's as bound now, never one written into `subtitle`.
    package var command: String?
    package let symbol: String
    /// What the detail pane says about it, if anything: when it last ran,
    /// how it went, where.
    package var detail: String?
    /// How it went last time, for the glyph beside a history row.
    package var failed: Bool?
    /// `{{name}}`s to fill in before it can run (snippets).
    package var placeholders: [String] = []
    /// `run`: Return (true) vs ⌥Return (false). Snippets and history care.
    package let perform: @MainActor (_ run: Bool, _ values: [String: String]) -> Void
    /// A history row's Forget: out of the history.
    package var forget: (@MainActor () -> Void)?
    /// Why it can't be done now (a row's verb greyed in its menu): drawn
    /// dimmed with the reason, and Return does nothing but beep.
    package var unavailable: String?
    /// More it is found by, never shown: a setting's key ("editor.vimMode"),
    /// its Ghostty option ("font-size"). Matched as the subtitle is.
    package var keywords: String?
    /// What Return does with it, when not its group's (`PaletteView.verb`).
    package var verb: String?
    /// What ⌥Return does with it, for the hint row; nil, no hint.
    package var alternate: String?
    /// What Return lists in the palette's place instead of doing anything:
    /// a setting's values, one to pick. Made as it is asked for.
    package var choices: (@MainActor () -> [PaletteItem])?
    /// As `choices`, of a list too long to rank a row at a time: the rows
    /// for what is typed, best first — few enough to draw.
    package var search: (@MainActor (_ query: String) -> [PaletteItem])?
    /// What the field says while its choices are listed.
    package var prompt: String?
    /// The id of the one in use among them, highlighted first.
    package var chosen: (@MainActor () -> String)?

    package init(
        id: String, group: Group, title: String, subtitle: String?, symbol: String, detail: String? = nil, failed: Bool? = nil, placeholders: [String] = [],
        command: String? = nil, perform: @escaping @MainActor (_ run: Bool, _ values: [String: String]) -> Void
    ) {
        self.id = id
        self.group = group
        self.title = title
        self.subtitle = subtitle
        self.command = command
        self.symbol = symbol
        self.detail = detail
        self.failed = failed
        self.placeholders = placeholders
        self.perform = perform
    }
}

/// The palette's query, its ranked results and the highlighted one.
@MainActor
package final class PaletteModel: ObservableObject {
    package init() {}

    @Published package var query = "" {
        didSet { rank() }
    }
    @Published package private(set) var results: [PaletteItem] = []
    @Published package var selectedIndex = 0
    /// Nil is "All" — the scope chips in the field.
    @Published package var scope: PaletteItem.Group? {
        didSet { rank() }
    }
    /// What has been typed into the selected snippet's placeholders.
    @Published package var values: [String: String] = [:]
    /// A tip in the hint row (onboarding T3): set as the palette shows, on
    /// its first three showings only.
    @Published package var tip: String?

    private var items: [PaletteItem] = []
    /// A row made from the query itself, first among the results — the
    /// browser's "Open localhost:5173" for an address or a bare port typed
    /// (browser UX). Nil: none.
    package var typedItem: (@MainActor (String) -> PaletteItem?)?

    /// The row whose `choices` are listed now, and what was there before.
    @Published package private(set) var choosing: PaletteItem?
    private var before: (items: [PaletteItem], query: String, scope: PaletteItem.Group?)?

    /// `item`'s choices in place of everything else, the one in use highlighted.
    package func choose(_ item: PaletteItem) {
        guard choosing == nil, item.choices != nil || item.search != nil else { return }
        before = (items, query, scope)
        choosing = item
        items = item.choices?() ?? []
        scope = nil
        query = ""
        let chosen = item.chosen?()
        selectedIndex = results.firstIndex { $0.id == chosen } ?? 0
    }

    /// Back to what was typed, the same row highlighted. False when
    /// nothing was being chosen.
    @discardableResult
    package func stopChoosing() -> Bool {
        guard let before, let item = choosing else { return false }
        self.before = nil
        choosing = nil
        items = before.items
        scope = before.scope
        query = before.query
        selectedIndex = results.firstIndex { $0.id == item.id } ?? 0
        return true
    }

    package func reset(with items: [PaletteItem]) {
        choosing = nil
        before = nil
        self.items = items
        query = ""
        scope = nil
        values = [:]
        rank()
    }

    /// Fresh sources for the query that is already typed — history is
    /// ranked against it, so it has to be rebuilt as you type.
    package func restock(_ items: [PaletteItem]) {
        guard choosing == nil, items.map(\.id) != self.items.map(\.id) else { return }
        let wanted = selected?.id
        self.items = items
        rank()
        if let wanted, let at = results.firstIndex(where: { $0.id == wanted }) { selectedIndex = at }
    }

    /// A row gone from what it lists (a history entry forgotten).
    package func forget(id: String) {
        items.removeAll { $0.id == id }
        rank()
    }

    /// Best matches first; with no query, the given order (actions, tabs,
    /// worktrees, snippets). Titles outrank subtitles.
    private func rank() {
        if let search = choosing?.search {
            results = search(query)
            selectedIndex = 0
            return
        }
        let items = scope.map { scope in self.items.filter { $0.group == scope } } ?? self.items
        guard !query.isEmpty else {
            results = items
            selectedIndex = 0
            return
        }
        results =
            items
            .compactMap { item -> (PaletteItem, Int)? in
                // A title holding what was typed as it was typed beats one
                // whose words merely start with its letters — even a
                // setting's over an action's: "vim" is Vim mode before
                // "Previous Column". Not a history row's: that stays a guess.
                let whole =
                    item.group != .history && item.title.range(of: query.trimmingCharacters(in: .whitespaces), options: .caseInsensitive) != nil
                let title = FuzzyMatch.score(query, in: item.title).map { $0 + 1_000_000 + (whole ? 400_000 : 0) }
                let subtitle = item.subtitle.flatMap { FuzzyMatch.score(query, in: $0) }
                let keywords = item.keywords.flatMap { FuzzyMatch.score(query, in: $0) }
                guard let best = [title, subtitle, keywords].compactMap({ $0 }).max() else { return nil }
                // A history row is a guess at what you meant; an action
                // or a tab named for what you typed is not. Without this a
                // long command containing the letters n, c and l somewhere
                // outranked "New Claude Tab" for "ncl".
                // A setting comes after an action or a tab of the same
                // title — "changes" is the Changes pane before the gutter's
                // setting — and still before anything matched by subtitle only.
                // A selected row's verb ranks as an action, but gives way
                // to one matched as well — a page's own command for the
                // selection, a longer title — rather than win on length.
                // A theme comes after a setting: "vim" is Vim mode before a
                // theme whose name holds a v, an i and an m.
                let penalty: Int
                switch item.group {
                case .history: penalty = 500_000
                case .webHistory: penalty = 450_000
                case .theme: penalty = 400_000
                case .setting: penalty = 300_000
                case .selection: penalty = 1_000
                default: penalty = 0
                }
                return (item, best - penalty)
            }
            .sorted { $0.1 > $1.1 }
            .map(\.0)
        if scope == nil || scope == .action, let typed = typedItem?(query) { results.insert(typed, at: 0) }
        selectedIndex = 0
    }

    package func move(_ offset: Int) {
        guard !results.isEmpty else { return }
        selectedIndex = (selectedIndex + offset + results.count) % results.count
    }

    package var selected: PaletteItem? { results.indices.contains(selectedIndex) ? results[selectedIndex] : nil }

    /// How many of a group the query finds (nil: all of them), for its tab.
    package func count(of group: PaletteItem.Group?) -> Int {
        // The row made from the query counts in All and Action, where it shows.
        let typed = (group == nil || group == .action) && !query.isEmpty && typedItem?(query) != nil ? 1 : 0
        guard let group else { return (items.isEmpty ? 0 : ranked(items).count) + typed }
        return ranked(items.filter { $0.group == group }).count + typed
    }

    /// The tabs as the palette shows them: All, then the groups offered.
    package var tabs: [PaletteItem.Group?] {
        [nil]
            + PaletteItem.Group.scopes.filter {
                ($0 != .snippet || Settings.shared.snippetsEnabled) && ($0 != .container || Settings.shared.dockerEnabled)
                    && ($0 != .kubernetes || Settings.shared.kubernetesEnabled) && ($0 != .terraform || Settings.shared.terraformEnabled)
                    && ($0 != .activity || Settings.shared.activityEnabled)
            }
    }

    /// ⇥ and ⇧⇥: the next tab, the one before.
    package func cycleScope(_ offset: Int) {
        guard choosing == nil else { return }
        let all = tabs
        let index = all.firstIndex { $0 == scope } ?? 0
        scope = all[(index + offset + all.count) % all.count]
    }

    private func ranked(_ items: [PaletteItem]) -> [PaletteItem] {
        guard !query.isEmpty else { return items }
        return items.filter {
            FuzzyMatch.score(query, in: $0.title) != nil || $0.subtitle.flatMap { FuzzyMatch.score(query, in: $0) } != nil
                || $0.keywords.flatMap { FuzzyMatch.score(query, in: $0) } != nil
        }
    }

    /// Whether the selected item still needs something typed in.
    package var isReady: Bool {
        guard let selected else { return false }
        return selected.placeholders.allSatisfy { !(values[$0] ?? "").isEmpty }
    }
}
