import AppKit
import Combine
import Overterm
import OvertermDocker

/// Finish Task (AGT-N2): a worktree's task wound down from one place, the
/// right slot — its review, its pull request, its stack, its tabs and the
/// worktree, in that order. Each step is the verb that already exists
/// (GIT-N6's worktree verbs, Compose Down, closing tabs, Remove
/// Worktree…), and each destructive one asks as it always has: nothing is
/// removed or deleted without the person's yes in that question, and the
/// branch is never deleted here.
extension TerminalWindowController {
    package static let finishTaskTitle = "Finish Task…"

    /// The worktree a tab is in, when it is a linked one.
    package func finishableWorktree(of tab: Tab) -> Worktree? {
        let folder = tab.askableAgent?.pane.workingDirectory ?? tab.workingDirectory ?? tab.agentDirectory
        guard let folder, let worktree = Worktree.containing(folder, in: worktrees.worktrees), !worktree.isMain else { return nil }
        return worktree
    }

    /// The tab menu's item, for a tab in a linked worktree.
    package func finishTaskMenuItem(for tab: Tab) -> NSMenuItem? {
        guard let worktree = finishableWorktree(of: tab) else { return nil }
        return ClosureMenuItem(Self.finishTaskTitle) { [weak self] in self?.finishTask(worktree) }
    }

    /// The pane over `worktree`, in the right slot.
    package func finishTask(_ worktree: Worktree) {
        wireFinishTask()
        worktrees.readStatuses(force: true)
        finishTaskModel.open(worktree.path)
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.finishOpened = true
        rightPane.mode = .finish
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// The model's reads and buttons, and what makes it read again — once.
    private func wireFinishTask() {
        guard !finishTaskWired else { return }
        finishTaskWired = true
        finishTaskModel.read = { [weak self] path in self?.finishTaskFacts(path) }
        finishTaskModel.perform = { [weak self] step, path in self?.finishTaskStep(step, path) }
        finishTaskModel.performSecondary = { [weak self] step, path in self?.finishTaskSecondary(step, path) }
        // Read again as what it says changes, only while it shows.
        let changes: [AnyPublisher<Void, Never>] = [
            store.$tabs.map { _ in () }.eraseToAnyPublisher(),
            worktrees.$worktrees.map { _ in () }.eraseToAnyPublisher(),
            worktrees.$statuses.map { _ in () }.eraseToAnyPublisher(),
            worktrees.$pullRequests.map { _ in () }.eraseToAnyPublisher(),
            DockerModel.shared.objectWillChange.map { _ in () }.eraseToAnyPublisher(),
            // What the worktree frees, as the census reads it.
            DiskCensus.shared.$readings.map { _ in () }.eraseToAnyPublisher(),
        ]
        Publishers.MergeMany(changes)
            .debounce(for: .milliseconds(300), scheduler: DispatchQueue.main)
            .sink { [weak self] in
                guard let self, self.rightPane.mode == .finish, self.diffItem?.isCollapsed == false else { return }
                self.finishTaskModel.refresh()
            }
            .store(in: &cancellables)
    }

    /// What is known of the worktree at `path`, from the models the window
    /// already has; nil once it is no longer listed.
    package func finishTaskFacts(_ path: URL) -> FinishTask.Facts? {
        guard let worktree = worktrees.worktrees.first(where: { $0.path.standardizedFileURL == path.standardizedFileURL }) else { return nil }
        let status = worktrees.statuses[worktree.path]
        let open = tabs(in: worktree)
        let pr = worktree.branch.flatMap { worktrees.pullRequests[$0] }
        let merged: String? = worktree.branch.flatMap { worktrees.merged[$0] }.map { reason in
            switch reason {
            case .upstreamGone: "deleted on the remote"
            case .mergedInto(let base): "merged into \(base)"
            case .pullRequestMerged(let number): "pull request #\(number) merged"
            }
        }
        let projects = DockerModel.shared.projects(in: worktree.path).filter { !$0.containers.isEmpty }
        // The worktree's size from the census while the pane shows it (one
        // walk, shared; read again only once its reading is a minute old).
        var frees: String?
        if !worktree.isMain {
            let checkout = DiskCensus.standard(worktree.path.path)
            DiskCensus.shared.unwant(finishTaskModel)
            DiskCensus.shared.want(checkout, as: .checkout(top: checkout), owner: finishTaskModel)
            frees = DiskCensus.shared.reading(of: checkout)?.report?.removalLine
        }
        var facts = FinishTask.Facts(
            name: worktree.displayName, path: worktree.path.path, branch: worktree.branch, isMain: worktree.isMain, base: status?.base,
            ahead: status?.ahead, files: status?.files ?? 0, insertions: status?.insertions ?? 0, deletions: status?.deletions ?? 0,
            pullRequest: pr, merged: merged, tabs: open.map(\.title), working: open.filter(\.activity.isWorking).count,
            stack: worktreeStack(worktree), stackUp: projects.contains { $0.running > 0 },
            archive: taskArchiveCommand().map { FinishTask.ArchiveScript(command: $0, state: finishTaskModel.archiveState(worktree.path)) })
        facts.frees = frees
        return facts
    }

    /// A step's button: the verb that already does it, asking as it does.
    package func finishTaskStep(_ step: FinishTask.Step, _ path: URL) {
        guard let worktree = worktrees.worktrees.first(where: { $0.path.standardizedFileURL == path.standardizedFileURL }) else {
            return NSSound.beep()
        }
        switch step {
        case .review: reviewWorktree(worktree)
        case .pullRequest: openWorktreePullRequest(worktree)
        case .stack: takeWorktreeStackDown(worktree)
        case .archive: runFinishArchive(worktree)
        case .tabs: closeTabs(tabs(in: worktree))
        case .worktree: removeWorktree(worktree)
        }
    }

    /// A step's second button: the archive command skipped, or gone on from.
    package func finishTaskSecondary(_ step: FinishTask.Step, _ path: URL) {
        guard step == .archive else { return }
        let state = finishTaskModel.archiveState(path)
        finishTaskModel.setArchiveState(state.failed ? .wentOn : .skipped, for: path)
    }

    /// The archive command typed in a new tab of the worktree; its end,
    /// heard from the shell, is the step's.
    private func runFinishArchive(_ worktree: Worktree) {
        guard let command = taskArchiveCommand() else { return NSSound.beep() }
        let path = worktree.path
        guard finishTaskModel.archiveState(path) != .running else { return }
        finishTaskModel.setArchiveState(.running, for: path)
        Task { @MainActor [weak self] in
            guard let self else { return }
            let state = await self.runTaskArchive(command, in: path, name: worktree.displayName)
            // Skipped while it ran: the person's word stands.
            guard self.finishTaskModel.archiveState(path) == .running else { return }
            self.finishTaskModel.setArchiveState(state, for: path)
        }
    }

    /// Compose Down for `worktree`'s projects that are up, asked first as
    /// Compose Down asks.
    private func takeWorktreeStackDown(_ worktree: Worktree) {
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        let stack = DockerModel.shared.projects(in: worktree.path).filter { $0.running > 0 }
        guard !stack.isEmpty else { return NSSound.beep() }
        let endpoint = DockerModel.shared.endpoint
        confirmDocker(
            stack.count == 1 ? "Take “\(stack[0].name)” down?" : "Take \(stack.count) projects down?",
            "docker compose down stops and removes their containers and networks, in a terminal tab. Their volumes stay.", "Down", destroys: true
        ) { [weak self] in
            for project in stack {
                self?.runDockerCommand(
                    DockerCommands.compose(project, "down", endpoint: endpoint), in: project.workingDir.map { URL(fileURLWithPath: $0) })
            }
        }
    }
}
