#if E2E
import AppKit
import Foundation

/// #61 and ACT-N1: a repository's run and archive commands and its port
/// blocks — a block a new checkout, never overlapping, its tabs given
/// PORT; Run typed in a new tab of the checkout; the archive command
/// Finish Task's step, its exit code heard from the shell, a failure
/// holding the removal until the person goes on.
extension E2ERunner {
    func taskScriptChecks(repo: URL) async {
        let marker = out("task-run")
        let archived = out("task-archived")
        let ports = TaskPorts(enabled: true, size: 4, variables: ["API_PORT"])
        var setup = TaskSetup(run: "echo ran-$PORT-$API_PORT > \(marker.path)", archive: "echo archived > \(archived.path); false", ports: ports)
        try? TaskSetupStore.save(setup, for: repo)
        let saved = TaskSetupStore.setup(for: repo)
        check("the run and archive commands and the ports are kept with the setup", saved == setup, "\(saved)")

        // Two checkouts, a block each.
        do {
            try await app.createTask(repo: repo, branch: "feat/ports-a", base: "main", agent: nil, setup: setup)
            try await app.createTask(repo: repo, branch: "feat/ports-b", base: "main", agent: nil, setup: setup)
        } catch {
            return check("New Task with ports", false, error.localizedDescription)
        }
        let pathA = scratch.appendingPathComponent("proj-wt-feat-ports-a")
        let pathB = scratch.appendingPathComponent("proj-wt-feat-ports-b")
        let reservations = TaskPortReservations.shared
        let a = reservations.block(containing: pathA.path)
        let b = reservations.block(containing: pathB.path)
        check("each new checkout gets a port block", a != nil && b != nil && a?.size == 4, "\(reservations.blocks)")
        if let a, let b { check("…and they never overlap", !a.range.overlaps(b.range), "\(a.range) \(b.range)") }
        let file = (try? String(contentsOf: AppEnvironment.taskPortsFile, encoding: .utf8)) ?? ""
        check("kept in Overterm's own folder", file.contains("feat/ports-a"))
        let status = (try? await Git.run(["status", "--porcelain"], in: repo)) ?? "unread"
        check("nothing of it in the repository", !status.contains("task-ports"), status)

        // The task's tab (b's, selected) has PORT and the variable named.
        guard let b, let tabB = app.store.selected else { return check("the second task's tab", false) }
        _ = await eventually(10) { tabB.workingDirectory == pathB.path }
        await waitForPrompt()
        await runAndExpect(
            "echo $PORT $API_PORT > \(out("task-port").path)", file: out("task-port"), content: "\(b.start) \(b.start + 1)",
            "its tab's shell has PORT and the variables named")

        // Activity's Listening and the agents' port list say the blocks.
        check(
            "Listening names the reserved blocks",
            TaskPortAllocation.summary(reservations.blocks)?.contains("\(b.span) feat/ports-b") == true,
            TaskPortAllocation.summary(reservations.blocks) ?? "none")

        // Run “…”: the tab menu's item, typed in a new tab of the checkout.
        let item = app.taskRunMenuItem(for: tabB)
        check("a tab in the checkout offers Run “…”", item?.title.hasPrefix("Run “echo ran-") == true, item?.title ?? "none")
        check("⌘K offers it too", app.taskRunPaletteItems().first?.title == item?.title)
        app.runTaskRunCommand(in: pathB)
        check(
            "Run types it in a new tab of the checkout, with its block's ports",
            await eventually(15) { (try? String(contentsOf: marker, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) == "ran-\(b.start)-\(b.start + 1)" },
            (try? String(contentsOf: marker, encoding: .utf8)) ?? "missing")

        // The archive command, Finish Task's step: it fails, the worktree stays.
        let worktree = app.worktrees.worktrees.first { $0.path.standardizedFileURL == pathA.standardizedFileURL }
        guard let worktree else { return check("the first task's worktree is listed", false) }
        app.closeTabsWithoutAsking(app.tabs(in: worktree))
        let model = app.finishTaskModel
        app.finishTask(worktree)
        check(
            "Finish Task has the archive step, before the tabs",
            await eventually(10) { model.facts.map { FinishTask.rows($0).map(\.step) } == [.review, .pullRequest, .stack, .archive, .tabs, .worktree] },
            "\(String(describing: model.facts.map { FinishTask.rows($0).map(\.step) }))")
        check("…holding the removal until it runs", model.facts.map { FinishTask.row(.worktree, $0).state } == .blocked)
        model.act(.archive)
        check(
            "it is typed in a tab of the worktree, and its failure heard",
            await eventually(20) { model.archiveState(pathA) == .finished(exit: 1) }, "\(model.archiveState(pathA))")
        check("its output ran there", (try? String(contentsOf: archived, encoding: .utf8)) == "archived\n")
        check("its tab stays, named for it", app.tabs(in: worktree).contains { $0.title == TaskScripts.archiveTabTitle(worktree.displayName) })
        let failed = model.facts.map { FinishTask.row(.worktree, $0) }
        check("a failure holds the removal", failed?.state == .blocked, failed?.detail ?? "")
        model.actSecondary(.archive)
        check("Go On Anyway lets it go on", model.archiveState(pathA) == .wentOn)

        // Again, with a command that succeeds.
        setup.archive = "echo archived-ok > \(archived.path)"
        try? TaskSetupStore.save(setup, for: repo)
        model.setArchiveState(.notRun, for: pathA)
        model.act(.archive)
        check(
            "a command that succeeds ticks the step", await eventually(20) { model.archiveState(pathA) == .finished(exit: 0) },
            "\(model.archiveState(pathA))")
        app.closeTabsWithoutAsking(app.tabs(in: worktree))
        check(
            "…and, its tab closed, the removal is offered",
            await eventually(5) { model.facts.map { FinishTask.row(.worktree, $0).state } == .todo })

        // Left as the scenario found it: no setup, Finish Task closed.
        app.rightPane.finishOpened = false
        app.rightPane.mode = .changes
        try? TaskSetupStore.save(TaskSetup(), for: repo)
        app.closeTabsWithoutAsking(app.tabs(in: app.worktrees.worktrees.first { $0.path.standardizedFileURL == pathB.standardizedFileURL } ?? worktree))
    }
}
#endif
