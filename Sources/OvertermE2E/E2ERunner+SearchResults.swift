#if E2E
import AppKit
import Foundation

/// EDIT-N8: ⌘F's results kept open in the right slot — a repository with
/// two worktrees, searched across both, grouped by branch; a result picked
/// opens the editor and the list stays; Match Case and Refresh narrow it.
extension E2ERunner {
    func searchResultsScenario() async {
        let repo = scratch.appendingPathComponent("resultsrepo").resolvingSymlinksInPath()
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "let a = 1\nlet Kumquat = 2\nlet b = 3\nlet kumquat = 4\n".write(
            to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "first"], in: repo)
        let feature = scratch.appendingPathComponent("resultsrepo-feature").resolvingSymlinksInPath()
        try? await git(["worktree", "add", "-q", "-b", "feature", feature.path], in: repo)
        try? "kumquat only here\nnothing\n".write(to: feature.appendingPathComponent("extra.txt"), atomically: true, encoding: .utf8)

        app.newTab(in: repo)
        guard let tab = app.store.selected else { return check("a tab", false) }
        await eventually(5) { self.app.diff.root != nil }
        await app.worktrees.refresh()
        check("the repository's two worktrees are listed", await eventually(5) { self.app.worktrees.worktrees.count == 2 }, "\(app.worktrees.worktrees.map(\.path.path))")

        app.showSpotlight(for: tab.terminal, needle: "kumquat")
        check("⌘F can keep its results open", await eventually(3) { self.app.spotlight.canOpenResults })
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        check(
            "the overlay offers it",
            await eventually(3) { self.app.spotlightView.flatMap { Self.accessibilityElement("spotlight.openResults", in: $0) } != nil })
        app.openSpotlightResults()
        let results = app.searchResults
        check("the overlay closes", app.spotlightView?.isHidden == true)
        check(
            "the results take the right slot's Search tab, shown",
            app.rightPane.mode == .search && app.rightPane.searchOpened && app.diffItem?.isCollapsed == false && results.visible)
        check("with the overlay's query", results.query == "kumquat")
        await eventually(5) { !results.searching }
        check(
            "this checkout first: its file, both lines", results.merged.groups.map(\.root.label) == ["main"] && results.merged.lineCount == 2,
            "\(results.merged.groups.map { "\($0.root.label): \($0.files.map(\.path))" })")
        check("a line with the lines around it", results.merged.groups.first?.files.first?.lines.first?.context.before == ["let a = 1"])

        results.scope = .worktrees
        await eventually(5) { !results.searching }
        let labels = results.merged.groups.map(\.root.label)
        check("every worktree, each by its branch, this one first", labels == ["main", "feature"], "\(labels)")
        let featureFiles = results.merged.groups.last?.files.map(\.path) ?? []
        check("the feature worktree's own file among its files", featureFiles.contains("extra.txt") && featureFiles.contains("src/main.swift"), "\(featureFiles)")
        check(
            "the pane heads each worktree's group with its branch",
            await eventually(3) {
                guard let window = self.app.window?.contentView else { return false }
                return Self.accessibilityElement("searchResults.worktree.feature", in: window) != nil
                    && Self.accessibilityElement("searchResults.worktree.main", in: window) != nil
            })
        check("the summary says how many and where", results.summary.contains("2 of 2 worktrees"), results.summary)

        guard let group = results.merged.groups.last, let file = group.files.first(where: { $0.path == "extra.txt" }), let line = file.lines.first else {
            return check("a result to pick", false)
        }
        let pick = SearchResultsModel.Pick(root: group.root.url, path: file.path, line: line.line)
        results.picked = pick
        app.openSearchResult(pick)
        check(
            "picking one opens it in the editor, at its line",
            await eventually(3) { self.app.editor?.document.url?.resolvingSymlinksInPath().path == feature.appendingPathComponent("extra.txt").path && self.app.editor?.selectedLine == 1 },
            "\(app.editor?.document.url?.path ?? "nil") line \(app.editor?.selectedLine ?? -1)")
        let before = results.merged
        check(
            "and the list stays, as it was",
            app.rightPane.mode == .search && app.diffItem?.isCollapsed == false && results.visible && results.merged == before
                && results.picked == pick)

        results.options.matchCase = true
        results.refresh()
        await eventually(5) { !results.searching }
        check(
            "Match Case and Refresh: the capitalised line drops out",
            results.merged.lineCount == before.lineCount - 2 && !results.merged.groups.flatMap { $0.files.flatMap(\.lines) }.contains { $0.text.contains("Kumquat") },
            "\(before.lineCount) → \(results.merged.lineCount)")

        app.closeSearchResults()
        check("closing it stops reading and gives the slot back", !app.rightPane.searchOpened && !results.visible && app.diffItem?.isCollapsed == true)
    }
}
#endif
