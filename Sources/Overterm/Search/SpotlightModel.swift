import Combine
import Foundation

/// ⌘F: one query across the terminal's scrollback, the checkout's file
/// names and its file contents — and the notes vault's, when notes are on.
@MainActor
package final class SpotlightModel: ObservableObject {
    package init() {}

    package enum Row: Identifiable, Equatable {
        /// Find in the terminal: its match count (nil while unknown).
        case terminal(total: Int?)
        case file(String)
        case content(ContentMatch)
        /// A note: line 0 for its name matching, else the line that does.
        case note(ContentMatch)
        /// Another pane of the window that printed the query (TERM-N4).
        case pane(PaneMatch)
        /// All: the rest of a group, behind its tab; `cut`, more than
        /// `count` matched (EDIT-U5).
        case more(Scope, count: Int, cut: Bool)
        /// A scope's list cut short: more matched than it shows (EDIT-U5).
        case refine(Scope)

        package var id: String {
            switch self {
            case .terminal: "terminal"
            case .file(let path): "f:" + path
            case .content(let m): "c:\(m.path):\(m.line)"
            case .note(let m): "n:\(m.path):\(m.line)"
            case .pane(let m): "p:\(m.tabID.uuidString):\(m.paneIndex)"
            case .more(let scope, _, _): "more:\(scope.rawValue)"
            case .refine(let scope): "refine:\(scope.rawValue)"
            }
        }
    }

    /// Which results show: a few of each, or one kind in full. A query
    /// over a checkout found hundreds of lines, and the notes were under
    /// all of them.
    package enum Scope: String, CaseIterable, Identifiable {
        case all, files, notes, terminal, tabs

        package var id: String { rawValue }
        package var title: String {
            switch self {
            case .all: "All"
            case .files: "Files"
            case .notes: "Notes"
            case .terminal: "Terminal"
            case .tabs: "Tabs"
            }
        }
    }

    /// How a row is taken (EDIT-G12): ↩ opens it in the editor; on a file
    /// or a line, ⌥↩ types its path into the terminal and ⌘↩ opens it in
    /// the app picked for files (Open With). Other rows open as ↩.
    package enum Choice: Equatable, Sendable { case open, insertPath, openExternally }

    /// A file row's path in the checkout, and the line for a line's row.
    package struct FileTarget: Equatable, Sendable {
        package let path: String
        package let line: Int?

        package init(path: String, line: Int? = nil) {
            self.path = path
            self.line = line
        }
    }

    /// What ⌥↩ and ⌘↩ act on: a file's or a line's row, nil for the rest
    /// (the terminal, a note, a pane, more, refine). Pure.
    package nonisolated static func fileTarget(of row: Row) -> FileTarget? {
        switch row {
        case .file(let path): FileTarget(path: path)
        case .content(let match): FileTarget(path: match.path, line: match.line)
        case .terminal, .note, .pane, .more, .refine: nil
        }
    }

    /// What ⌥↩ types: the path as the shell's folder reaches it, `:line`
    /// after it for a line, shell-quoted as the file tree's Insert Path
    /// quotes, and a space so the next word can follow. Pure.
    package nonisolated static func insertion(relativePath: String, line: Int?) -> String {
        ShellPaths.shellQuoted(relativePath + (line.map { ":\($0)" } ?? "")) + " "
    }

    /// The keys a file's or a line's row takes beyond ↩, for the hint row.
    package nonisolated static let fileKeysHint = "⌥↩ Insert Path · ⌘↩ Open in App"

    /// A selection as a query (EDIT-U4): trimmed, one line and not too long
    /// to be one — else nil, and the search opens empty. Pure.
    package nonisolated static func needle(fromSelection text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.contains(where: \.isNewline), trimmed.count <= needleLimit else { return nil }
        return trimmed
    }

    /// The overlay's button and ⇧⌘↩ (EDIT-N8).
    package nonisolated static let openResultsTitle = "Open Results in a Tab"

    /// Whether the file results can be kept open: a checkout, and a query
    /// the contents are searched for.
    package var canOpenResults: Bool { root != nil && query.count >= 2 }

    /// The longest selection taken as a query.
    package nonisolated static let needleLimit = 200

    /// The last row of a list cut short (EDIT-U5).
    package nonisolated static let refineTitle = "More matches — refine the search"

    /// How many of each kind All shows before its "more" row.
    package nonisolated static let allLimit = 5

    @Published package var scope: Scope = .all {
        didSet {
            guard scope != oldValue else { return }
            // The notes' and the files' tabs read further than All does.
            // The rows and the line under the chips follow at once: until the
            // wider read comes in, what is held already is shown in this scope.
            if Self.readsWide(scope) || Self.readsWide(oldValue) { search() }
            rebuild()
        }
    }

    /// A tab that reads its kind further than All (`CheckoutSearch.Limits.wide`).
    private nonisolated static func readsWide(_ scope: Scope) -> Bool { scope == .files || scope == .notes }

    /// Each kind's count, for the tabs (nil: still looking, or none to look in).
    package func count(of scope: Scope) -> Int? {
        switch scope {
        case .all: nil
        case .files: root == nil ? nil : names.count + contents.count
        case .notes: notes == nil ? nil : noteRows.count
        case .terminal: query.isEmpty ? nil : terminal?.search.total
        case .tabs: paneSources == nil || query.count < 2 ? nil : paneRows.count
        }
    }

    /// The kinds whose search was cut at a limit: more matched than they
    /// hold (EDIT-U5).
    package var cut: Set<Scope> {
        var cut: Set<Scope> = []
        if namesCut || contentsCut { cut.insert(.files) }
        if notesCut { cut.insert(.notes) }
        return cut
    }

    /// A tab's count as its chip says it: "50+" when cut.
    package func countLabel(of scope: Scope) -> String? { Self.countLabel(count(of: scope), cut: cut.contains(scope)) }

    /// Pure: `count`, with a "+" when there are more.
    package nonisolated static func countLabel(_ count: Int?, cut: Bool) -> String? {
        count.map { cut ? "\($0)+" : "\($0)" }
    }

    /// ⇥ and ⇧⇥: the next tab, the one before.
    package func cycleScope(_ offset: Int) {
        let all = Scope.allCases
        let index = all.firstIndex(of: scope) ?? 0
        scope = all[(index + offset + all.count) % all.count]
    }

    @Published package var query = "" {
        didSet { if query != oldValue { search() } }
    }
    /// How the checkout's contents are searched — Match Case, Whole Word,
    /// Regular Expression (EDIT-G5). The window's, kept while it is open;
    /// file names stay fuzzy, the terminal and the notes literal.
    @Published package var options = CheckoutSearch.Options() {
        didSet { if options != oldValue { search() } }
    }
    @Published package private(set) var rows: [Row] = []
    @Published package var selectedIndex = 0
    @Published package private(set) var root: URL?
    /// The line under the chips while Files or Notes shows nothing: why
    /// (EDIT-U6) — still searching, nothing matches, nothing to search.
    @Published package private(set) var status: String?

    /// How far the checkout's file list got: `notACheckout`, git said the
    /// folder is none; `failed`, git failed otherwise.
    private enum Listing { case noRoot, reading, notACheckout, failed, read }
    private var listing = Listing.noRoot
    /// The kinds whose search is still going for this query.
    private var searching: Set<Scope> = []
    /// The notes had a vault to search when this query started.
    private var hasVault = false

    package private(set) weak var terminal: TerminalView?
    private var files: [String] = []
    private var names: [String] = []
    private var contents: [ContentMatch] = []
    private var noteRows: [ContentMatch] = []
    private var namesCut = false
    private var contentsCut = false
    /// The last content search failed (git did), rather than found nothing.
    private var contentsFailed = false
    /// git refused the last search's regular expression, in its words.
    private var contentsRefused: String?
    private var notesCut = false
    /// The vault's notes the last search couldn't look in: only in iCloud.
    private var notesNotDownloaded = 0
    private var paneRows: [PaneMatch] = []
    /// The window's other panes, their text read once an open — on the
    /// first query long enough to look for (`panes`).
    private var paneSources: [PaneTextSearch.Source]?
    /// Every pane of the window but the one searched, read on the main
    /// thread (the window's).
    package var panes: ((TerminalView) -> [PaneTextSearch.Source])?
    /// The vault's search, when notes are on (the window's).
    package var notes: (() -> (any SpotlightNotes)?)?
    private var pending: Task<Void, Never>?
    private var totalSubscription: AnyCancellable?

    /// Starts over for a terminal and the checkout its tab shows.
    package func open(root: URL?, terminal: TerminalView, needle: String?) {
        self.root = root
        self.terminal = terminal
        files = []
        names = []
        contents = []
        noteRows = []
        namesCut = false
        contentsCut = false
        contentsFailed = false
        contentsRefused = nil
        notesCut = false
        paneRows = []
        paneSources = nil
        listing = root == nil ? .noRoot : .reading
        searching = []
        hasVault = false
        // The terminal search runs behind the overlay (no bar), so matches
        // highlight as you type; its count feeds the first row.
        terminal.search.begin(needle: nil)
        totalSubscription = terminal.search.$total.sink { [weak self] _ in
            DispatchQueue.main.async { self?.rebuild() }
        }
        // The same query as last time searches again: what it found was
        // cleared above, and what it says (`status`) is this opening's.
        let opening = needle ?? ""
        if query == opening, !opening.isEmpty { search() } else { query = opening }
        rebuild()
        if let root {
            Task { [weak self] in
                let list = await CheckoutSearch.listing(in: root)
                guard let self, self.root == root else { return }
                switch list {
                case .files(let files):
                    self.files = files
                    self.listing = .read
                case .notACheckout:
                    self.files = []
                    self.listing = .notACheckout
                case .failed:
                    self.files = []
                    self.listing = .failed
                }
                self.search()
            }
        }
    }

    /// Closing without choosing the terminal row ends its search.
    package func close(keepTerminalSearch: Bool) {
        pending?.cancel()
        totalSubscription = nil
        if !keepTerminalSearch { terminal?.search.end() }
    }

    package func move(_ offset: Int) {
        guard !rows.isEmpty else { return }
        selectedIndex = (selectedIndex + offset + rows.count) % rows.count
    }

    package var selected: Row? { rows.indices.contains(selectedIndex) ? rows[selectedIndex] : nil }

    /// The same query again — what it searches has arrived (the notes' index).
    package func refresh() { search() }

    private func search() {
        terminal?.search.needle = query
        // The last keystroke's search is superseded: cancelling it stops its
        // git grep too.
        pending?.cancel()
        let query = self.query
        let files = self.files
        let root = self.root
        let options = self.options
        if query.count < 2 {
            contents = []
            contentsCut = false
            contentsFailed = false
            contentsRefused = nil
        }
        let vault = notes?()
        hasVault = vault != nil
        searching = []
        if root != nil, !query.isEmpty { searching.insert(.files) }
        if vault != nil, query.count >= 2 { searching.insert(.notes) }
        // Names now — the index has them; what notes say after the grep.
        // One more of each is asked for than is kept: there being one says
        // the list is cut (EDIT-U5).
        let wide = scope == .notes
        let nameLimit = wide ? 30 : 5
        let lineLimit = wide ? 100 : 12
        let foundNames = query.isEmpty ? [] : vault?.names(matching: query, limit: nameLimit + 1) ?? []
        let noteNames = vault.map { _ in foundNames.prefix(nameLimit).map { ContentMatch(path: $0, line: 0, text: "") } }
        let noteNamesCut = foundNames.count > nameLimit
        noteRows = noteNames ?? []
        notesCut = noteNamesCut
        notesNotDownloaded = 0
        // The Files tab reads the checkout further than All does.
        let limits: CheckoutSearch.Limits = scope == .files ? .wide : .all
        if query.count < 2 { paneRows = [] }
        if query.count >= 2, paneSources == nil, let terminal { paneSources = panes?(terminal) }
        let sources = paneSources ?? []
        pending = Task { [weak self] in
            // Off the main thread: every file of the checkout, per keystroke.
            let ranked = await Task.detached(priority: .userInitiated) { CheckoutSearch.ranked(files, query: query, limit: limits.names) }.value
            guard !Task.isCancelled, let self, self.query == query else { return }
            self.names = ranked.items
            self.namesCut = ranked.cut
            // A short query greps nothing: its names are all of it.
            if query.count < 2 { self.searching.remove(.files) }
            self.rebuild()
            guard query.count >= 2 else { return }
            try? await Task.sleep(nanoseconds: 150_000_000)  // settle typing
            guard !Task.isCancelled else { return }
            if !sources.isEmpty {
                let found = await Task.detached(priority: .userInitiated) { PaneTextSearch.matches(query, in: sources) }.value
                guard !Task.isCancelled, self.query == query else { return }
                self.paneRows = found
                self.rebuild()
            }
            if let root {
                let found = await CheckoutSearch.search(query, in: root, limits: limits, options: options)
                guard !Task.isCancelled, self.query == query, self.options == options else { return }
                self.contents = found.items
                self.contentsCut = found.cut
                self.contentsFailed = found.failed
                self.contentsRefused = found.refused
                self.searching.remove(.files)
                self.rebuild()
            }
            if let vault {
                let found = await vault.search(query, limit: lineLimit + 1)
                let lines = found.lines
                guard !Task.isCancelled, self.query == query else { return }
                self.notesNotDownloaded = found.notDownloaded
                self.noteRows = (noteNames ?? []) + lines.prefix(lineLimit)
                self.notesCut = noteNamesCut || lines.count > lineLimit
                self.searching.remove(.notes)
                self.rebuild()
            }
        }
    }

    private func rebuild() {
        let before = selected?.id
        rows = Self.rows(
            scope: scope, query: query, terminalTotal: terminal?.search.total, names: names, contents: contents, notes: noteRows,
            panes: paneRows, cut: cut)
        selectedIndex = rows.firstIndex { $0.id == before } ?? 0
        let unavailable: Bool =
            switch scope {
            case .files: listing == .noRoot || listing == .notACheckout
            case .notes: !hasVault
            default: false
            }
        let looking = searching.contains(scope) || (scope == .files && listing == .reading)
        let failure: String? =
            scope != .files ? nil : listing == .failed ? Self.listingFailed : contentsFailed ? Self.searchFailed : nil
        status = Self.status(
            scope: scope, query: query, rows: rows, searching: looking, unavailable: unavailable, failure: failure, refused: contentsRefused,
            notDownloaded: notesNotDownloaded)
    }

    /// Files' line when git failed in a checkout: its list, or its search.
    package nonisolated static let listingFailed = "Couldn't list the files (git failed)"
    package nonisolated static let searchFailed = "Couldn't search the files (git failed)"

    /// The line under the chips (EDIT-U6): only Files and Notes, only with
    /// a query and nothing to show — nothing to search in, still looking,
    /// git failed (`failure`, Files' line for it), or nothing matched. A
    /// regular expression git refused (`refused`, EDIT-G5) is said on All
    /// and Files whatever else shows: the names still match, the lines
    /// can't. Notes' line says too what it couldn't look in
    /// (`notDownloaded`, notes only in iCloud — NOTE-G7). Pure.
    package nonisolated static func status(
        scope: Scope, query: String, rows: [Row], searching: Bool, unavailable: Bool, failure: String? = nil, refused: String? = nil,
        notDownloaded: Int = 0
    ) -> String? {
        if let refused, !query.isEmpty, scope == .all || scope == .files { return refused }
        if scope == .notes, !query.isEmpty, !searching, !unavailable, let skipped = notDownloadedLine(notDownloaded) {
            return rows.isEmpty ? "No notes or lines match — " + skipped : skipped
        }
        guard !query.isEmpty, rows.isEmpty else { return nil }
        switch scope {
        case .files: return unavailable ? "Not a git checkout" : searching ? "Searching…" : failure ?? "No files or lines match"
        case .notes: return unavailable ? "No notes to search" : searching ? "Searching…" : "No notes or lines match"
        case .all, .terminal, .tabs: return nil
        }
    }

    /// The notes iCloud hasn't put on this Mac, said; nil for none.
    package nonisolated static func notDownloadedLine(_ count: Int) -> String? {
        guard count > 0 else { return nil }
        return count == 1
            ? "1 note in iCloud isn't downloaded on this Mac, so it wasn't searched"
            : "\(count) notes in iCloud aren't downloaded on this Mac, so they weren't searched"
    }

    /// The rows a tab shows. Pure: the tabs are tested without a terminal.
    /// `cut`: the kinds with more matches than they hold — All's "more" row
    /// says "N+", and the kind's own tab ends with a refine row (EDIT-U5).
    package nonisolated static func rows(
        scope: Scope, query: String, terminalTotal: Int?, names: [String], contents: [ContentMatch], notes: [ContentMatch],
        panes: [PaneMatch] = [], cut: Set<Scope> = []
    ) -> [Row] {
        var rows: [Row] = []
        let terminal: [Row] = query.isEmpty ? [] : [.terminal(total: terminalTotal)]
        let files = names.map(Row.file) + contents.map(Row.content)
        let noteRows = notes.map(Row.note)
        let paneRows = panes.map(Row.pane)
        switch scope {
        case .terminal: rows = terminal
        case .files: rows = files + (cut.contains(.files) && !files.isEmpty ? [.refine(.files)] : [])
        case .notes: rows = noteRows + (cut.contains(.notes) && !noteRows.isEmpty ? [.refine(.notes)] : [])
        case .tabs: rows = paneRows + (cut.contains(.tabs) && !paneRows.isEmpty ? [.refine(.tabs)] : [])
        case .all:
            rows = terminal
            for (kind, group) in [(Scope.tabs, paneRows), (Scope.files, files), (Scope.notes, noteRows)] {
                rows += group.prefix(allLimit)
                let isCut = cut.contains(kind)
                if group.count > allLimit || (isCut && !group.isEmpty) { rows.append(.more(kind, count: group.count, cut: isCut)) }
            }
        }
        return rows
    }
}

/// The notes vault as ⌘F searches it (`OvertermNotes`' `VaultSearch`): its
/// notes' names now, what they say after the checkout's grep.
@MainActor
package protocol SpotlightNotes {
    func names(matching query: String, limit: Int) -> [String]
    /// Off the main thread.
    func lines(_ query: String, limit: Int) async -> [ContentMatch]
    /// `lines`, and how many notes iCloud hasn't put on this Mac — not
    /// searched, never fetched for it (NOTE-G7).
    func search(_ query: String, limit: Int) async -> (lines: [ContentMatch], notDownloaded: Int)
}

extension SpotlightNotes {
    package func search(_ query: String, limit: Int) async -> (lines: [ContentMatch], notDownloaded: Int) {
        (await lines(query, limit: limit), 0)
    }
}
