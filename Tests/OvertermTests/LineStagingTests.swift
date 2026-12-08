import XCTest

@testable import Overterm
@testable import OvertermCore

/// Picked lines of a hunk staged, unstaged or discarded (issue-tracker#62):
/// `DiffPatch.subset` cut by hand, then each case applied by real git in a
/// repository of its own, then the model's picks.
final class LineStagingTests: XCTestCase {
    private var repo: URL!
    private var suite: String!
    private var defaults: UserDefaults!

    override func setUpWithError() throws {
        repo = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-lines-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        suite = "overterm-tests-\(UUID().uuidString)"
        defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: repo)
        defaults.removePersistentDomain(forName: suite)
    }

    // MARK: Pure

    private static let mixed = """
        diff --git a/f.txt b/f.txt
        index 1111111..2222222 100644
        --- a/f.txt
        +++ b/f.txt
        @@ -1,5 +1,5 @@ top
         a
        -b
        +B
         c
        -d
        +D
         e

        """

    func testPickedLinesStageAloneAndTheRestBecomesContext() throws {
        // Body: 0 " a", 1 "-b", 2 "+B", 3 " c", 4 "-d", 5 "+D", 6 " e".
        let patch = try DiffPatch.subset(patch: Self.mixed, selected: [1, 2], direction: .forward)
        XCTAssertEqual(
            patch,
            """
            diff --git a/f.txt b/f.txt
            index 1111111..2222222 100644
            --- a/f.txt
            +++ b/f.txt
            @@ -1,5 +1,5 @@ top
             a
            -b
            +B
             c
             d
             e

            """)
        // An added line alone: the old side keeps every line, the new one grows.
        let added = try DiffPatch.subset(patch: Self.mixed, selected: [5], direction: .forward)
        XCTAssertTrue(added.contains("@@ -1,5 +1,6 @@ top\n a\n b\n c\n d\n+D\n e\n"), added)
    }

    func testReversedTheNewSideKeepsItsLines() throws {
        let patch = try DiffPatch.subset(patch: Self.mixed, selected: [2], direction: .reverse)
        // An unpicked "-" left out, an unpicked "+" context.
        XCTAssertTrue(patch.contains("@@ -1,4 +1,5 @@ top\n a\n+B\n c\n D\n e\n"), patch)
    }

    func testNothingChangedPickedIsRefused() {
        XCTAssertThrowsError(try DiffPatch.subset(patch: Self.mixed, selected: [], direction: .forward))
        XCTAssertThrowsError(try DiffPatch.subset(patch: Self.mixed, selected: [0, 3, 6], direction: .reverse)) { error in
            XCTAssertEqual(error.localizedDescription, "No added or removed line is picked.")
        }
        XCTAssertThrowsError(try DiffPatch.subset(patch: "not a patch", selected: [0], direction: .forward))
    }

    func testAnEmptiedSideStartsAtTheLineBefore() throws {
        // A pure insertion after line 5, one of two lines picked back out.
        let insertion = "--- a/f\n+++ b/f\n@@ -5,0 +6,2 @@\n+x\n+y\n"
        let reversed = try DiffPatch.subset(patch: insertion, selected: [1], direction: .reverse)
        XCTAssertTrue(reversed.hasSuffix("@@ -6,1 +6,2 @@\n x\n+y\n"), reversed)
        // A deletion of everything, one line kept: the new side isn't empty.
        let deletion = "--- a/f\n+++ b/f\n@@ -1,2 +0,0 @@\n-x\n-y\n"
        let forward = try DiffPatch.subset(patch: deletion, selected: [0], direction: .forward)
        XCTAssertTrue(forward.hasSuffix("@@ -1,2 +1,1 @@\n-x\n y\n"), forward)
    }

    func testACreationOrADeletionLeftHalfDoneIsAChangeToTheFile() throws {
        let creation = "diff --git a/n.txt b/n.txt\nnew file mode 100644\nindex 0000000..3333333\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,3 @@\n+1\n+2\n+3\n"
        // Staged forward, part of it is still a creation.
        let staged = try DiffPatch.subset(patch: creation, selected: [0, 2], direction: .forward)
        XCTAssertTrue(staged.contains("new file mode 100644\n") && staged.hasSuffix("--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+1\n+3\n"), staged)
        // Reversed, the old side now has lines: a change, not a deletion.
        let unstaged = try DiffPatch.subset(patch: creation, selected: [1], direction: .reverse)
        XCTAssertEqual(unstaged, "diff --git a/n.txt b/n.txt\n--- a/n.txt\n+++ b/n.txt\n@@ -1,2 +1,3 @@\n 1\n+2\n 3\n")
        // All of it reversed is the deletion it was.
        let whole = try DiffPatch.subset(patch: creation, selected: [0, 1, 2], direction: .reverse)
        XCTAssertTrue(whole.contains("--- /dev/null\n") && whole.contains("@@ -0,0 +1,3 @@"), whole)
        let deletion = "diff --git a/d.txt b/d.txt\ndeleted file mode 100644\nindex 4444444..0000000\n--- a/d.txt\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-x\n-y\n"
        XCTAssertEqual(
            try DiffPatch.subset(patch: deletion, selected: [1], direction: .forward),
            "diff --git a/d.txt b/d.txt\n--- a/d.txt\n+++ b/d.txt\n@@ -1,2 +1,1 @@\n x\n-y\n")
        // A quoted name keeps its quotes.
        let quoted = "diff --git \"a/t\\tb\" \"b/t\\tb\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/t\\tb\"\n@@ -0,0 +1,2 @@\n+1\n+2\n"
        XCTAssertTrue(try DiffPatch.subset(patch: quoted, selected: [0], direction: .reverse).contains("--- \"a/t\\tb\"\n+++ \"b/t\\tb\"\n"))
    }

    func testTheNoNewlineMarkerGoesWithItsLine() throws {
        // "a\nb" → "a\nb\nc": b gets a newline, c is added without one.
        let patch = "--- a/f\n+++ b/f\n@@ -1,2 +1,3 @@\n a\n-b\n\\ No newline at end of file\n+b\n+c\n\\ No newline at end of file\n"
        // 0 " a", 1 "-b", 2 "\", 3 "+b", 4 "+c", 5 "\".
        let newline = try DiffPatch.subset(patch: patch, selected: [1, 3], direction: .forward)
        XCTAssertTrue(newline.hasSuffix("@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n"), newline)
        // c after a b that has no newline: refused, said why.
        XCTAssertThrowsError(try DiffPatch.subset(patch: patch, selected: [4], direction: .forward)) { error in
            XCTAssertTrue(error.localizedDescription.contains("no newline"), error.localizedDescription)
        }
        // Reversed, c alone out: b becomes context, with its newline.
        let discard = try DiffPatch.subset(patch: patch, selected: [4], direction: .reverse)
        XCTAssertTrue(discard.hasSuffix("@@ -1,2 +1,3 @@\n a\n b\n+c\n\\ No newline at end of file\n"), discard)
    }

    func testACRLFLineKeepsItsReturnAsContext() throws {
        let patch = "--- a/w\n+++ b/w\n@@ -1,3 +1,3 @@\n a\r\n-b\r\n+B\r\n c\r\n"
        let out = try DiffPatch.subset(patch: patch, selected: [2], direction: .forward)
        XCTAssertTrue(out.hasSuffix("@@ -1,3 +1,4 @@\n a\r\n b\r\n+B\r\n c\r\n"), out.debugDescription)
    }

    // MARK: Applied by git

    @MainActor
    @discardableResult
    private func git(_ args: String...) async throws -> String {
        try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "core.autocrlf=false"] + args, in: repo, success: [0, 1])
    }

    private func write(_ name: String, _ text: String) throws {
        try Data(text.utf8).write(to: repo.appendingPathComponent(name))
    }

    private func read(_ name: String) throws -> String {
        String(decoding: try Data(contentsOf: repo.appendingPathComponent(name)), as: UTF8.self)
    }

    @MainActor
    private func committed(_ name: String, _ text: String) async throws {
        if !FileManager.default.fileExists(atPath: repo.appendingPathComponent(".git").path) { try await git("init", "-q", "-b", "main") }
        try write(name, text)
        try await git("add", name)
        try await git("commit", "-q", "-m", name)
    }

    /// The only hunk of `name`'s diff (staged, or not), as its own patch.
    @MainActor
    private func hunk(_ name: String, staged: Bool = false) async throws -> String {
        let diff = try await Git.run(DiffModel.uncommittedDiffArguments(staged: staged, paths: [name]), in: repo, success: [0, 1])
        let patches = DiffPatch.patches(diff)
        XCTAssertEqual(patches.count, 1, diff)
        return try XCTUnwrap(patches.first)
    }

    /// `subset` applied as the pane applies it.
    @MainActor
    private func apply(_ patch: String, _ selected: Set<Int>, _ action: DiffModel.HunkAction) async throws {
        let cut = try DiffPatch.subset(patch: patch, selected: selected, direction: action == .stage ? .forward : .reverse)
        let file = repo.appendingPathComponent("../\(UUID().uuidString).patch").standardizedFileURL
        try Data(cut.utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        try await Git.run(DiffModel.applyArguments(action, patch: file.path), in: repo)
    }

    @MainActor
    private func index(_ name: String) async throws -> String { try await Git.run(["show", ":\(name)"], in: repo) }

    @MainActor
    func testStageUnstageAndDiscardPickedLinesInARepository() async throws {
        try await committed("f.txt", "a\nb\nc\nd\ne\n")
        try write("f.txt", "a\nB\nc\nD\ne\n")
        // Stage b → B alone.
        try await apply(try await hunk("f.txt"), [1, 2], .stage)
        let staged = try await index("f.txt")
        XCTAssertEqual(staged, "a\nB\nc\nd\ne\n")
        // An added line alone: the index has both b and B.
        try await git("reset", "-q")
        try await apply(try await hunk("f.txt"), [2], .stage)
        let both = try await index("f.txt")
        XCTAssertEqual(both, "a\nb\nB\nc\nd\ne\n")
        // Everything staged, then B taken back out of the index alone.
        try await git("add", "f.txt")
        try await apply(try await hunk("f.txt", staged: true), [2], .unstage)
        let unstaged = try await index("f.txt")
        XCTAssertEqual(unstaged, "a\nc\nD\ne\n")
        // Discard d → D in the file; b → B stays.
        try await git("reset", "-q")
        try await apply(try await hunk("f.txt"), [4, 5], .discard)
        XCTAssertEqual(try read("f.txt"), "a\nB\nc\nd\ne\n")
    }

    @MainActor
    func testAHunkAtTheFilesStartOrEnd() async throws {
        try await committed("s.txt", "x\ny\n")
        try write("s.txt", "n1\nn2\nx\ny\nm1\nm2\n")
        // Two hunks would merge at three lines of context: one hunk here.
        let patch = try await hunk("s.txt")
        // 0 "+n1", 1 "+n2", 2 " x", 3 " y", 4 "+m1", 5 "+m2".
        try await apply(patch, [1, 5], .stage)
        let staged = try await index("s.txt")
        XCTAssertEqual(staged, "n2\nx\ny\nm2\n")
        try await apply(try await hunk("s.txt"), [0], .discard)
        XCTAssertEqual(try read("s.txt"), "n2\nx\ny\nm1\nm2\n")
    }

    @MainActor
    func testTheLastLineWithNoNewline() async throws {
        try await committed("n.txt", "a\nb")
        try write("n.txt", "a\nb\nc")
        let patch = try await hunk("n.txt")
        XCTAssertTrue(patch.contains("-b\n\\ No newline at end of file\n+b\n+c\n\\ No newline at end of file\n"), patch)
        try await apply(patch, [1, 3], .stage)
        let staged = try await index("n.txt")
        XCTAssertEqual(staged, "a\nb\n")
        try await git("reset", "-q")
        try await apply(patch, [4], .discard)
        XCTAssertEqual(try read("n.txt"), "a\nb\n")
    }

    @MainActor
    func testPartOfANewFileOrADeletedOne() async throws {
        try await committed("keep.txt", "k\n")
        // Untracked: its lines staged as a creation in the index.
        try write("u.txt", "1\n2\n3\n")
        let untracked = try await Git.run(["diff", "--no-color", "--default-prefix", "--no-index", "--", "/dev/null", "u.txt"], in: repo, success: [0, 1])
        let creation = try XCTUnwrap(DiffPatch.patches(untracked).first)
        try await apply(creation, [0, 2], .stage)
        let created = try await index("u.txt")
        XCTAssertEqual(created, "1\n3\n")
        // Staged whole, then one line unstaged: a change to the index's file.
        try await git("add", "u.txt")
        try await apply(try await hunk("u.txt", staged: true), [1], .unstage)
        let partly = try await index("u.txt")
        XCTAssertEqual(partly, "1\n3\n")
        XCTAssertEqual(try read("u.txt"), "1\n2\n3\n", "the file keeps it")
        // Deleted: one of its lines staged out, the other kept.
        try await committed("d.txt", "x\ny\n")
        try FileManager.default.removeItem(at: repo.appendingPathComponent("d.txt"))
        try await apply(try await hunk("d.txt"), [0], .stage)
        let deleted = try await index("d.txt")
        XCTAssertEqual(deleted, "y\n")
    }

    @MainActor
    func testACRLFFilesPickedLines() async throws {
        try await committed("w.txt", "a\r\nb\r\nc\r\nd\r\n")
        try write("w.txt", "a\r\nB\r\nc\r\nD\r\n")
        try await apply(try await hunk("w.txt"), [4, 5], .stage)
        let staged = try await index("w.txt")
        XCTAssertEqual(staged, "a\r\nb\r\nc\r\nD\r\n")
    }

    // MARK: The model's picks

    @MainActor
    private func eventually(_ condition: () -> Bool, timeout: TimeInterval = 8) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
    }

    @MainActor
    func testLinesPickedInTheCardAreStagedAlone() async throws {
        try await committed("f.txt", "a\nb\nc\nd\ne\n")
        try write("f.txt", "a\nB\nc\nD\ne\n")
        try write("new.txt", "1\n2\n")
        let model = DiffModel(defaults: defaults)
        model.panelVisible = true
        model.setRoot(repo)
        try await eventually { model.diffs["f.txt"] != nil && model.diffs["new.txt"] != nil }
        let diff = try XCTUnwrap(model.diffs["f.txt"])
        let changed = diff.lines.filter { $0.kind == .added || $0.kind == .removed }
        XCTAssertEqual(changed.map(\.text), ["b", "B", "d", "D"])
        // A click, then ⇧-click: the range's changed lines.
        model.pick(changed[0].id, in: "f.txt", extend: false)
        model.pick(changed[1].id, in: "f.txt", extend: true)
        XCTAssertEqual(model.pickedLines["f.txt"], [changed[0].id, changed[1].id])
        // A click again takes one back.
        model.pick(changed[1].id, in: "f.txt", extend: false)
        XCTAssertEqual(model.pickedLines["f.txt"], [changed[0].id])
        model.pick(changed[1].id, in: "f.txt", extend: false)
        let staged = await model.applyLines(.stage, in: "f.txt")
        XCTAssertTrue(staged, model.actionError ?? "")
        let cached = try await index("f.txt")
        XCTAssertEqual(cached, "a\nB\nc\nd\ne\n")
        XCTAssertNil(model.pickedLines["f.txt"], "the picks go with the lines they were on")
        // A verb that doesn't fit the side says so.
        try await eventually { model.diffs["f.txt"]?.unstagedFrom != nil }
        let split = try XCTUnwrap(model.diffs["f.txt"])
        let stagedLine = try XCTUnwrap(split.lines.first { $0.kind == .added && $0.text == "B" })
        model.pick(stagedLine.id, in: "f.txt", extend: false)
        let wrong = await model.applyLines(.discard, in: "f.txt")
        XCTAssertFalse(wrong)
        XCTAssertNotNil(model.actionError)
        // An untracked file's lines stage; its hunk is never discarded here.
        let untracked = try XCTUnwrap(model.diffs["new.txt"])
        let header = try XCTUnwrap(untracked.lines.first { $0.kind == .hunk })
        XCTAssertEqual(untracked.hunks[header.id]?.discardable, false)
        let second = try XCTUnwrap(untracked.lines.first { $0.kind == .added && $0.text == "2" })
        model.pick(second.id, in: "new.txt", extend: false)
        let created = await model.applyLines(.stage, in: "new.txt")
        XCTAssertTrue(created, model.actionError ?? "")
        let newIndex = try await index("new.txt")
        XCTAssertEqual(newIndex, "2\n")
    }
}
