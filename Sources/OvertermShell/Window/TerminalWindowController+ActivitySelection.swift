import AppKit

/// Stop, Force Quit and Suspend over several selected rows (docs/design/
/// activity/analysis.md, 6.10, The sheet): every row read again from a
/// fresh census and asked of the policy (`ActivitySelection`) as the sheet
/// opens; one `WriteConfirmation` listing what goes and what is left alone
/// with why; at the button each read again and asked again — only those
/// the sheet listed and the policy still allows are sent, each by its
/// identity through `ProcessSignals`.
extension TerminalWindowController {
    package func activityActOnSelection(_ verb: ActivitySelectionVerb, _ rows: [ActivityProcessRow]) {
        guard !rows.isEmpty else { return }
        let targets = rows.map { ActivitySignalTarget($0.identity, path: $0.path) }
        var names: [ActivityProcessID: String] = [:]
        for row in rows { names[row.identity] = row.name }
        Task { @MainActor [weak self] in
            guard let self else { return }
            guard let checked = await self.activitySelectionChecked(verb, targets) else {
                return self.tell("Nothing asked", "The processes couldn't be read again: nothing was sent.")
            }
            self.askSelection(verb, checked, names: names)
        }
    }

    /// `targets` read from a fresh census and asked of the policy for
    /// `verb`. Nil when there is no census.
    package func activitySelectionChecked(_ verb: ActivitySelectionVerb, _ targets: [ActivitySignalTarget]) async -> LeftBehindStop.Checked? {
        await activityRead { snapshot, owners, known in
            ActivitySelection.check(verb, targets, in: snapshot, owners: owners, known: known)
        }
    }

    private func askSelection(_ verb: ActivitySelectionVerb, _ checked: LeftBehindStop.Checked, names: [ActivityProcessID: String]) {
        guard let window else { return }
        var names = names
        for refused in checked.refused where names[refused.target.identity] == nil { names[refused.target.identity] = refused.name }
        guard let question = ActivitySelection.question(verb, checked, names: names) else {
            let lines = checked.refused.prefix(20).map { DockerMCP.displayed($0.line) }
            return tell("None of them can be sent that together", lines.joined(separator: "\n"))
        }
        var sheet = WriteConfirmation(title: question.title, detail: question.detail, button: question.button, critical: question.critical)
        sheet.typedName = question.typedCount.map(String.init)
        sheet.present(on: window) { [weak self] typed in
            guard let self else { return }
            if let count = question.typedCount, typed != String(count) {
                return self.tell("Not sent", "The count typed wasn't \(count): nothing was sent.")
            }
            self.selectionAtButton(verb, asked: checked, names: names)
        }
    }

    /// The button: each read again and asked again; then the signal to
    /// each still allowed, off the main thread.
    private func selectionAtButton(_ verb: ActivitySelectionVerb, asked: LeftBehindStop.Checked, names: [ActivityProcessID: String]) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            guard let now = await self.activitySelectionChecked(verb, asked.send) else {
                return self.tell("Not sent", "The processes couldn't be read again: nothing was sent.")
            }
            let checked = ActivitySelection.atButton(asked: asked, now: now)
            self.sendSelection(verb, checked, names: names)
        }
    }

    private func sendSelection(_ verb: ActivitySelectionVerb, _ checked: LeftBehindStop.Checked, names: [ActivityProcessID: String]) {
        let targets = checked.send
        let refused = checked.refused
        let signal = verb.signal
        DispatchQueue.global(qos: .userInitiated).async { @Sendable in
            let signals = ProcessSignals()
            let answers: [(target: ActivitySignalTarget, answer: ActivitySignalAnswer)]
            if verb == .suspend {
                // Each alone, as `ActivityHeld.stopTree` stops a root.
                answers = targets.flatMap { ActivityHeld.stopTree([$0], signals: signals) }
            } else {
                answers = targets.map { (target: $0, answer: signals.send(signal, to: $0, alone: false)) }
            }
            Task { @MainActor [weak self] in
                guard let self else { return }
                let sent = answers.filter { if case .sent = $0.answer { true } else { false } }.map(\.target)
                let page = self.activityPage
                for target in sent {
                    if verb != .suspend { page.noteSent(target.identity, "SIG\(signal.rawValue)") }
                    switch verb {
                    case .stop: page.noteStopped(target.identity)
                    case .suspend:
                        let name = names[target.identity] ?? "a process"
                        ActivityHeld.shared.suspended(root: target, name: name, members: [target], names: [target.identity: name])
                    case .forceQuit: break
                    }
                }
                let total = answers.count + refused.count
                let done = verb == .stop ? "Stopped" : verb == .forceQuit ? "Force quit" : "Suspended"
                let said = sent.count == total ? "\(done) \(total == 1 ? "1 process" : "\(total) processes")" : "\(done) \(sent.count) of \(total)"
                page.freeing = said
                page.refreshVerbs()
                Task { @MainActor [weak page] in
                    try? await Task.sleep(for: Self.freeSaid)
                    if page?.freeing == said { page?.freeing = nil }
                }
                let unsent = answers.filter { if case .sent = $0.answer { false } else { true } }
                guard !unsent.isEmpty || !refused.isEmpty else { return }
                let lines =
                    refused.prefix(20).map { "Not sent — " + DockerMCP.displayed($0.line) }
                    + unsent.map { "pid \($0.target.identity.pid): \(ActivityPortFree.answer($0.answer, pid: $0.target.identity.pid) ?? "not sent")" }
                self.tell("\(done) \(sent.count) of \(total)", lines.joined(separator: "\n"))
            }
        }
    }
}
