import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermOvergit

final class OvergitHistoryEditTests: XCTestCase {
    private func commit(_ sha: String, parents: [String], head: Bool = false, subject: String = "s") -> Commit {
        Commit(
            sha: sha, shortSHA: String(sha.prefix(7)), parents: parents, author: "Ada", authorEmail: "ada@example.test", date: Date(), relative: "now",
            subject: subject, body: "", refs: head ? [CommitRef(kind: .branch, name: "main", isHead: true)] : [])
    }

    func testTheTodos() {
        let commits = ["a", "b", "c", "d"]
        XCTAssertEqual(OvergitHistoryEdit.drop.todo(commit: "c", commits: commits, amend: nil), "pick a\npick b\ndrop c\npick d\n")
        XCTAssertEqual(OvergitHistoryEdit.reword.todo(commit: "b", commits: commits, amend: "git commit"), "pick a\npick b\nexec git commit\npick c\npick d\n")
        XCTAssertNil(OvergitHistoryEdit.reword.todo(commit: "b", commits: commits, amend: nil), "a reword needs its message")
        XCTAssertEqual(
            OvergitHistoryEdit.squashIntoParent.todo(commit: "c", commits: commits, amend: "git commit"), "pick a\npick b\nfixup c\nexec git commit\npick d\n")
        XCTAssertNil(OvergitHistoryEdit.squashIntoParent.todo(commit: "a", commits: commits, amend: "x"), "the first has no parent here")
        XCTAssertEqual(OvergitHistoryEdit.fixup(into: "a").todo(commit: "c", commits: commits, amend: nil), "pick a\nfixup c\npick b\npick d\n", "moved under it")
        XCTAssertNil(OvergitHistoryEdit.fixup(into: "d").todo(commit: "c", commits: commits, amend: nil), "never into a newer one")
        XCTAssertNil(OvergitHistoryEdit.drop.todo(commit: "z", commits: commits, amend: nil), "not on the branch")
    }

    func testMergesAreRefusedAndTheArguments() {
        XCTAssertEqual(OvergitHistoryEdit.linear("a\nb a\nc b\n"), ["a", "b", "c"])
        XCTAssertNil(OvergitHistoryEdit.linear("a\nb a\nc b x\n"), "a merge in the range")
        XCTAssertEqual(OvergitHistoryEdit.rangeArguments(base: "p"), ["rev-list", "--reverse", "--topo-order", "--parents", "p..HEAD"])
        XCTAssertEqual(OvergitHistoryEdit.rangeArguments(base: nil).last, "HEAD")
        XCTAssertEqual(OvergitHistoryEdit.rebaseArguments(base: nil).suffix(1), ["--root"])
        XCTAssertEqual(OvergitHistoryEdit.unpushedArguments(base: "p"), ["rev-list", "--count", "HEAD", "^p", "--not", "--remotes"])
        let env = OvergitHistoryEdit.environment(todo: URL(fileURLWithPath: "/tmp/it's here/todo"))
        XCTAssertEqual(env["GIT_SEQUENCE_EDITOR"], "cp '/tmp/it'\\''s here/todo'", "quoted for the shell")
        XCTAssertEqual(env["GIT_EDITOR"], "true")
        XCTAssertEqual(OvergitHistoryEdit.squashedMessage(parent: "First\n\nbody\n", commit: "Second\n"), "First\n\nbody\n\nSecond\n")
    }

    @MainActor func testTheBranchLineAndTheMenu() {
        let actions = OvergitActions(
            showCommit: { _ in }, checkOut: { _ in }, newWorktree: { _ in }, showPullRequest: {}, openPullRequest: { _ in }, applyStash: { _ in },
            dropStash: { _ in }, showChanges: {})
        let head = commit("d000000000", parents: ["c000000000"], head: true)
        let c = commit("c000000000", parents: ["b000000000", "x000000000"])
        let b = commit("b000000000", parents: ["a000000000"])
        let a = commit("a000000000", parents: [])
        let other = commit("x000000000", parents: ["a000000000"])
        let line = OvergitHistoryEdit.branchLine([head, c, other, b, a])
        XCTAssertEqual(line.map(\.sha), [head.sha, c.sha, b.sha, a.sha], "first parents only")
        XCTAssertTrue(OvergitHistoryEdit.branchLine([other, a]).isEmpty, "no HEAD loaded")

        let titles = { (entries: [OvergitMenuEntry]) -> [String] in
            entries.compactMap {
                switch $0 {
                case .item(let title, _, _): title
                case .submenu(let title, _): title
                case .divider: nil
                }
            }
        }
        XCTAssertEqual(titles(OvergitMenus.history(b, current: "main", line: line, actions: actions)), ["Reword…", "Squash into Parent…", "Fix Up into", "Drop…"])
        XCTAssertEqual(titles(OvergitMenus.history(a, current: "main", line: line, actions: actions)), ["Reword…", "Drop…"], "the root: nothing older")
        XCTAssertTrue(OvergitMenus.history(c, current: "main", line: line, actions: actions).isEmpty, "a merge")
        XCTAssertTrue(OvergitMenus.history(other, current: "main", line: line, actions: actions).isEmpty, "not on the branch")
        XCTAssertTrue(OvergitMenus.history(b, current: nil, line: line, actions: actions).isEmpty, "detached")
    }

    func testTheQuestionSaysWhatIsPushed() {
        let b = commit("b000000000", parents: ["a000000000"], subject: "Add the thing")
        let quiet = OvergitHistoryEdit.drop.question(b, branch: "main", rewritten: 3, pushed: 0)
        XCTAssertEqual(quiet.title, "Drop b000000 from main?")
        XCTAssertTrue(quiet.detail.contains("3 commits are made again"))
        XCTAssertFalse(quiet.detail.contains("remote"))
        let loud = OvergitHistoryEdit.reword.question(b, branch: "main", rewritten: 3, pushed: 2)
        XCTAssertTrue(loud.detail.contains("2 of them are already on a remote"))
    }

    // MARK: - a real repository

    private var repo: URL!

    override func setUp() async throws {
        repo = FileManager.default.temporaryDirectory.appendingPathComponent("history-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git(["init", "-q", "-b", "main"])
        // The rebase's own amend reads the repository's config, not the -c of the call.
        for (key, value) in [("user.email", "a@example.test"), ("user.name", "Ada"), ("commit.gpgsign", "false")] {
            try await git(["config", key, value])
        }
        for (file, subject) in [("a", "One"), ("b", "Two"), ("c", "Three"), ("d", "Four")] {
            try "\(file)\n".write(to: repo.appendingPathComponent(file), atomically: true, encoding: .utf8)
            try await git(["add", "-A"])
            try await git(["commit", "-q", "-m", subject])
        }
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: repo)
    }

    @discardableResult
    private func git(_ arguments: [String], environment: [String: String] = [:]) async throws -> String {
        try await Git.run(["-c", "user.email=a@example.test", "-c", "user.name=Ada", "-c", "commit.gpgsign=false"] + arguments, in: repo, environment: environment)
    }

    private func sha(_ ref: String) async throws -> String { try await git(["rev-parse", ref]).trimmingCharacters(in: .whitespacesAndNewlines) }
    private func subjects() async throws -> [String] { try await git(["log", "--format=%s"]).split(separator: "\n").map(String.init) }

    /// What the window does, without the sheets.
    private func edit(_ edit: OvergitHistoryEdit, _ target: String, message: String? = nil) async throws {
        func parents(_ sha: String) async throws -> [String] {
            try await git(OvergitHistoryEdit.parentArguments(sha)).split(whereSeparator: \.isWhitespace).dropFirst().map(String.init)
        }
        let own = try await parents(target)
        let oldest = try XCTUnwrap(edit.oldest(commit(target, parents: own)))
        let base = try await parents(oldest).first
        let range = try await git(OvergitHistoryEdit.rangeArguments(base: base))
        let commits = try XCTUnwrap(OvergitHistoryEdit.linear(range))
        let folder = repo.appendingPathComponent(".git/test-edit")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var amend: String?
        if let message {
            let file = folder.appendingPathComponent("message")
            try message.write(to: file, atomically: true, encoding: .utf8)
            amend = OvergitHistoryEdit.amendCommand(message: file)
        }
        let todo = folder.appendingPathComponent("todo")
        try XCTUnwrap(edit.todo(commit: target, commits: commits, amend: amend)).write(to: todo, atomically: true, encoding: .utf8)
        try await git(OvergitHistoryEdit.rebaseArguments(base: base), environment: OvergitHistoryEdit.environment(todo: todo))
    }

    func testARealRewordSquashFixupAndDrop() async throws {
        // Changes in the files ride along (--autostash).
        try "dirty\n".write(to: repo.appendingPathComponent("a"), atomically: true, encoding: .utf8)

        try await edit(.reword, try await sha("HEAD~2"), message: "Two, said better\n\nWith a body.\n")
        var said = try await subjects()
        XCTAssertEqual(said, ["Four", "Three", "Two, said better", "One"])
        let body = try await git(["log", "-1", "--format=%b", "HEAD~2"])
        XCTAssertEqual(body.trimmingCharacters(in: .whitespacesAndNewlines), "With a body.")

        try await edit(.squashIntoParent, try await sha("HEAD~1"), message: "Two, said better\n\nThree\n")
        said = try await subjects()
        XCTAssertEqual(said, ["Four", "Two, said better", "One"])

        try await edit(.fixup(into: try await sha("HEAD~2")), try await sha("HEAD"))
        said = try await subjects()
        XCTAssertEqual(said, ["Two, said better", "One"], "Four's change went into One")
        let files = try await git(["show", "--name-only", "--format=", "HEAD~1"])
        XCTAssertEqual(files.split(separator: "\n").sorted(), ["a", "d"])

        try await edit(.drop, try await sha("HEAD"))
        said = try await subjects()
        XCTAssertEqual(said, ["One"])
        XCTAssertEqual(try String(contentsOf: repo.appendingPathComponent("a"), encoding: .utf8), "dirty\n", "the change in the files is back")
        XCTAssertFalse(FileManager.default.fileExists(atPath: repo.appendingPathComponent("b").path), "dropped with its commit")
    }

    func testTheRootIsRewordedWithRoot() async throws {
        let root = try await sha("HEAD~3")
        try await edit(.reword, root, message: "The very first\n")
        let said = try await subjects()
        XCTAssertEqual(said.last, "The very first")
        XCTAssertEqual(said.count, 4)
    }
}
