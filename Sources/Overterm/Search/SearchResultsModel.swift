import Combine
import Foundation

/// ⌘F's results kept open (EDIT-N8): the right slot's Search tab. The
/// overlay closes at the first pick; this list stays, so walking twenty
/// matches is one search. Reads only while it is on screen (`visible`):
/// a search asked for while hidden runs when it shows again; one going
/// is cancelled when superseded or hidden.
@MainActor
package final class SearchResultsModel: ObservableObject {
    package init(limits: FileSearchResults.Limits = .standard) {
        self.limits = limits
    }

    package let limits: FileSearchResults.Limits

    @Published package var query = ""
    @Published package var options = CheckoutSearch.Options() {
        didSet { if options != oldValue, !opening { run() } }
    }
    @Published package var scope = FileSearchResults.Scope.checkout {
        didSet { if scope != oldValue, !opening { run() } }
    }
    /// The checkout the search came from: its worktrees are its repository's.
    @Published package private(set) var checkout: URL?
    @Published package private(set) var merged = FileSearchResults.Merged()
    @Published package private(set) var searching = false
    /// The worktrees the last search read.
    @Published package private(set) var searched: [FileSearchResults.Root] = []
    /// The line picked last: it stays marked while the list stays open.
    @Published package var picked: Pick?

    /// A line in a worktree's file.
    package struct Pick: Equatable, Hashable, Sendable {
        package let root: URL
        package let path: String
        package let line: Int

        package init(root: URL, path: String, line: Int) {
            self.root = root
            self.path = path
            self.line = line
        }
    }

    /// The repository's worktrees, as the window's `WorktreeModel` lists them.
    package var worktrees: () -> [Worktree] = { [] }

    /// On screen: the window's `updateRightPaneVisibility` says.
    package var visible = false {
        didSet {
            guard visible != oldValue else { return }
            if visible {
                if stale { run() }
            } else if pending != nil {
                // Hidden mid-search: stopped, and run again when it shows.
                pending?.cancel()
                pending = nil
                searching = false
                stale = true
            }
        }
    }

    /// `open` setting the switches: they don't each run a search.
    private var opening = false
    /// Asked for while hidden: runs when shown.
    private var stale = false
    private var pending: Task<Void, Never>?
    /// Each run's number: an answer of a superseded one is dropped.
    private var generation = 0
    /// How many searches have started — what a test counts.
    package private(set) var runs = 0

    /// The overlay's query, its switches and checkout, searched again here.
    package func open(query: String, options: CheckoutSearch.Options, checkout: URL) {
        self.checkout = checkout
        self.query = query
        picked = nil
        // Not through `options`' didSet: one run, below.
        opening = true
        self.options = options
        opening = false
        run()
    }

    /// The same search again (Refresh, ↩ in the field).
    package func refresh() { run() }

    /// Stops what is going and forgets it (the tab closed).
    package func close() {
        pending?.cancel()
        pending = nil
        searching = false
        stale = false
    }

    package func run() {
        pending?.cancel()
        pending = nil
        generation += 1
        guard visible else {
            stale = true
            searching = false
            return
        }
        stale = false
        guard let checkout, query.count >= 2 else {
            merged = FileSearchResults.Merged()
            searched = []
            searching = false
            return
        }
        let roots = FileSearchResults.roots(scope: scope, checkout: checkout, worktrees: worktrees())
        let query = self.query
        let options = self.options
        let limits = self.limits
        let generation = self.generation
        searched = roots
        searching = true
        runs += 1
        pending = Task { [weak self] in
            var answers: [FileSearchResults.Answer] = []
            // One worktree after another: each git grep is bounded, and a
            // cancelled task stops the one going.
            for root in roots {
                let found = await CheckoutSearch.search(query, in: root.url, limits: limits.checkout, options: options)
                if Task.isCancelled { return }
                answers.append(FileSearchResults.Answer(root: root, found: found))
            }
            let groups = await Task.detached(priority: .userInitiated) { () -> FileSearchResults.Merged in
                var merged = FileSearchResults.merge(answers, limits: limits)
                merged.groups = FileSearchResults.withContext(merged.groups)
                return merged
            }.value
            guard !Task.isCancelled, let self, self.generation == generation else { return }
            self.merged = groups
            self.searching = false
            self.pending = nil
        }
    }

    /// The line under the header.
    package var summary: String {
        FileSearchResults.summary(merged, query: query, searching: searching, worktrees: searched.count, limits: limits)
    }
}
