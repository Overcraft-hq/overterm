import AppKit

/// The spend budgets, watched (ERA-N5): while a budget is set, every two
/// minutes the agents' logs of the last week are read backwards
/// (`UsageTailScanner`, its own; `ClaudeUsageSource`/`CodexUsageSource`)
/// and priced — nobody is asked over the network. A cap passed is said
/// once (a day, or a session): a notification, its tabs marked, and — only
/// where Settings ▸ General ▸ Usage offers it — a question in the window
/// whether to stop the task's agent, whose Stop Agent… is Activity's own
/// and asks again before anything is sent. Nothing is ever stopped
/// silently. App-wide: one watch, whatever the windows.
@MainActor
package final class UsageBudgetWatch {
    package static let shared = UsageBudgetWatch()

    package static let interval: TimeInterval = 120
    private var timer: Timer?
    private var reading = false
    private let scanner = UsageTailScanner()
    /// What was said, memory only: a cap passed again tomorrow, or by
    /// another session, is said again.
    package private(set) var sent: Set<String> = []
    /// The breaches said this run, newest last: what a scenario reads.
    package private(set) var said: [UsageBudget.Breach] = []

    /// Where a breach's notification goes.
    package static var post: (UsageBudget.Breach) -> Void = { breach in
        AttentionNotifier.notifyUsage(title: breach.title, body: breach.body, identifier: "budget-" + breach.key)
    }

    /// The question "stop it?" — a scenario's recorder in place of the sheet.
    package static var askStop: ((TerminalWindowController, Tab, PaneAgent, UsageBudget.Breach) -> Void)? = nil

    package func start() {
        guard timer == nil else { return }
        timer = Timer.scheduledTimer(withTimeInterval: Self.interval, repeats: true) { _ in
            MainActor.assumeIsolated { UsageBudgetWatch.shared.check() }
        }
        check()
    }

    /// Reads and says what is past a cap; nothing while no budget is set.
    package func check(now: Date = Date(), then: (@MainActor () -> Void)? = nil) {
        let budget = UsageBudget.current
        guard budget.isSet, !reading else {
            then?()
            return
        }
        reading = true
        let scanner = scanner
        let since = now.addingTimeInterval(-UsageBudget.taskWindow)
        Task { @MainActor [weak self] in
            let breakdown = await withCheckedContinuation { (continuation: CheckedContinuation<UsageBreakdown, Never>) in
                DispatchQueue.global(qos: .utility).async {
                    continuation.resume(
                        returning: ClaudeUsageSource.breakdown(since: since, scanner: scanner) + CodexUsageSource.breakdown(since: since, scanner: scanner))
                }
            }
            guard let self else { return }
            self.reading = false
            self.take(budget.breaches(breakdown, sent: self.sent, now: now))
            then?()
        }
    }

    /// Each breach once: its notification, its tabs marked, the question.
    package func take(_ breaches: [UsageBudget.Breach]) {
        for breach in breaches {
            sent.insert(breach.key)
            said.append(breach)
            Self.post(breach)
            for (controller, tab) in Self.tabs(for: breach) { controller.budgetPassed(breach, on: tab) }
        }
    }

    /// The tabs a breach is about, in every window: those with an agent.
    package static func tabs(for breach: UsageBudget.Breach) -> [(TerminalWindowController, Tab)] {
        var found: [(TerminalWindowController, Tab)] = []
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            for tab in controller.store.tabs {
                let agents = Set([tab.agent].compactMap { $0 } + tab.paneResumes.values.map(\.agent))
                guard !agents.isEmpty || tab.agentDirectory != nil else { continue }
                let sessions = tab.paneResumes.values.compactMap(\.session)
                let folder = tab.agentDirectory ?? tab.workingDirectory
                let agent = agents.first { agent in
                    if case .task(let provider, _, _) = breach.kind { return agent.rawValue == provider.rawValue }
                    return true
                }
                if UsageBudget.concerns(breach, folder: folder, agent: agent ?? tab.agent, sessions: sessions) {
                    found.append((controller, tab))
                }
            }
        }
        return found
    }
}

extension TerminalWindowController {
    /// A budget passed by `tab`'s agent: the tab marked with what it says
    /// and, for a task's, the stop question where Settings offers it.
    package func budgetPassed(_ breach: UsageBudget.Breach, on tab: Tab) {
        if tab.activity.budgetPassed(breach.title) { noteMarkRaised(on: tab) }
        guard case .task = breach.kind, Settings.shared.usageBudgetStop else { return }
        let request = [(id: tab.id, tags: tab.terminals.map(\.processTag))]
        Task { @MainActor [weak self, weak tab] in
            let agents = await withCheckedContinuation { (continuation: CheckedContinuation<[UUID: PaneAgent], Never>) in
                DispatchQueue.global(qos: .userInitiated).async {
                    continuation.resume(returning: PaneAgent.lookup(request, folders: false))
                }
            }
            guard let self, let tab, let agent = agents[tab.id] else { return }
            self.askToStop(agent, on: tab, breach)
        }
    }

    /// "Stop it?": Stop Agent… goes to Activity's own question, read
    /// again there; Keep Going sends nothing.
    private func askToStop(_ agent: PaneAgent, on tab: Tab, _ breach: UsageBudget.Breach) {
        if let record = UsageBudgetWatch.askStop { return record(self, tab, agent, breach) }
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = UsageBudgetQuestion.title(tab: tab.title, agent: agent.kind)
        alert.informativeText = UsageBudgetQuestion.detail(breach)
        alert.addButton(withTitle: "Stop Agent…")
        alert.addButton(withTitle: "Keep Going")
        let identity = agent.identity
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated { self?.activityStop(identity) }
        }
    }
}

/// The stop question's words (ERA-N5). Pure.
package enum UsageBudgetQuestion {
    package static func title(tab: String, agent: Agent) -> String {
        "Stop \(agent.productName) in “\(tab)”?"
    }

    package static func detail(_ breach: UsageBudget.Breach) -> String {
        "\(breach.title). \(breach.body) Stop Agent… asks once more before anything is sent; Keep Going leaves it running."
    }
}
