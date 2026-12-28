import AppKit
import Combine
import Overterm

/// Try with… (ERA-N9): one task given to two or three agents — New Task
/// made once a sibling, each on `<branch>-<agent>` from the same base with
/// the same text, its agent started as every New Task's is (`agentCommand`:
/// Terraform's and the kill guard's denials), the tabs one island — then
/// the comparison in the right slot. Each sibling is a task record of its
/// own, marked with the comparison it is one of. Keep This One removes
/// nothing: the others' tabs and worktrees go through Close Tabs… and
/// Remove Worktree…, each asking as it always has, their branches kept.
extension TerminalWindowController {
    package struct ComparisonProblem: LocalizedError {
        package var message: String
        package var errorDescription: String? { message }
    }

    /// The siblings made, checked first — every branch new, every folder
    /// free, the base there — so a refusal leaves nothing behind. Returns
    /// the comparison's id. `startAgents: false` opens the agents' tabs
    /// without typing their commands (the scenarios). `isolation`: New
    /// Task's, each sibling's agent sandboxed as its own launch takes it.
    @discardableResult
    package func createComparison(
        repo: URL, branch: String, base: String, agents: [Agent], kubeContext: String? = nil, kubeOrigin: [URL?]? = nil, task: String = "", setup: TaskSetup = TaskSetup(),
        startAgents: Bool = true, isolation: AgentIsolation = .none,
        containerNetwork: AgentContainerNetwork? = nil, startedBy: TaskRecord.StartedByAgent? = nil
    ) async throws -> String {
        if let problem = AgentComparison.problem(agents) { throw ComparisonProblem(message: problem) }
        let siblings = AgentComparison.branches(branch, agents: agents)
        for sibling in siblings {
            guard (try? await Git.run(["check-ref-format", "--branch", sibling.branch], in: repo)) != nil else {
                throw TaskCreator.Failure.invalidBranch(sibling.branch)
            }
            if (try? await Git.run(["rev-parse", "--verify", "--quiet", "refs/heads/\(sibling.branch)"], in: repo)) != nil {
                throw ComparisonProblem(message: "A branch \(sibling.branch) already exists: Try with… makes new branches. Pick another name.")
            }
            let path = TaskCreator.worktreePath(repo: repo, branch: sibling.branch, location: Settings.shared.worktreeLocation)
            if FileManager.default.fileExists(atPath: path.path) { throw TaskCreator.Failure.pathExists(path) }
        }
        guard await TaskFields.resolves(base, in: repo) else { throw TaskCreator.Failure.unknownBase(base) }
        let id = UUID().uuidString
        var tabs: [Tab] = []
        var made: [String] = []
        for sibling in siblings {
            do {
                let tab = try await createTask(
                    repo: repo, branch: sibling.branch, base: base, agent: sibling.agent, kubeContext: kubeContext, kubeOrigin: kubeOrigin, task: task, setup: setup,
                    comparison: id, startAgent: startAgents, isolation: isolation, containerNetwork: containerNetwork,
                    startedBy: startedBy)
                if let tab { tabs.append(tab) }
                made.append(sibling.branch)
            } catch {
                guard !made.isEmpty else { throw error }
                // What was made stays, said: removing it is the person's, asked.
                if !tabs.isEmpty { groupComparison(tabs, name: branch) }
                throw ComparisonProblem(
                    message: "\(made.joined(separator: ", ")) \(made.count == 1 ? "was" : "were") made; \(sibling.branch) wasn’t: \(error.localizedDescription)")
            }
        }
        groupComparison(tabs, name: branch)
        showAgentComparison(id)
        return id
    }

    /// The siblings' tabs as one island named after the branch typed —
    /// asked for by Try with…, as a layout's are.
    private func groupComparison(_ tabs: [Tab], name: String) {
        guard !tabs.isEmpty else { return }
        store.removeFromGroup(tabs)
        store.addToNewGroup(tabs, name: name)
        if let first = tabs.first { store.select(first) }
    }

    /// The tab menu's Compare Agents, for a tab in one of a comparison's worktrees.
    package func agentComparisonMenuItem(for tab: Tab) -> NSMenuItem? {
        guard let id = agentComparison(of: tab) else { return nil }
        return ClosureMenuItem(AgentComparison.commandTitle) { [weak self] in self?.showAgentComparison(id) }
    }

    /// The comparison a tab's worktree is a sibling of.
    package func agentComparison(of tab: Tab) -> String? {
        guard let directory = tab.agentDirectory ?? tab.workingDirectory else { return nil }
        return TaskRecords.shared.record(containing: directory)?.comparison
    }

    /// The comparison in the right slot.
    package func showAgentComparison(_ id: String) {
        wireAgentComparison()
        worktrees.readStatuses()
        agentComparison.open(id)
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.agentsOpened = true
        rightPane.mode = .agents
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// The tabs as the board reads them.
    package func taskTabFacts() -> [TaskBoard.TabFacts] {
        // Every window's tabs: a task's agent may be in another (TERM-G3).
        WindowList.tabs(first: self).compactMap { tab in
            (tab.agentDirectory ?? tab.workingDirectory).map {
                TaskBoard.TabFacts(id: tab.id, directory: $0, mark: tab.activity.mark, working: tab.activity.isWorking)
            }
        }
    }

    private func wireAgentComparison() {
        guard !agentComparisonWired else { return }
        agentComparisonWired = true
        let model = agentComparison
        model.read = { [weak self] id, counts, costs in
            guard let self else { return [] }
            var uncommitted: [String: Int] = [:]
            for (url, status) in self.worktrees.statuses { uncommitted[TaskRecord.key(url)] = status.files }
            return AgentComparison.entries(
                comparison: id, records: TaskRecords.shared.records, tabs: self.taskTabFacts(), counts: counts, costs: costs, uncommitted: uncommitted)
        }
        model.readCounts = { [weak self] entries in await self?.comparisonCounts(entries) ?? [:] }
        model.readCosts = { [weak self] entries in
            var costs: [String: SessionNote.Cost] = [:]
            for entry in entries {
                if let cost = await self?.sessionCost(directory: entry.worktree, agent: entry.agent, session: entry.session) { costs[entry.worktree] = cost }
            }
            return costs
        }
        model.perform = { [weak self] action, entry in self?.comparisonAction(action, entry) }
        model.compare = { [weak self] a, b in
            guard let self, let repo = self.worktrees.main?.path else { return NSSound.beep() }
            self.openReview(AgentComparison.compareSource(a, b), in: repo)
        }
        // Read again as what it says changes, only while it shows.
        let changes: [AnyPublisher<Void, Never>] = [
            store.$tabs.map { _ in () }.eraseToAnyPublisher(),
            worktrees.$worktrees.map { _ in () }.eraseToAnyPublisher(),
            worktrees.$statuses.map { _ in () }.eraseToAnyPublisher(),
            TaskRecords.shared.$records.map { _ in () }.eraseToAnyPublisher(),
        ]
        Publishers.MergeMany(changes)
            .debounce(for: .milliseconds(300), scheduler: DispatchQueue.main)
            .sink { [weak self] in
                guard let self, self.rightPane.mode == .agents, self.diffItem?.isCollapsed == false else { return }
                self.agentComparison.refresh()
            }
            .store(in: &cancellables)
    }

    /// Each sibling's changes since its base, as the changes pane counts
    /// them: the one the pane follows from its own list, the others read.
    package func comparisonCounts(_ entries: [AgentComparison.Entry]) async -> [String: AgentComparison.Count] {
        var counts: [String: AgentComparison.Count] = [:]
        for entry in entries {
            if let root = diff.root, TaskRecord.key(root) == entry.worktree, diff.comparison?.mergeBase != nil {
                counts[entry.worktree] = AgentComparison.Count(diff.branchFiles)
                continue
            }
            guard !entry.base.isEmpty, FileManager.default.fileExists(atPath: entry.worktree) else { continue }
            if let files = await DiffModel.branchFiles(in: URL(fileURLWithPath: entry.worktree), base: entry.base) {
                counts[entry.worktree] = AgentComparison.Count(files)
            }
        }
        return counts
    }

    private func comparisonWorktree(_ entry: AgentComparison.Entry) -> Worktree? {
        worktrees.worktrees.first { TaskRecord.key($0.path) == entry.worktree }
    }

    /// A card's button: the verb that already does it, asking as it does.
    package func comparisonAction(_ action: AgentComparisonModel.Action, _ entry: AgentComparison.Entry) {
        switch action {
        case .goToTab:
            guard let tab = store.tabs.first(where: { $0.id == entry.tab }) else { return NSSound.beep() }
            store.reveal(tab)
        case .review:
            reviewComparisonEntry(entry)
        case .keep:
            askKeepComparisonEntry(entry)
        case .closeTabs:
            guard let worktree = comparisonWorktree(entry) else { return NSSound.beep() }
            closeTabs(tabs(in: worktree))
        case .remove:
            guard let worktree = comparisonWorktree(entry) else { return NSSound.beep() }
            removeWorktree(worktree)
        }
    }

    /// Its whole change since the base, committed or not, in a review tab.
    private func reviewComparisonEntry(_ entry: AgentComparison.Entry) {
        let root = URL(fileURLWithPath: entry.worktree)
        Task { @MainActor [weak self] in
            let base = entry.base.isEmpty ? "HEAD" : entry.base
            let found = (try? await Git.run(["merge-base", "HEAD", base], in: root))?.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let self, let mergeBase = found, !mergeBase.isEmpty else { return NSSound.beep() }
            self.openReview(.branch(mergeBase: mergeBase, base: base, branch: entry.branch), in: root)
        }
    }

    /// Keep This One…: asked, then marked; nothing removed.
    private func askKeepComparisonEntry(_ entry: AgentComparison.Entry) {
        guard let window else { return }
        let question = AgentComparison.keepQuestion(entry, among: agentComparison.entries)
        let alert = NSAlert()
        alert.messageText = question.title
        alert.informativeText = question.detail
        alert.addButton(withTitle: "Keep This One")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            TaskRecords.shared.keep(entry.worktree)
            self?.worktrees.readStatuses(force: true)
            self?.agentComparison.refresh()
        }
    }
}
