import XCTest

@testable import Overterm
@testable import OvertermCore

/// By Reason (GIT-N3): the hunks not staged, grouped under the reason of
/// the edit that made them — pure — then one reason staged and committed
/// alone in a real repository, the other left as it was.
final class ReasonGroupsTests: XCTestCase {
    private func edit(_ reason: String, _ hunks: [(Int, Int, Int, Int)], at second: TimeInterval, path: String = "/r/f.txt", created: Bool = false)
        -> ClaudeEdit
    {
        ClaudeEdit(
            path: path, tool: "Edit", time: Date(timeIntervalSince1970: 1_000 + second), session: "s",
            hunks: hunks.map { ClaudeEdit.Hunk(oldStart: $0.0, oldLines: $0.1, newStart: $0.2, newLines: $0.3) }, created: created,
            reason: .init(text: reason, source: .said))
    }

    // MARK: Pure

    func testAWholeCheckoutsDiffIsCutIntoItsFiles() {
        let diff = """
            diff --git a/a b.txt b/a b.txt
            index 1..2 100644
            --- a/a b.txt
            +++ b/a b.txt
            @@ -1 +1 @@
            -x
            +y
            diff --git a/c.txt b/c.txt
            index 1..2 100644
            --- a/c.txt
            +++ b/c.txt
            @@ -1,3 +1,3 @@
             one
            -two
            +TWO
            @@ -10 +10,2 @@
             ten
            +eleven
            diff --cc conflicted.txt
            @@@ -1 -1 +1 @@@

            """
        let files = ReasonGroups.files(diff: diff, paths: ["a b.txt", "c.txt", "conflicted.txt"])
        XCTAssertEqual(files.map(\.path), ["a b.txt", "c.txt"], "a combined diff is left out")
        XCTAssertEqual(files[1].hunks.count, 2)
        XCTAssertTrue(files[1].header.hasPrefix("diff --git a/c.txt b/c.txt\n") && files[1].header.hasSuffix("+++ b/c.txt\n"))
        XCTAssertEqual(ReasonGroups.newLines(ofHunk: "@@ -10 +10,2 @@\n"), 10...11)
        XCTAssertEqual(ReasonGroups.newLines(ofHunk: "@@ -4,2 +3,0 @@ func\n"), 3...4, "a removal: the lines either side")
        XCTAssertEqual(ReasonGroups.newLines(ofHunk: "@@ -1 +1 @@\n"), 1...1)
    }

    func testAHunkGoesToTheNewestEditWhoseLinesItTouches() {
        let file = ReasonGroups.FileChanges(
            path: "f.txt", header: "diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n",
            hunks: ["@@ -2 +2 @@\n-a\n+A\n", "@@ -40 +40 @@\n-b\n+B\n", "@@ -90 +90 @@\n-c\n+C\n"])
        let edits = [
            "f.txt": [
                edit("Fix the parser.", [(1, 5, 1, 5)], at: 1),
                edit("Rename the flag", [(38, 5, 38, 5)], at: 2),
                // Newer, over the same lines as the first.
                edit("Let me tidy the header. Then more.", [(1, 4, 1, 4)], at: 3),
            ]
        ]
        let groups = ReasonGroups.groups([file], edits: edits)
        XCTAssertEqual(groups.map { $0.reason?.text }, ["Let me tidy the header. Then more.", "Rename the flag", nil])
        XCTAssertEqual(groups[0].items.map(\.hunk), [0])
        XCTAssertEqual(groups[1].items.map(\.label), ["f.txt:40"])
        XCTAssertEqual(groups[2].items.map(\.hunk), [2], "what nothing covers is apart, never guessed")
        XCTAssertEqual(groups[0].message, "Tidy the header")
        XCTAssertEqual(groups[1].summary, "1 change in 1 file")
    }

    func testAnEditsLinesMoveWithTheEditsAfterIt() {
        // The first edit at 50–52; a later one adds 10 lines at 5: it is at 60–62 now.
        let edits = [edit("first", [(50, 3, 50, 3)], at: 1), edit("second", [(5, 1, 5, 11)], at: 2)]
        XCTAssertEqual(ReasonGroups.currentLines(edits), [[60...62], [5...15]])
        let file = ReasonGroups.FileChanges(path: "f.txt", header: "h\n", hunks: ["@@ -50 +61 @@\n-x\n+y\n"])
        XCTAssertEqual(ReasonGroups.groups([file], edits: ["f.txt": edits]).first?.reason?.text, "first")
    }

    func testFilesWithoutPatchesAndUntrackedOnesGoWholeToTheNewest() {
        let changed = ReasonGroups.FileChanges(path: "s.txt", header: "h\n", hunks: ["@@ -1 +1 @@\n-a\n+b\n", "@@ -9 +9 @@\n-c\n+d\n"])
        let new = ReasonGroups.FileChanges(path: "n.txt", untracked: true)
        let lone = ReasonGroups.FileChanges(path: "o.txt", untracked: true)
        let groups = ReasonGroups.groups(
            [changed, new, lone],
            edits: ["s.txt": [edit("a subagent's", [], at: 1)], "n.txt": [edit("old", [], at: 1), edit("Add the file", [], at: 5, created: true)]])
        XCTAssertEqual(groups.map { $0.reason?.text }, ["Add the file", "a subagent's", nil])
        XCTAssertEqual(groups[1].items.count, 2)
        XCTAssertEqual(groups[2].items.map(\.label), ["o.txt"])
        let (patch, untracked) = ReasonGroups.patch(for: groups[0], in: [changed, new, lone])
        XCTAssertEqual(patch, "")
        XCTAssertEqual(untracked, ["n.txt"])
        let (both, _) = ReasonGroups.patch(for: groups[1], in: [changed, new, lone])
        XCTAssertEqual(both, "h\n@@ -1 +1 @@\n-a\n+b\n@@ -9 +9 @@\n-c\n+d\n")
    }

    func testAMessageFromAReason() {
        XCTAssertEqual(ReasonGroups.message("Now let me fix the off-by-one in the pager.\nMore here."), "Fix the off-by-one in the pager")
        XCTAssertEqual(ReasonGroups.message("I'll add a test: it fails first"), "Add a test")
        XCTAssertEqual(ReasonGroups.message("a.txt stops at two; the count goes on to three."), "a.txt stops at two; the count goes on to three")
        let long = ReasonGroups.message(String(repeating: "word ", count: 30))
        XCTAssertLessThanOrEqual(long.count, ReasonGroups.subjectLength)
        XCTAssertFalse(long.hasSuffix(" "))
    }

    // MARK: In a repository

    private var repo: URL!
    private var suite: String!
    private var defaults: UserDefaults!

    override func setUpWithError() throws {
        repo = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-reasons-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        suite = "overterm-tests-\(UUID().uuidString)"
        defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: repo)
        defaults.removePersistentDomain(forName: suite)
    }

    @MainActor
    private func eventually(_ condition: () -> Bool, timeout: TimeInterval = 8) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
    }

    @MainActor
    @discardableResult
    private func git(_ args: String...) async throws -> String {
        try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "core.autocrlf=false"] + args, in: repo)
    }

    @MainActor
    func testOneReasonIsStagedAndCommittedAloneTheOtherStays() async throws {
        let twenty = (1...20).map { "line \($0)" }.joined(separator: "\n") + "\n"
        try await git("init", "-q", "-b", "main")
        try await git("config", "user.email", "t@t")
        try await git("config", "user.name", "t")
        try Data(twenty.utf8).write(to: repo.appendingPathComponent("f.txt"))
        try await git("add", ".")
        try await git("commit", "-q", "-m", "init")
        let edited = twenty.replacingOccurrences(of: "line 2\n", with: "line two\n").replacingOccurrences(of: "line 18\n", with: "line eighteen\n")
        try Data(edited.utf8).write(to: repo.appendingPathComponent("f.txt"))
        try Data("new\n".utf8).write(to: repo.appendingPathComponent("new.txt"))
        // Something else staged already: Commit Alone puts it back first.
        try await git("add", "new.txt")

        let model = DiffModel(defaults: defaults)
        model.panelVisible = true
        model.setRoot(repo)
        try await eventually { model.files.count == 2 }
        model.edits = [
            "f.txt": [edit("Rename line two", [(1, 5, 1, 5)], at: 1), edit("Spell out eighteen", [(15, 6, 15, 6)], at: 2)],
            "new.txt": [edit("Spell out eighteen", [], at: 3, created: true)],
        ]
        model.groupByReason = true
        try await eventually { model.reasonGroups.count == 2 }
        XCTAssertEqual(model.reasonGroups.map { $0.reason?.text }, ["Spell out eighteen", "Rename line two"], "new.txt is staged: not listed")
        let rename = try XCTUnwrap(model.reasonGroups.first { $0.reason?.text == "Rename line two" })

        let ok = await model.commitAlone(rename)
        XCTAssertTrue(ok, model.actionError ?? "")
        XCTAssertTrue(model.composing)
        XCTAssertEqual(model.commitDraft, "Rename line two")
        let cached = try await git("diff", "--cached")
        XCTAssertTrue(cached.contains("+line two") && !cached.contains("eighteen") && !cached.contains("new.txt"), cached)
        // The files never changed.
        XCTAssertEqual(try String(contentsOf: repo.appendingPathComponent("f.txt"), encoding: .utf8), edited)

        let committed = await model.commitDraftNow()
        XCTAssertTrue(committed, model.actionError ?? "")
        let subject = try await git("log", "-1", "--format=%s")
        XCTAssertEqual(subject.trimmingCharacters(in: .whitespacesAndNewlines), "Rename line two")
        let rest = try await git("diff")
        XCTAssertTrue(rest.contains("+line eighteen") && !rest.contains("line two"), rest)
        let status = try await git("status", "--porcelain")
        XCTAssertTrue(status.contains("?? new.txt"), status)
        // The other reason is all that is left, its file and its hunk.
        try await eventually { model.reasonGroups.map { $0.reason?.text } == ["Spell out eighteen"] }
        XCTAssertEqual(model.reasonGroups.first?.items.map(\.path).sorted(), ["f.txt", "new.txt"])
    }
}
