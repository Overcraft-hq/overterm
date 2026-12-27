import XCTest

@testable import Overterm
@testable import OvertermCore

/// ERA-N2: per-turn checkpoints in a store of Overterm's, against real
/// temporary repositories.
@MainActor
final class CheckpointsTests: XCTestCase {
    private var scratch: URL!
    private var repo: URL!
    private var checkpoints: Checkpoints!

    override func setUp() async throws {
        scratch = FileManager.default.temporaryDirectory.appendingPathComponent("checkpoints-\(UUID().uuidString)", isDirectory: true)
        repo = scratch.appendingPathComponent("repo", isDirectory: true)
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git("init", "-q", "-b", "main")
        try write("a.txt", "one\n")
        try write(".gitignore", "*.log\n")
        try await git("add", "-A")
        try await git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init")
        checkpoints = Checkpoints(base: scratch.appendingPathComponent("support/Checkpoints", isDirectory: true))
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: scratch)
    }

    @discardableResult
    private func git(_ arguments: String..., in folder: URL? = nil) async throws -> String {
        try await Git.run(arguments, in: folder ?? repo)
    }

    private func write(_ path: String, _ text: String, in folder: URL? = nil) throws {
        let url = (folder ?? repo).appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func read(_ path: String) -> String? { try? String(contentsOf: repo.appendingPathComponent(path), encoding: .utf8) }

    private func taken(_ outcome: Checkpoints.Outcome, file: StaticString = #filePath, line: UInt = #line) -> Checkpoint? {
        guard case .taken(let checkpoint) = outcome else {
            XCTFail("not taken: \(outcome)", file: file, line: line)
            return nil
        }
        return checkpoint
    }

    func testATurnIsCheckpointedOutsideTheRepository() async throws {
        try write("a.txt", "two\n")
        try write("new.txt", "made by the agent\n")
        try write("debug.log", "ignored\n")
        try await git("add", "a.txt")  // the user's index has something staged
        let indexBefore = try Data(contentsOf: repo.appendingPathComponent(".git/index"))

        let first = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: "Claude Code"))
        XCTAssertEqual(first?.turn, 1)
        XCTAssertEqual(first?.agent, "Claude Code")
        XCTAssertEqual(first?.title, "After turn 1")

        // The user's repository: no ref, no stash, the index byte for byte.
        let refs = try await git("for-each-ref", "--format=%(refname)")
        XCTAssertEqual(refs.trimmingCharacters(in: .whitespacesAndNewlines), "refs/heads/main")
        let stashes = try await git("stash", "list")
        XCTAssertEqual(stashes, "")
        XCTAssertEqual(try Data(contentsOf: repo.appendingPathComponent(".git/index")), indexBefore)
        let status = try await git("status", "--porcelain")
        XCTAssertEqual(status.split(separator: "\n").count, 2, "a.txt staged, new.txt untracked")

        // The store borrows the repository's objects.
        let stores = try FileManager.default.contentsOfDirectory(at: checkpoints.base, includingPropertiesForKeys: nil)
        XCTAssertEqual(stores.count, 1)
        let alternates = try String(contentsOf: stores[0].appendingPathComponent("objects/info/alternates"), encoding: .utf8)
        XCTAssertTrue(alternates.hasSuffix(".git/objects\n"), alternates)

        // Nothing changed: no new checkpoint.
        guard case .unchanged(let same) = await checkpoints.take(at: repo, reason: .beforePrompt, agent: nil) else { return XCTFail("a new one") }
        XCTAssertEqual(same.id, first?.id)

        // The untracked file is in it, the ignored one isn't.
        let tree = try await Git.run(
            ["ls-tree", "-r", "--name-only", first!.tree], in: repo,
            environment: ["GIT_DIR": stores[0].path, "GIT_CONFIG_GLOBAL": "/dev/null"])
        XCTAssertEqual(tree.split(separator: "\n").map(String.init), [".gitignore", "a.txt", "new.txt"])
    }

    func testSinceAndRestore() async throws {
        try write("keep.txt", "good turn\n")
        let good = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: "Codex"))
        // The next turn breaks it, deletes a.txt and adds a file.
        try write("keep.txt", "broken\n")
        try FileManager.default.removeItem(at: repo.appendingPathComponent("a.txt"))
        try write("sub/junk.txt", "junk\n")
        let bad = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: "Codex"))
        XCTAssertEqual(bad?.turn, 2)
        let list = await checkpoints.list(at: repo)
        XCTAssertEqual(list.map(\.turn), [2, 1])

        // Since Checkpoint starts on the newest that differs from now: the
        // turn before.
        let result = await checkpoints.read(at: repo) { list, now in Checkpoint.defaultPick(list, now: now) }
        guard case .success(let reading) = result else { return XCTFail("\(result)") }
        XCTAssertEqual(reading.picked?.id, good?.id)
        XCTAssertEqual(reading.files.map(\.path), ["a.txt", "keep.txt", "sub/junk.txt"])
        XCTAssertEqual(reading.files.map(\.kind), [.deleted, .modified, .added])
        let diff = await checkpoints.diff(of: reading.files[1], from: good!.tree, to: reading.now!, at: repo)
        XCTAssertTrue(diff.contains("-good turn") && diff.contains("+broken"), diff)

        // Restore: a checkpoint first, then the files back, the new ones gone.
        let restored = await checkpoints.restore(good!, at: repo)
        guard case .success(let plan) = restored else { return XCTFail("\(restored)") }
        XCTAssertEqual(plan.write.sorted(), ["a.txt", "keep.txt"])
        XCTAssertEqual(plan.remove, ["sub/junk.txt"])
        XCTAssertEqual(read("keep.txt"), "good turn\n")
        XCTAssertEqual(read("a.txt"), "one\n")
        XCTAssertFalse(FileManager.default.fileExists(atPath: repo.appendingPathComponent("sub").path), "its empty folder too")
        let after = await checkpoints.list(at: repo)
        XCTAssertEqual(after.first?.id, bad?.id, "the state before it already kept: no new checkpoint of the same tree")

        // And undone by restoring that.
        guard case .success = await checkpoints.restore(after[0], at: repo) else { return XCTFail("undo") }
        XCTAssertEqual(read("keep.txt"), "broken\n")
        XCTAssertEqual(read("sub/junk.txt"), "junk\n")
        XCTAssertNil(read("a.txt"))
    }

    /// Not in the checkpoint isn't made since: what was ignored then comes
    /// into view when its line leaves `.gitignore`, and is the person's.
    func testARestoreLeavesWhatWasIgnoredThen() async throws {
        try write(".gitignore", "*.log\n.env\n/out/\n")
        try write("sub/.gitignore", "local.*\n!local.keep\n")
        try write(".env", "TOKEN=x\n")
        try write("sub/local.json", "{}\n")
        try write("out/big.bin", "big\n")
        let good = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: "Codex"))
        // The agent's turn: it ignores nothing any more, and makes files.
        try FileManager.default.removeItem(at: repo.appendingPathComponent(".gitignore"))
        try FileManager.default.removeItem(at: repo.appendingPathComponent("sub/.gitignore"))
        try write("sub/local.keep", "made since\n")
        try write("made.txt", "made since\n")
        try write(":(top)odd.log", "made since, and ignored\n")

        let result = await checkpoints.read(at: repo) { list, _ in list.first }
        guard case .success(let reading) = result else { return XCTFail("\(result)") }
        let stay: Set<String> = [".env", "sub/local.json", "out/big.bin", ":(top)odd.log"]
        XCTAssertEqual(reading.left, stay)
        let said = CheckpointRestorePlan.summary(reading.files, left: reading.left)
        XCTAssertTrue(said.contains(".env — left: it was ignored then"), said)
        XCTAssertTrue(said.contains("made.txt — removed"), said)

        guard case .success(let plan) = await checkpoints.restore(good!, at: repo) else { return XCTFail("restore") }
        XCTAssertEqual(Set(plan.left), stay)
        XCTAssertEqual(plan.remove.sorted(), ["made.txt", "sub/local.keep"])
        XCTAssertEqual(read(".env"), "TOKEN=x\n")
        XCTAssertEqual(read("sub/local.json"), "{}\n")
        XCTAssertEqual(read("out/big.bin"), "big\n")
        XCTAssertEqual(read(".gitignore"), "*.log\n.env\n/out/\n")
        XCTAssertNil(read("made.txt"))
        XCTAssertNil(read("sub/local.keep"))
        let store = try FileManager.default.contentsOfDirectory(atPath: checkpoints.base.path)
        let inside = try FileManager.default.contentsOfDirectory(atPath: checkpoints.base.appendingPathComponent(store[0]).path)
        XCTAssertFalse(inside.contains { $0.contains("rules") }, "\(inside)")
    }

    func testSkippedWhileTheUsersGitRunsAndOverTheCap() async throws {
        try write(".git/index.lock", "")
        guard case .skipped(let why) = await checkpoints.take(at: repo, reason: .turnEnded, agent: nil) else { return XCTFail("taken") }
        XCTAssertEqual(why, "Not taken: git is busy in this checkout")
        try FileManager.default.removeItem(at: repo.appendingPathComponent(".git/index.lock"))

        checkpoints.maxFiles = 2
        for index in 0..<3 { try write("f\(index).txt", "\(index)\n") }
        guard case .skipped(let cap) = await checkpoints.take(at: repo, reason: .turnEnded, agent: nil) else { return XCTFail("taken") }
        XCTAssertTrue(cap.contains("over the 2 a checkpoint reads"), cap)
        let top = URL(fileURLWithPath: try await git("rev-parse", "--show-toplevel").trimmingCharacters(in: .whitespacesAndNewlines))
        XCTAssertEqual(checkpoints.skipReason(at: top), cap)
        checkpoints.maxFiles = 100
        _ = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: nil))
        XCTAssertNil(checkpoints.skipReason(at: top))
    }

    func testALinkedWorktreeAndItsCleanUp() async throws {
        let worktree = scratch.appendingPathComponent("repo-feat", isDirectory: true)
        try await git("worktree", "add", "-q", "-b", "feat", worktree.path)
        try write("b.txt", "feat\n", in: worktree)
        _ = taken(await checkpoints.take(at: worktree, reason: .turnEnded, agent: nil))
        _ = taken(await checkpoints.take(at: repo.appendingPathComponent("."), reason: .beforePrompt, agent: nil))
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: checkpoints.base.path).count, 2, "a store a checkout")

        try await git("worktree", "remove", "--force", worktree.path)
        CheckpointPlace.removeGone(in: checkpoints.base)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: checkpoints.base.path).count, 1, "the removed worktree's store gone")
        let left = await checkpoints.list(at: repo)
        XCTAssertEqual(left.count, 1)
    }

    /// A checkout on a disk that isn't connected keeps its checkpoints.
    func testACheckoutOutOfReachIsNotGone() async throws {
        _ = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: nil))
        let base = checkpoints.base
        let store = base.appendingPathComponent(try FileManager.default.contentsOfDirectory(atPath: base.path)[0])
        let named = store.appendingPathComponent(CheckpointPlace.worktreeFile)
        try "/Volumes/ot-\(UUID().uuidString)/shop\n".write(to: named, atomically: true, encoding: .utf8)
        CheckpointPlace.removeGone(in: base)
        XCTAssertTrue(FileManager.default.fileExists(atPath: store.path))
        try "\(scratch.path)/deleted\n".write(to: named, atomically: true, encoding: .utf8)
        CheckpointPlace.removeGone(in: base)
        XCTAssertFalse(FileManager.default.fileExists(atPath: store.path))
    }

    func testOldOnesAreLetGo() async throws {
        checkpoints.keep = 2
        for index in 0..<4 {
            try write("a.txt", "\(index)\n")
            _ = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: nil))
        }
        let kept = await checkpoints.list(at: repo)
        XCTAssertEqual(kept.map(\.turn), [4, 3])
        // Nothing holds on to those let go: git may take their files back.
        let store = checkpoints.base.appendingPathComponent(try FileManager.default.contentsOfDirectory(atPath: checkpoints.base.path)[0])
        let reached = try await Git.run(
            ["rev-list", "--all"], in: store, environment: ["GIT_DIR": store.path, "GIT_CONFIG_GLOBAL": "/dev/null"])
        XCTAssertEqual(Set(reached.split(separator: "\n").map(String.init)), Set(kept.map(\.id)))
    }

    /// A store of a version that linked each checkpoint to the one before:
    /// what was let go of is freed, what is kept is whole.
    func testAnOlderStoreGivesItsSpaceBack() async throws {
        for index in 0..<3 {
            try write("a.txt", "\(index)\n")
            _ = taken(await checkpoints.take(at: repo, reason: .turnEnded, agent: nil))
        }
        let store = checkpoints.base.appendingPathComponent(try FileManager.default.contentsOfDirectory(atPath: checkpoints.base.path)[0])
        func inStore(_ arguments: String...) async throws -> String {
            let identity = [
                "GIT_DIR": store.path, "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t", "GIT_COMMITTER_NAME": "t",
                "GIT_COMMITTER_EMAIL": "t@t",
            ]
            return try await Git.run(arguments, in: store, environment: identity).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        var last: String?
        for number in 1...3 {
            let ref = Checkpoint.ref(number)
            let tree = try await inStore("rev-parse", ref + "^{tree}")
            let message = Checkpoint.message(reason: .turnEnded, turn: number, agent: nil)
            let commit =
                if let last { try await inStore("commit-tree", tree, "-p", last, "-m", message) } else {
                    try await inStore("commit-tree", tree, "-m", message)
                }
            _ = try await inStore("update-ref", ref, commit)
            last = commit
        }
        let gone = try await inStore("rev-parse", Checkpoint.ref(1) + ":a.txt")
        _ = try await inStore("update-ref", "-d", Checkpoint.ref(1))
        _ = try await inStore("prune", "--expire=now")
        let held = try await inStore("cat-file", "-t", gone)
        XCTAssertEqual(held, "blob", "the ones after it kept it")

        // What only the store's index has, from a Since read, stays as well.
        try write("read.txt", "only read\n")
        _ = await checkpoints.read(at: repo) { list, _ in list.first }
        await CheckpointPlace.cutParents(in: checkpoints.base, olderThan: "now")
        let left = try await inStore("rev-list", "--all", "--count")
        XCTAssertEqual(left, "2")
        let there = try? await inStore("cat-file", "-t", gone)
        XCTAssertNil(there, "and now it is gone")
        let kept = await checkpoints.list(at: repo)
        XCTAssertEqual(kept.map(\.turn), [3, 2])
        guard case .success = await checkpoints.restore(kept[1], at: repo) else { return XCTFail("restore") }
        XCTAssertEqual(read("a.txt"), "1\n")
        await CheckpointPlace.cutParents(in: checkpoints.base, olderThan: "now")
        let after = await checkpoints.list(at: repo)
        XCTAssertEqual(after.map(\.reason), [.beforeRestore, .turnEnded, .turnEnded], "nothing more to cut")
    }

    // MARK: Pure

    func testMessageAndRefsRoundTrip() {
        let message = Checkpoint.message(reason: .turnEnded, turn: 3, agent: "Claude Code")
        let refs = "refs/checkpoints/00000007\u{1f}abc\u{1f}def\u{1f}1700000000\u{1f}\(message)\u{1e}\nrefs/checkpoints/00000002\u{1f}x\u{1f}y\u{1f}1\u{1f}Something else\u{1e}"
        let parsed = Checkpoint.parse(refs: refs)
        XCTAssertEqual(parsed.count, 1, "a commit not ours left out")
        XCTAssertEqual(parsed.first?.sequence, 7)
        XCTAssertEqual(parsed.first?.turn, 3)
        XCTAssertEqual(parsed.first?.agent, "Claude Code")
        XCTAssertEqual(parsed.first?.tree, "def")
        XCTAssertEqual(Checkpoint.ref(7), "refs/checkpoints/00000007")
    }

    func testLabelsAndPicks() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let now = Date(timeIntervalSince1970: 1_700_000_000)
        let today = Checkpoint(id: "b", tree: "t2", sequence: 2, date: now.addingTimeInterval(-60), reason: .turnEnded, turn: 4, agent: "Codex")
        let earlier = Checkpoint(id: "a", tree: "t1", sequence: 1, date: now.addingTimeInterval(-3 * 86_400), reason: .beforePrompt, turn: 3, agent: nil)
        XCTAssertEqual(today.label(now: now, calendar: calendar), "After turn 4 · Codex · 22:12")
        XCTAssertEqual(earlier.label(now: now, calendar: calendar), "Before a prompt · 11 Nov 22:13")
        XCTAssertEqual(Checkpoint.defaultPick([today, earlier], now: "t2")?.id, "a", "the newest that differs from now")
        XCTAssertEqual(Checkpoint.defaultPick([today, earlier], now: "t9")?.id, "b")
        XCTAssertEqual(Checkpoint.defaultPick([today], now: "t2")?.id, "b")
        XCTAssertEqual(Checkpoint.expired([today, earlier], keep: 5, maxAge: 86_400, now: now).map(\.id), ["a"])
        XCTAssertEqual(Checkpoint.expired([earlier], keep: 5, maxAge: 86_400, now: now), [], "the newest is never let go of")
    }

    func testTurnEnds() {
        XCTAssertTrue(Checkpoint.endsTurn(.progress(active: false, failed: false), wasWorking: true, isWorking: false))
        XCTAssertFalse(Checkpoint.endsTurn(.progress(active: true, failed: false), wasWorking: false, isWorking: true))
        XCTAssertFalse(Checkpoint.endsTurn(.progress(active: false, failed: false), wasWorking: false, isWorking: false))
        XCTAssertTrue(Checkpoint.endsTurn(.notification(title: "Claude", body: "waiting for your input"), wasWorking: false, isWorking: false))
        XCTAssertFalse(Checkpoint.endsTurn(.bell, wasWorking: true, isWorking: true))
    }

    func testCapAndRestoreWords() {
        XCTAssertNil(CheckpointCap.refusal(count: 10, bytes: 1000))
        XCTAssertEqual(
            CheckpointCap.refusal(count: 10, bytes: 1_610_612_736), "Not taken: 1.5 GB of new or changed files, over the 1 GB a checkpoint reads")
        let files = [
            ChangedFile(path: "new.txt", originalPath: nil, kind: .added, isStaged: false, hasUnstaged: false),
            ChangedFile(path: "gone.txt", originalPath: nil, kind: .deleted, isStaged: false, hasUnstaged: false),
            ChangedFile(path: "a.txt", originalPath: nil, kind: .modified, isStaged: false, hasUnstaged: false),
        ]
        XCTAssertEqual(CheckpointRestorePlan.summary(files, limit: 2), "new.txt — removed\ngone.txt — brought back\nand 1 more")
        let plan = CheckpointRestorePlan(nameStatusZ: "M\0a.txt\0D\0new.txt\0A\0gone.txt\0")
        XCTAssertEqual(plan, CheckpointRestorePlan(write: ["a.txt", "gone.txt"], remove: ["new.txt"]))
    }

    func testStoreNames() {
        let a = CheckpointPlace.storeName(for: URL(fileURLWithPath: "/w/my repo"))
        let b = CheckpointPlace.storeName(for: URL(fileURLWithPath: "/x/my repo"))
        XCTAssertTrue(a.hasPrefix("my-repo-") && a.hasSuffix(".git"), a)
        XCTAssertNotEqual(a, b)
    }
}
