import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// EDIT-N8: ⌘F's results kept open — grouped by worktree and file, cut at
/// their limits, the switches passed to git grep, across worktrees.
final class SearchResultsTests: XCTestCase {
    private func root(_ name: String) -> FileSearchResults.Root {
        FileSearchResults.Root(url: URL(fileURLWithPath: "/tmp/\(name)"), label: name)
    }

    private func found(_ matches: [ContentMatch], cut: Bool = false) -> CheckoutSearch.Found<ContentMatch> {
        CheckoutSearch.Found(matches, cut: cut)
    }

    func testMatchesAreGroupedByFileInGitsOrder() {
        let files = FileSearchResults.files([
            ContentMatch(path: "b.swift", line: 2, text: "x"), ContentMatch(path: "b.swift", line: 9, text: "x"),
            ContentMatch(path: "a.swift", line: 1, text: "x"), ContentMatch(path: "b.swift", line: 12, text: "x"),
        ])
        XCTAssertEqual(files.map(\.path), ["b.swift", "a.swift"], "the files in the order git gave them")
        XCTAssertEqual(files[0].lines.map(\.line), [2, 9, 12], "a file's lines together")
        XCTAssertEqual(files[1].lines.map(\.line), [1])
    }

    func testWorktreesMergeInOrderEachAGroupNoneForNothingFound() {
        let merged = FileSearchResults.merge(
            [
                .init(root: root("main"), found: found([ContentMatch(path: "a.swift", line: 1, text: "x")])),
                .init(root: root("empty"), found: found([])),
                .init(root: root("feature"), found: found([ContentMatch(path: "a.swift", line: 3, text: "x"), ContentMatch(path: "b.swift", line: 1, text: "x")])),
            ], limits: .standard)
        XCTAssertEqual(merged.groups.map(\.root.label), ["main", "feature"], "the checkout first, a worktree with nothing left out")
        XCTAssertEqual(merged.groups[1].files.map(\.path), ["a.swift", "b.swift"], "one path in two worktrees is two files")
        XCTAssertEqual(merged.lineCount, 3)
        XCTAssertEqual(merged.fileCount, 3)
        XCTAssertFalse(merged.cut)
    }

    func testTheCapCutsAcrossWorktreesAndSaysSo() {
        let limits = FileSearchResults.Limits(perFile: 10, lines: 3, files: 10, output: 1024)
        let many = (1...2).map { ContentMatch(path: "a.swift", line: $0, text: "x") }
        let merged = FileSearchResults.merge([.init(root: root("main"), found: found(many)), .init(root: root("feature"), found: found(many))], limits: limits)
        XCTAssertEqual(merged.lineCount, 3, "three lines in all, the worktrees together")
        XCTAssertEqual(merged.groups.map { $0.lineCount }, [2, 1])
        XCTAssertTrue(merged.cut)
        let byFiles = FileSearchResults.merge(
            [.init(root: root("main"), found: found((1...5).map { ContentMatch(path: "f\($0)", line: 1, text: "x") }))],
            limits: FileSearchResults.Limits(perFile: 10, lines: 100, files: 2, output: 1024))
        XCTAssertEqual(byFiles.fileCount, 2, "files capped too")
        XCTAssertTrue(byFiles.cut)
        let gitCut = FileSearchResults.merge([.init(root: root("main"), found: found(many, cut: true))], limits: .standard)
        XCTAssertTrue(gitCut.cut, "a worktree's own cut (a file with more lines) is the whole search's")
        XCTAssertTrue(
            FileSearchResults.summary(merged, query: "xx", searching: false, worktrees: 2, limits: limits).contains("refine the search"),
            "the line under the header says so")
    }

    func testAFailedWorktreeIsNamedAndARefusedPatternSaid() {
        let merged = FileSearchResults.merge(
            [
                .init(root: root("main"), found: found([ContentMatch(path: "a", line: 1, text: "x")])),
                .init(root: root("broken"), found: .failure),
            ], limits: .standard)
        XCTAssertEqual(merged.failed, ["broken"])
        XCTAssertTrue(FileSearchResults.summary(merged, query: "xx", searching: false, worktrees: 2, limits: .standard).contains("couldn't search broken"))
        let refused = FileSearchResults.merge(
            [.init(root: root("main"), found: CheckoutSearch.Found([], cut: false, failed: true, refused: "Not a regular expression git can read"))],
            limits: .standard)
        XCTAssertEqual(FileSearchResults.summary(refused, query: "a(", searching: false, worktrees: 1, limits: .standard), "Not a regular expression git can read")
    }

    func testContextIsTheLinesAroundNeverPastTheEnds() {
        let text = "one\n  two\nthree\nfour"
        let context = FileSearchResults.context(of: [1, 3, 4], in: text, around: 1)
        XCTAssertEqual(context[1], .init(before: [], after: ["two"]), "trimmed, nothing before the first line")
        XCTAssertEqual(context[3], .init(before: ["two"], after: ["four"]))
        XCTAssertEqual(context[4], .init(before: ["three"], after: []))
        XCTAssertTrue(FileSearchResults.context(of: [9], in: text, around: 1).isEmpty, "a line past the end has none")
    }

    func testTheRootsAreTheCheckoutOrEveryWorktreeLabelledByBranch() {
        let worktrees = Worktree.parse(
            porcelain: """
                worktree /repo
                HEAD 1111111111
                branch refs/heads/main

                worktree /repo/.worktrees/feature
                HEAD 2222222222
                branch refs/heads/feature

                worktree /repo/.worktrees/gone
                HEAD 3333333333
                branch refs/heads/gone
                prunable gitdir file points to non-existent location
                """)
        let here = URL(fileURLWithPath: "/repo/.worktrees/feature")
        XCTAssertEqual(FileSearchResults.roots(scope: .checkout, checkout: here, worktrees: worktrees).map(\.label), ["feature"])
        XCTAssertEqual(
            FileSearchResults.roots(scope: .worktrees, checkout: here, worktrees: worktrees).map(\.label), ["feature", "main"],
            "the checkout first, then the others by branch; a pruned one left out")
        let elsewhere = URL(fileURLWithPath: "/other")
        XCTAssertEqual(
            FileSearchResults.roots(scope: .worktrees, checkout: elsewhere, worktrees: worktrees).map(\.url.path), ["/other"],
            "another repository's checkout is searched alone")
    }

    /// The switches as git grep's arguments, through the results' own limits.
    func testTheSwitchesAreGrepsArguments() {
        let perFile = FileSearchResults.Limits.standard.checkout.perFile
        let literal = CheckoutSearch.grepArguments("a.b", options: .init(), perFile: perFile)
        XCTAssertTrue(literal.contains("-F") && literal.contains("-i") && !literal.contains("-w") && !literal.contains("-E"), "\(literal)")
        let exact = CheckoutSearch.grepArguments("a.b", options: .init(matchCase: true, wholeWord: true, regex: true), perFile: perFile)
        XCTAssertTrue(exact.contains("-E") && !exact.contains("-F") && !exact.contains("-i") && exact.contains("-w"), "\(exact)")
        XCTAssertTrue(exact.contains("--max-count=\(perFile + 1)"), "a line more a file than kept, to tell it was cut")
        XCTAssertEqual(Array(exact.suffix(2)), ["-e", "a.b"])
    }

    func testOpenResultsKeyIsShiftCommandReturn() {
        XCTAssertTrue(PaletteTextField.isShiftCommandReturn(keyCode: 36, modifiers: [.command, .shift]))
        XCTAssertTrue(PaletteTextField.isShiftCommandReturn(keyCode: 76, modifiers: [.command, .shift, .numericPad]))
        XCTAssertFalse(PaletteTextField.isShiftCommandReturn(keyCode: 36, modifiers: .command), "⌘↩ is Open in App's")
        XCTAssertFalse(PaletteTextField.isCommandReturn(keyCode: 36, modifiers: [.command, .shift]), "and ⇧⌘↩ isn't ⌘↩")
    }

    /// Two real worktrees, searched together; Match Case narrows it.
    @MainActor
    func testTheModelSearchesEveryWorktreeAndOnlyWhileShown() async throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-results-\(UUID().uuidString)").resolvingSymlinksInPath()
        let repo = base.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: base) }
        try "alpha Needle\nbeta\ngamma needle\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        _ = try await Git.run(["init", "-q", "-b", "main"], in: repo)
        _ = try await Git.run(["add", "a.txt"], in: repo)
        _ = try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "a"], in: repo)
        let other = base.appendingPathComponent("feature")
        _ = try await Git.run(["worktree", "add", "-q", "-b", "feature", other.path], in: repo)
        try "Needle in feature\n".write(to: other.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)
        let listed = Worktree.parse(porcelain: try await Git.run(["worktree", "list", "--porcelain"], in: repo))

        let model = SearchResultsModel()
        model.worktrees = { listed }
        model.open(query: "needle", options: .init(), checkout: repo)
        XCTAssertEqual(model.runs, 0, "nothing read while it isn't on screen")
        model.scope = .worktrees
        model.visible = true
        XCTAssertEqual(model.runs, 1, "shown: the search asked for runs, once")
        try await waitFor { !model.searching }
        XCTAssertEqual(model.merged.groups.map(\.root.label), ["main", "feature"])
        XCTAssertEqual(model.merged.groups[0].files.first?.lines.map(\.line), [1, 3])
        XCTAssertEqual(model.merged.groups[0].files.first?.lines.first?.context, .init(before: [], after: ["beta"]))
        model.options.matchCase = true
        try await waitFor { !model.searching }
        XCTAssertEqual(model.merged.lineCount, 2, "Match Case: only the two Needles")
        XCTAssertEqual(model.runs, 2)
        model.visible = false
        model.query = "beta"
        model.refresh()
        XCTAssertEqual(model.runs, 2, "hidden: nothing run")
        model.visible = true
        try await waitFor { !model.searching }
        XCTAssertEqual(model.runs, 3)
        XCTAssertEqual(model.merged.lineCount, 2, "the query asked for while hidden, once shown: a.txt in both worktrees")
    }

    @MainActor
    private func waitFor(_ condition: @escaping @MainActor () -> Bool) async throws {
        for _ in 0..<200 {
            if condition() { return }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        XCTFail("timed out")
    }
}
