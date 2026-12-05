import XCTest

@testable import Overterm
@testable import OvertermCore

/// #61 and ACT-N1: a repository's run and archive commands and its port
/// blocks — kept with its setup (an older file still reads), blocks that
/// never overlap across checkouts, the variables a pane is given, and the
/// archive step that holds the worktree's removal until it ends well, is
/// skipped, or is gone on from.
final class TaskScriptsAndPortsTests: XCTestCase {
    private var scratch: URL!

    override func setUpWithError() throws {
        scratch = FileManager.default.temporaryDirectory.appendingPathComponent("task-ports-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: scratch)
    }

    // MARK: The setup

    func testAnOlderSetupFileStillReads() throws {
        let file = scratch.appendingPathComponent("task-setups.json")
        try #"{"/tmp/fake-repo":{"copy":[".env"],"command":"npm ci"}}"#.write(to: file, atomically: true, encoding: .utf8)
        let setup = TaskSetupStore.setup(for: URL(fileURLWithPath: "/tmp/fake-repo"), file: file)
        XCTAssertEqual(setup.copy, [".env"])
        XCTAssertEqual(setup.command, "npm ci")
        XCTAssertEqual(setup.run, "")
        XCTAssertEqual(setup.archive, "")
        XCTAssertFalse(setup.ports.enabled, "ports are off unless turned on (D-8 (b))")
    }

    func testRunArchiveAndPortsRoundTrip() throws {
        let file = scratch.appendingPathComponent("task-setups.json")
        let repo = URL(fileURLWithPath: "/tmp/fake-repo")
        let setup = TaskSetup(run: "npm run dev", archive: "docker compose down", ports: TaskPorts(enabled: true, size: 5, variables: ["API_PORT"]))
        try TaskSetupStore.save(setup, for: repo, file: file)
        XCTAssertEqual(TaskSetupStore.setup(for: repo, file: file), setup)
        XCTAssertFalse(setup.isEmpty)
    }

    func testAPresetKeepsTheRepositorysScriptsAndPorts() {
        let typed = TaskSetup(copy: [".env"], command: "make", run: "make run", archive: "make clean", ports: TaskPorts(enabled: true))
        let stored = TaskSetup(copy: [".env.local"], command: "npm ci")
        let kept = stored.withRepositoryParts(of: typed)
        XCTAssertEqual(kept.copy, [".env.local"])
        XCTAssertEqual(kept.command, "npm ci")
        XCTAssertEqual(kept.run, "make run")
        XCTAssertEqual(kept.archive, "make clean")
        XCTAssertTrue(kept.ports.enabled)
    }

    func testEachCommandIsOneLine() {
        XCTAssertNil(TaskSetup(run: "npm run dev", archive: "make clean").problem)
        XCTAssertNotNil(TaskSetup(run: "a\nb").problem)
        XCTAssertNotNil(TaskSetup(archive: "a\nb").problem)
    }

    func testRunTitle() {
        XCTAssertEqual(TaskScripts.runTitle("npm run dev"), "Run “npm run dev”")
        XCTAssertTrue(TaskScripts.runTitle(String(repeating: "x", count: 80)).hasSuffix("…”"))
    }

    // MARK: Ports

    func testVariableNames() {
        XCTAssertEqual(TaskPorts.variables("VITE_PORT, API_PORT PORT\nVITE_PORT"), ["VITE_PORT", "API_PORT"])
        XCTAssertTrue(TaskPorts.isVariableName("API_PORT"))
        XCTAssertFalse(TaskPorts.isVariableName("1PORT"))
        XCTAssertFalse(TaskPorts.isVariableName("API-PORT"))
        XCTAssertFalse(TaskPorts.isVariableName("OVERTERM_RUN"), "Overterm's own are never handed out")
        XCTAssertNotNil(TaskPorts(enabled: true, size: 2, variables: ["A", "B"]).problem, "three variables need three ports")
        XCTAssertNil(TaskPorts(enabled: true, size: 3, variables: ["A", "B"]).problem)
        XCTAssertNotNil(TaskPorts(enabled: true, size: 1).problem)
        XCTAssertNil(TaskPorts(enabled: false, size: 1).problem, "an unused setting isn't checked")
    }

    func testAllocationNeverOverlaps() {
        var reserved: [ClosedRange<Int>] = []
        for size in [10, 3, 10, 7, 10] {
            guard let block = TaskPortAllocation.allocate(size: size, reserved: reserved) else { return XCTFail("no block") }
            XCTAssertEqual(block.count, size)
            XCTAssertFalse(reserved.contains { $0.overlaps(block) }, "\(block) overlaps \(reserved)")
            reserved.append(block)
        }
        XCTAssertEqual(reserved.first, 42000...42009)
        XCTAssertEqual(reserved[1], 42010...42012)
    }

    func testAllocationFillsAGapAndSkipsBusyPorts() {
        let gap = TaskPortAllocation.allocate(size: 5, reserved: [42000...42009, 42020...42029])
        XCTAssertEqual(gap, 42010...42014)
        let busy = TaskPortAllocation.allocate(size: 5, reserved: [], isBusy: { $0 == 42002 })
        XCTAssertEqual(busy, 42003...42007)
        XCTAssertNil(TaskPortAllocation.allocate(size: 10, reserved: [], within: 100...105), "none left is nil, never a block past the range")
    }

    func testABlocksEnvironment() {
        let block = TaskPortBlock(worktree: "/tmp/fake-repo-wt-a", repo: "/tmp/fake-repo", name: "a", start: 42010, size: 3, variables: ["VITE_PORT", "API_PORT", "EXTRA"])
        XCTAssertEqual(
            block.environment, ["PORT": "42010", "VITE_PORT": "42011", "API_PORT": "42012", TaskPortBlock.rangeVariable: "42010-42012"],
            "a variable past the block isn't given")
        XCTAssertEqual(block.variable(for: 42010), "PORT")
        XCTAssertEqual(block.variable(for: 42012), "API_PORT")
        XCTAssertNil(block.variable(for: 42013))
        XCTAssertTrue(block.contains(directory: "/tmp/fake-repo-wt-a/src"))
        XCTAssertFalse(block.contains(directory: "/tmp/fake-repo-wt-ab"))
    }

    @MainActor
    func testReservationsAcrossWorktrees() throws {
        let file = scratch.appendingPathComponent("task-ports.json")
        let store = TaskPortReservations(file: file)
        let repo = URL(fileURLWithPath: "/tmp/fake-repo")
        let on = TaskPorts(enabled: true, size: 4, variables: ["API_PORT"])
        let a = store.reserve(worktree: scratch.appendingPathComponent("a"), repo: repo, name: "a", ports: on, exists: { _ in true })
        let b = store.reserve(worktree: scratch.appendingPathComponent("b"), repo: repo, name: "b", ports: on, exists: { _ in true })
        XCTAssertNotNil(a)
        XCTAssertNotNil(b)
        XCTAssertFalse(a!.range.overlaps(b!.range))
        XCTAssertEqual(store.reserve(worktree: scratch.appendingPathComponent("a"), repo: repo, name: "a", ports: on), a, "a checkout keeps its block")
        XCTAssertNil(store.reserve(worktree: scratch.appendingPathComponent("c"), repo: repo, name: "c", ports: TaskPorts()), "off: nothing reserved")
        XCTAssertEqual(store.environment(forDirectory: scratch.appendingPathComponent("b/src").path)["PORT"], String(b!.start))
        XCTAssertEqual(store.environment(forDirectory: "/tmp/elsewhere"), [:])
        // Read again from the file, 0600.
        XCTAssertEqual(TaskPortReservations(file: file).blocks.count, 2)
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
        store.release(worktree: scratch.appendingPathComponent("a"))
        XCTAssertEqual(store.blocks.map(\.name), ["b"])
        // A gone checkout's block is given back, and its ports reused.
        store.pruneGone(exists: { _ in false })
        XCTAssertTrue(store.blocks.isEmpty)
        XCTAssertEqual(TaskPortAllocation.summary([b!]), "Port blocks reserved by New Task: \(b!.span) b.")
    }

    // MARK: The archive step

    private func facts(_ archive: FinishTask.ArchiveScript?, tabs: [String] = []) -> FinishTask.Facts {
        FinishTask.Facts(name: "billing", path: "/tmp/fake-billing", branch: "feat/billing", base: "origin/main", ahead: 1, tabs: tabs, archive: archive)
    }

    func testNoArchiveCommandNoStep() {
        XCTAssertFalse(FinishTask.rows(facts(nil)).contains { $0.step == .archive })
        XCTAssertEqual(FinishTask.row(.worktree, facts(nil)).state, .todo)
    }

    func testTheArchiveStepHoldsTheRemoval() {
        let notRun = facts(.init(command: "make clean"))
        XCTAssertEqual(FinishTask.rows(notRun).map(\.step), [.review, .pullRequest, .stack, .archive, .tabs, .worktree])
        let row = FinishTask.row(.archive, notRun)
        XCTAssertEqual(row.state, .todo)
        XCTAssertEqual(row.button, "Run")
        XCTAssertEqual(row.secondary, "Skip")
        XCTAssertEqual(FinishTask.row(.worktree, notRun).state, .blocked)

        let running = facts(.init(command: "make clean", state: .running))
        XCTAssertNil(FinishTask.row(.archive, running).button)
        XCTAssertEqual(FinishTask.row(.worktree, running).state, .blocked)

        for ok in [FinishTask.ArchiveState.finished(exit: 0), .finished(exit: nil), .skipped, .wentOn] {
            let f = facts(.init(command: "make clean", state: ok))
            XCTAssertEqual(FinishTask.row(.archive, f).state, .done, "\(ok)")
            XCTAssertEqual(FinishTask.row(.worktree, f).state, .todo, "\(ok)")
        }

        for bad in [FinishTask.ArchiveState.finished(exit: 2), .stopped] {
            let f = facts(.init(command: "make clean", state: bad))
            let row = FinishTask.row(.archive, f)
            XCTAssertEqual(row.button, "Run Again")
            XCTAssertEqual(row.secondary, "Go On Anyway")
            XCTAssertEqual(FinishTask.row(.worktree, f).state, .blocked)
            XCTAssertTrue(FinishTask.row(.worktree, f).detail.contains("failed"))
            XCTAssertTrue(bad.failed)
        }
        XCTAssertTrue(FinishTask.row(.archive, facts(.init(command: "x", state: .finished(exit: 2)))).detail.contains("exit 2"))
    }

    func testTabsStillComeFirst() {
        let f = facts(.init(command: "make clean", state: .skipped), tabs: ["Archive: billing"])
        XCTAssertTrue(FinishTask.row(.worktree, f).detail.contains("Close its tabs first"))
    }
}
