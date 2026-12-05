import AppKit
import Overterm

/// A repository's run and archive commands and its port blocks (#61,
/// ACT-N1), kept with its New Task setup in Overterm's folder (D-7 (a)).
/// Each command is the person's own line, typed in a tab of the checkout
/// they can see — never a hidden shell, never an agent's tool.
extension TerminalWindowController {
    /// The window's repository's setup; nil outside a repository.
    package func taskSetupHere() -> TaskSetup? {
        worktrees.main.map { TaskSetupStore.setup(for: $0.path) }
    }

    /// The repository's run command for a checkout of it at `path`; nil
    /// when it has none, or `path` is no checkout of it.
    package func taskRunCommand(in path: URL) -> String? {
        guard Worktree.containing(path.path, in: worktrees.worktrees) != nil,
            let command = taskSetupHere()?.run.trimmingCharacters(in: .whitespaces), !command.isEmpty
        else { return nil }
        return command
    }

    /// The repository's archive command; nil when it has none.
    package func taskArchiveCommand() -> String? {
        guard let command = taskSetupHere()?.archive.trimmingCharacters(in: .whitespaces), !command.isEmpty else { return nil }
        return command
    }

    /// Run: the command typed in a new tab of the checkout, Return pressed —
    /// its port block's variables in that tab's environment.
    package func runTaskRunCommand(in path: URL) {
        guard let command = taskRunCommand(in: path) else { return NSSound.beep() }
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        newTab(in: path, running: command)
    }

    /// The checkout a tab works in, the main one included.
    private func checkout(of tab: Tab) -> Worktree? {
        let folder = tab.askableAgent?.pane.workingDirectory ?? tab.workingDirectory ?? tab.agentDirectory
        return folder.flatMap { Worktree.containing($0, in: worktrees.worktrees) }
    }

    /// The tab menu's Run “…”, for a tab in a checkout of a repository with
    /// a run command.
    package func taskRunMenuItem(for tab: Tab) -> NSMenuItem? {
        guard let worktree = checkout(of: tab), let command = taskRunCommand(in: worktree.path) else { return nil }
        return ClosureMenuItem(TaskScripts.runTitle(command)) { [weak self] in self?.runTaskRunCommand(in: worktree.path) }
    }

    /// ⌘K's row: the run command in the selected tab's checkout.
    package func taskRunPaletteItems() -> [PaletteItem] {
        guard let tab = store.selected, let worktree = checkout(of: tab), let command = taskRunCommand(in: worktree.path) else { return [] }
        return [
            PaletteItem(
                id: "a.taskRun", group: .action, title: TaskScripts.runTitle(command),
                subtitle: "The repository's run command, in a new tab in \(worktree.displayName)", symbol: "play", command: nil
            ) { [weak self] _, _ in self?.runTaskRunCommand(in: worktree.path) }
        ]
    }

    /// The archive command typed in a new tab of `path`, and its end as the
    /// shell reports it: `.finished` with its exit code, or `.stopped` when
    /// its tab closed first. The tab stays, its output in it.
    package func runTaskArchive(_ command: String, in path: URL, name: String) async -> FinishTask.ArchiveState {
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        guard let tab = newTab(in: path, environment: [:], kubePin: nil, running: command) else { return .stopped }
        tab.customTitle = TaskScripts.archiveTabTitle(name)
        let pane = tab.terminal
        var ended: Int??
        taskScripts.watch(pane) { ended = .some($0) }
        while ended == nil {
            if self.tab(containing: pane) == nil {
                taskScripts.forget(pane)
                return .stopped
            }
            try? await Task.sleep(nanoseconds: 250_000_000)
        }
        return .finished(exit: ended ?? nil)
    }

    /// A port block for a new checkout, where the repository turned them on.
    @discardableResult
    package func reserveTaskPorts(for path: URL, repo: URL, name: String, ports: TaskPorts) -> TaskPortBlock? {
        guard ports.enabled else { return nil }
        let busy = TaskPortAllocation.listening()
        return TaskPortReservations.shared.reserve(worktree: path, repo: repo, name: name, ports: ports, isBusy: { busy.contains($0) })
    }
}
