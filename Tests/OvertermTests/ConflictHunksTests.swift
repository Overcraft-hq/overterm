import XCTest

@testable import Overterm
@testable import OvertermCore

/// GIT-N5: a merge's conflicts resolved in the editor — the markers read
/// pure, each hunk accepted as one undoable edit, then Mark Resolved
/// staging the file, against a real repository with a real conflict.
final class ConflictHunksTests: XCTestCase {
    private var repo: URL!

    override func setUpWithError() throws {
        repo = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-conflicts-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: repo)
    }

    private static let twoConflicts = """
        let a = 1
        <<<<<<< HEAD
        let b = 3
        =======
        let b = 2
        >>>>>>> feature/cart
        let c = 1
        <<<<<<< HEAD
        let d = "ours"
        ||||||| base
        let d = "base"
        =======
        let d = "theirs"
        let e = 5
        >>>>>>> feature/cart
        let f = 1

        """

    // MARK: Pure

    func testHunksAndTheirSides() {
        let text = Self.twoConflicts as NSString
        let hunks = ConflictHunks.parse(text)
        XCTAssertEqual(hunks.count, 2)
        XCTAssertEqual(hunks.map(\.line), [2, 8])
        XCTAssertEqual(text.substring(with: hunks[0].ours), "let b = 3\n")
        XCTAssertEqual(text.substring(with: hunks[0].theirs), "let b = 2\n")
        XCTAssertNil(hunks[0].base)
        XCTAssertEqual(hunks[0].oursLabel, "HEAD")
        XCTAssertEqual(hunks[0].theirsLabel, "feature/cart")
        XCTAssertEqual(text.substring(with: hunks[1].base!), "let d = \"base\"\n")
        XCTAssertEqual(text.substring(with: hunks[1].theirs), "let d = \"theirs\"\nlet e = 5\n")
        XCTAssertEqual(hunks[1].markers.count, 4)
        XCTAssertTrue(text.substring(with: hunks[0].range).hasPrefix("<<<<<<< HEAD\n"))
        XCTAssertTrue(text.substring(with: hunks[0].range).hasSuffix(">>>>>>> feature/cart\n"))
        // Agrees with the Conflicts group's count.
        XCTAssertEqual(ConflictMarkers.count(in: Self.twoConflicts).conflicts, hunks.count)
    }

    func testIncompleteOrLookalikeMarkersAreNoConflict() {
        XCTAssertEqual(ConflictHunks.parse("<<<<<<< HEAD\nx\n>>>>>>> b\n"), [], "no separator")
        XCTAssertEqual(ConflictHunks.parse("<<<<<<< HEAD\nx\n=======\ny\n"), [], "no close")
        XCTAssertEqual(ConflictHunks.parse("<<<<<<<<< x\n=======\n>>>>>>>>> y\n"), [], "nine, not seven")
        XCTAssertEqual(ConflictHunks.parse("plain text\n"), [])
        // A second opening before the close starts over from it.
        let restarted = ConflictHunks.parse("<<<<<<< a\nstray\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b" as NSString)
        XCTAssertEqual(restarted.count, 1)
        XCTAssertEqual(restarted.first?.line, 3)
        // An empty side, and a close at the end with no newline.
        let empty = "<<<<<<< HEAD\n=======\ny\n>>>>>>> b" as NSString
        let hunk = try? XCTUnwrap(ConflictHunks.parse(empty).first)
        XCTAssertEqual(hunk?.ours.length, 0)
        XCTAssertEqual(hunk.map { NSMaxRange($0.range) }, empty.length)
    }

    func testAcceptingEachSide() throws {
        let text = Self.twoConflicts as NSString
        let hunks = ConflictHunks.parse(text)
        func resolved(_ index: Int, _ choice: ConflictHunk.Choice) -> String {
            ConflictHunks.resolve(hunks[index], choice, in: text).applied(to: text as String)
        }
        XCTAssertTrue(resolved(0, .ours).hasPrefix("let a = 1\nlet b = 3\nlet c = 1\n<<<<<<< HEAD\n"))
        XCTAssertTrue(resolved(0, .theirs).hasPrefix("let a = 1\nlet b = 2\nlet c = 1\n"))
        XCTAssertTrue(resolved(0, .both).hasPrefix("let a = 1\nlet b = 3\nlet b = 2\nlet c = 1\n"))
        // The base is never kept: theirs is what follows the separator.
        XCTAssertTrue(resolved(1, .theirs).hasSuffix("let c = 1\nlet d = \"theirs\"\nlet e = 5\nlet f = 1\n"), resolved(1, .theirs))
        XCTAssertTrue(resolved(1, .both).hasSuffix("let d = \"ours\"\nlet d = \"theirs\"\nlet e = 5\nlet f = 1\n"))
        let edit = ConflictHunks.resolve(hunks[0], .ours, in: text)
        XCTAssertEqual(edit.changes.count, 1, "one change: one undo")
        XCTAssertEqual(edit.selections, [NSRange(location: hunks[0].range.location, length: 0)])
    }

    func testCurrentAndSteppingRoundTheFile() {
        let hunks = ConflictHunks.parse(Self.twoConflicts as NSString)
        let first = hunks[0].range.location
        let second = hunks[1].range.location
        XCTAssertEqual(ConflictHunks.current(at: 0, in: hunks), 0, "above the first: the next below")
        XCTAssertEqual(ConflictHunks.current(at: first + 3, in: hunks), 0, "inside the first")
        XCTAssertEqual(ConflictHunks.current(at: second + 20, in: hunks), 1)
        XCTAssertEqual(ConflictHunks.current(at: (Self.twoConflicts as NSString).length, in: hunks), 1, "below the last: the last")
        XCTAssertEqual(ConflictHunks.step(from: first, forward: true, in: hunks), 1)
        XCTAssertEqual(ConflictHunks.step(from: second, forward: true, in: hunks), 0, "round the end")
        XCTAssertEqual(ConflictHunks.step(from: second, forward: false, in: hunks), 0)
        XCTAssertEqual(ConflictHunks.step(from: first, forward: false, in: hunks), 1, "round the top")
        XCTAssertNil(ConflictHunks.step(from: 0, forward: true, in: []))
    }

    func testBarWords() {
        XCTAssertEqual(EditorConflictBar.message(current: 0, count: 2, ours: "HEAD", theirs: "feature/cart"), "Conflict 1 of 2 · ours HEAD, theirs feature/cart")
        XCTAssertEqual(EditorConflictBar.message(current: nil, count: 0, ours: nil, theirs: nil), "No conflict markers left in this file.")
    }

    // MARK: A real merge

    @MainActor
    private func git(_ args: String...) async throws -> String {
        try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "core.autocrlf=false"] + args, in: repo)
    }

    private func write(_ name: String, _ text: String) throws {
        try Data(text.utf8).write(to: repo.appendingPathComponent(name))
    }

    private func read(_ name: String) throws -> String {
        String(decoding: try Data(contentsOf: repo.appendingPathComponent(name)), as: UTF8.self)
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
    func testAMergesConflictsResolvedInTheEditorThenStaged() async throws {
        _ = try await git("init", "-q", "-b", "main")
        try write("app.swift", "let a = 1\nlet b = 1\nlet c = 1\nlet d = 1\nlet e = 1\nlet g = 1\nlet h = 1\nlet i = 1\nlet j = 1\nlet k = 1\nlet f = 1\n")
        _ = try await git("add", ".")
        _ = try await git("commit", "-q", "-m", "start")
        _ = try await git("checkout", "-q", "-b", "feature")
        try write("app.swift", "let a = 1\nlet b = 2\nlet c = 1\nlet d = 1\nlet e = 1\nlet g = 1\nlet h = 1\nlet i = 1\nlet j = 1\nlet k = 1\nlet f = 2\n")
        _ = try await git("commit", "-q", "-am", "theirs")
        _ = try await git("checkout", "-q", "main")
        try write("app.swift", "let a = 1\nlet b = 3\nlet c = 1\nlet d = 1\nlet e = 1\nlet g = 1\nlet h = 1\nlet i = 1\nlet j = 1\nlet k = 1\nlet f = 3\n")
        _ = try await git("commit", "-q", "-am", "ours")
        _ = try? await git("merge", "feature")
        let merged = try read("app.swift")
        XCTAssertEqual(ConflictHunks.parse(merged as NSString).count, 2, merged)

        let suite = "overterm-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let diff = DiffModel(defaults: defaults)
        diff.panelVisible = true
        diff.setRoot(repo)
        try await eventually { diff.files.contains { $0.kind == .conflicted } }
        XCTAssertEqual(diff.files.first?.kind, .conflicted)

        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener())
        _ = editor.view
        let url = repo.appendingPathComponent("app.swift")
        editor.isConflicted = { url in
            diff.files.contains { $0.kind == .conflicted && url.lastPathComponent == $0.path }
        }
        var marked: URL?
        editor.onMarkConflictResolved = { marked = $0 }
        let opened = await withCheckedContinuation { done in editor.open(url) { done.resume(returning: $0) } }
        XCTAssertTrue(opened)
        try await eventually { editor.textView.string.contains("<<<<<<<") }
        editor.updateConflicts()
        XCTAssertEqual(editor.conflictHunks.count, 2)
        XCTAssertFalse(editor.conflictBar.isHidden)
        XCTAssertTrue(editor.conflictBar.message.hasPrefix("Conflict 1 of 2"), editor.conflictBar.message)
        XCTAssertFalse(editor.conflictBar.canMarkResolved, "greyed while markers are left")
        XCTAssertEqual(editor.textView.conflictShades.filter { $0.part == .ours }.count, 2)

        // Theirs for the first, as one undoable edit; the caret moves on to the second.
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        editor.acceptConflict(.theirs)
        XCTAssertEqual(editor.conflictHunks.count, 1)
        XCTAssertTrue(editor.textView.string.hasPrefix("let a = 1\nlet b = 2\nlet c = 1\n"), editor.textView.string)
        XCTAssertEqual(editor.currentConflict, 0)
        XCTAssertTrue(editor.active?.document.isDirty == true)
        editor.undo()
        XCTAssertEqual(ConflictHunks.parse(editor.textView.string as NSString).count, 2, "undo brings the conflict back")
        editor.redo()
        XCTAssertEqual(ConflictHunks.parse(editor.textView.string as NSString).count, 1)
        editor.updateConflicts()

        // Both for the second, through the command.
        XCTAssertTrue(editor.perform("editor.acceptBoth"))
        XCTAssertEqual(editor.textView.string, "let a = 1\nlet b = 2\nlet c = 1\nlet d = 1\nlet e = 1\nlet g = 1\nlet h = 1\nlet i = 1\nlet j = 1\nlet k = 1\nlet f = 3\nlet f = 2\n")
        XCTAssertTrue(editor.conflictHunks.isEmpty)
        XCTAssertFalse(editor.conflictBar.isHidden, "still in conflict for git: Mark Resolved is left")
        XCTAssertTrue(editor.conflictBar.canMarkResolved)
        XCTAssertFalse(editor.perform("editor.nextConflict"), "none left: the key does what it would")

        // Mark Resolved saves, then hands the file to be staged.
        XCTAssertTrue(editor.perform("editor.markResolved"))
        XCTAssertEqual(marked, url)
        XCTAssertEqual(try read("app.swift"), "let a = 1\nlet b = 2\nlet c = 1\nlet d = 1\nlet e = 1\nlet g = 1\nlet h = 1\nlet i = 1\nlet j = 1\nlet k = 1\nlet f = 3\nlet f = 2\n")
        XCTAssertFalse(editor.active?.document.isDirty ?? true)
        let file = try XCTUnwrap(diff.files.first { $0.kind == .conflicted })
        let staged = await diff.markResolved(file)
        XCTAssertTrue(staged)
        try await eventually { !diff.files.contains { $0.kind == .conflicted } }
        XCTAssertFalse(diff.files.contains { $0.kind == .conflicted })
        editor.updateConflictBar()
        XCTAssertTrue(editor.conflictBar.isHidden, "resolved: the bar goes")
        let status = try await git("status", "--porcelain")
        XCTAssertEqual(status, "M  app.swift\n")
    }
}
