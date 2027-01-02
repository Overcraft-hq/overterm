import AppKit

/// New Task's text (GIT-G11, P05): typed into the task's agent once it is
/// up, then Return — so the task is said once, in the sheet.
extension TerminalWindowController {
    /// How a text's sending ended.
    package enum TaskTextOutcome: Equatable {
        case sent
        /// The agent never came up, the tab went, or it stood at a
        /// Terraform ask: nothing typed, the text offered to copy.
        case notSent(String)
        /// The agent asked something just as the text was typed: Return,
        /// which would answer it, wasn't pressed.
        case typedOnly
    }

    /// Types `text` into `tab`'s agent once it is up (`agentIsUp`), as a
    /// paste, and Return on its own — a paste's last newline is literal,
    /// never a Return. Not while the agent asks something, and not into a
    /// tab at a Terraform ask (3.3): the text would land in the agent's
    /// prompt.
    @discardableResult
    package func sendTaskText(
        _ text: String, to tab: Tab, branch: String, timeout: TimeInterval = TaskPromptWait.timeout, now: () -> Date = Date.init
    ) async -> TaskTextOutcome {
        let pane = tab.terminal
        if let why = await agentIsUp(in: tab, pane: pane, timeout: timeout, now: now) { return taskTextNotSent(text, branch: branch, why: why) }
        pane.insertText(text)
        // The paste settles before Return: an agent reading a paste
        // takes a Return in the same burst as part of it.
        try? await Task.sleep(for: .milliseconds(300))
        guard pane.visibleText.map({ TaskPromptWait.asks($0, typed: text) }) != true, !terraformAsking(tab) else {
            return taskTextNotSent(text, branch: branch, why: "Its agent asked something just as the task was typed.", typed: true)
        }
        pane.pressReturn()
        return .sent
    }

    /// Ask Agent's prompt for a tab it just opened: typed once its agent is
    /// up, not sent. At once, it would go to the shell, which isn't started
    /// yet, and be cleared from it before the agent's line (`FirstLine`).
    @discardableResult
    package func typeOnceUp(_ prompt: AgentText, intoAgent tab: Tab, timeout: TimeInterval = TaskPromptWait.timeout) async -> TaskTextOutcome {
        // The pane waited on is the one typed into: a split made meanwhile,
        // its own agent focused, isn't where the question goes.
        let pane = tab.terminal
        var why = await agentIsUp(in: tab, pane: pane, timeout: timeout, now: Date.init)
        // Somewhere else by now: typed there without a switch.
        if why == nil, !type(prompt, intoAgent: tab, staying: store.selected !== tab, into: pane) { why = "Its pane takes no typing now." }
        guard let why else { return .sent }
        return textNotSent(prompt.text, title: "The question wasn't typed into \(tab.title)", copy: "Copy the Question", why: why)
    }

    /// Waits for `tab`'s agent (`TaskPromptWait`): the census says it is
    /// `pane`'s foreground process, its screen stops changing. Nil once
    /// words may be typed into it; else why not.
    private func agentIsUp(in tab: Tab, pane: TerminalView, timeout: TimeInterval, now: () -> Date) async -> String? {
        var wait = TaskPromptWait(started: now(), timeout: timeout)
        while true {
            guard store.tabs.contains(where: { $0 === tab }), tab.terminals.contains(where: { $0 === pane }) else {
                return "Its tab was closed before its agent started."
            }
            let (running, readsKeys): (Bool, Bool)
            if let login = SurfaceProcesses.shared.loginPID(of: pane) {
                let (tag, terminal) = (pane.processTag, pane.terminalName)
                (running, readsKeys) = await withCheckedContinuation { continuation in
                    DispatchQueue.global(qos: .utility).async {
                        let running = Self.foregroundAgent(login: login, tag: tag, inspector: ProcessInspector()) != nil
                        let mode = running ? terminal.flatMap(TerminalView.mode) : nil
                        continuation.resume(returning: (running, mode == .keys || mode == .editing))
                    }
                }
            } else {
                (running, readsKeys) = (false, false)
            }
            switch wait.step(now: now(), agentRunning: running, readsKeys: readsKeys, screen: pane.visibleText) {
            case .wait: try? await Task.sleep(for: .seconds(TaskPromptWait.interval))
            case .giveUp: return "Its agent didn't start within \(Int(timeout)) seconds."
            case .deliver: return terraformAsking(tab) ? "Its agent is asking about a Terraform write." : nil
            }
        }
    }

    /// Said once, the text offered to copy: it isn't lost.
    private func taskTextNotSent(_ text: String, branch: String, why: String, typed: Bool = false) -> TaskTextOutcome {
        textNotSent(text, title: "The task for \(branch) wasn't sent", copy: "Copy the Task", why: why, typed: typed)
    }

    private func textNotSent(_ text: String, title: String, copy: String, why: String, typed: Bool = false) -> TaskTextOutcome {
        let outcome = typed ? TaskTextOutcome.typedOnly : .notSent(why)
        if let taskTextRecorder { taskTextRecorder(outcome); return outcome }
        guard let window else { return outcome }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = why + (typed ? " Return wasn't pressed: look in its tab." : " Nothing was typed into the tab.")
        alert.addButton(withTitle: copy)
        alert.addButton(withTitle: "OK")
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        }
        return outcome
    }
}

/// A setup command that isn't one line: refused before the worktree is made.
package struct TaskSetupProblem: LocalizedError {
    package var message: String
    package var errorDescription: String? { message }
}

extension TerminalWindowController {
    /// What New Task's setup didn't copy, and why — said once; the task
    /// goes on without it.
    package func tellTaskSetupSkipped(_ report: TaskSetupCopy.Report, branch: String) {
        if let taskSetupRecorder { return taskSetupRecorder(report) }
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = report.skipped.count == 1 ? "One file wasn't copied into \(branch)" : "\(report.skipped.count) files weren't copied into \(branch)"
        alert.informativeText = report.skipped.map { "\($0.path): \($0.why)." }.joined(separator: "\n")
        alert.addButton(withTitle: "OK")
        alert.beginSheetModal(for: window)
    }
}
