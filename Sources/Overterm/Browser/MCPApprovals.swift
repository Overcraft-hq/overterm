import AppKit

/// Where an agent's write is asked (D-6 (b), P09 / MCP-U1): every MCP
/// call's confirmation — Docker's, a database's, Kubernetes', Terraform's
/// plan — comes here. It is a request held for the calling pane: on that
/// pane's window as today's sheet when the window is already in front, and
/// in the Inbox as a card with the pane's tab marked and a notification
/// otherwise — the app never brings itself forward. Unanswered for
/// `timeout`, the call ends in an error the agent reads; nothing is done.
@MainActor
package final class MCPApprovals: ObservableObject {
    package static let shared = MCPApprovals()

    /// How long a request waits for an answer (D-6: ten minutes).
    package static var timeout: Duration = .seconds(600)

    /// What the agent reads when nobody answered in time.
    package static var timedOutMessage: String {
        "Nobody answered in Overterm within \(minutes(timeout)): nothing was done. Ask again if it is still needed."
    }

    /// How long a request waits, in words ("10 minutes").
    package static var timeoutWords: String { minutes(timeout) }

    package struct Request: Identifiable, Equatable {
        package let id: UUID
        /// The calling pane's tag (`TerminalView.processTag`), nil when the
        /// call came from no pane.
        package let pane: String?
        package let confirmation: WriteConfirmation
        package let asked: Date
        /// An agent's question (`ask_user`, ERA-N8) rather than a write:
        /// its choices, each a button; the answer is the choice pressed.
        package var question: AgentQuestion? = nil
        /// Work an agent hands back (`request_action`, MCP-N3): the card's
        /// words are Overterm's, made from it; Allow opens its page.
        package var handBack: AgentHandBack? = nil
        /// Something an agent offers to show (`ui_open_file`,
        /// `ui_open_review`, MCP-G13): never a sheet — a sheet would take
        /// the keyboard —, only the card and the tab's mark; Open shows it.
        package var show: AgentShow? = nil
        /// A task an agent proposes (`task_start`): Allow opens New Task
        /// filled in, and starts nothing.
        package var proposesTask = false

        package static func == (a: Request, b: Request) -> Bool { a.id == b.id }

        /// What the card and the tab's mark say it is about.
        package var summary: String { confirmation.title }
    }

    /// The requests not answered yet, oldest first.
    @Published package private(set) var pending: [Request] = []

    private var continuations: [UUID: CheckedContinuation<Outcome, Never>] = [:]
    /// The sheet a request is shown in, while it is.
    private var sheets: [UUID: (window: NSWindow, alert: NSWindow)] = [:]
    /// A scenario's or a test's: whether a pane's window counts as in front.
    package var inFront: ((NSWindow) -> Bool)?

    package enum Outcome: Equatable {
        /// What was typed ("" when no name was asked).
        case allowed(String)
        case declined
        case timedOut
        /// The pane's tab was closed: refused, never shown.
        case closed
    }

    /// What the agent reads when its tab was closed.
    package static let closedMessage = "Its tab was closed in Overterm: nothing was done, and nothing it asks is shown any more."

    /// Asks `confirmation` for `pane`'s call; what was typed, nil when
    /// declined. Throws `BrowserMCP.ToolError` when nobody answered in time.
    package func ask(_ confirmation: WriteConfirmation, pane: String? = MCPAsker.pane) async throws -> String? {
        switch await request(confirmation, pane: pane) {
        case .allowed(let typed): return typed
        case .declined: return nil
        case .timedOut: throw BrowserMCP.ToolError.result(message: Self.timedOutMessage)
        case .closed: throw BrowserMCP.ToolError.result(message: Self.closedMessage)
        }
    }

    /// The request, answered: by the sheet, the card, or the clock.
    package func request(
        _ confirmation: WriteConfirmation, pane: String?, question: AgentQuestion? = nil, handBack: AgentHandBack? = nil, show: AgentShow? = nil,
        proposesTask: Bool = false
    ) async -> Outcome {
        var asked = confirmation
        if asked.asker == nil { asked.asker = await MCPAsker.current() }
        let request = Request(id: UUID(), pane: pane, confirmation: asked, asked: Date(), question: question, handBack: handBack, show: show, proposesTask: proposesTask)
        let timeout = Self.timeout
        MCPCallLog.shared.asked()
        if let pane, MCPAsker.isClosing(pane) {
            MCPCallLog.shared.answered(.closed)
            return .closed
        }
        let outcome = await withCheckedContinuation { continuation in
            continuations[request.id] = continuation
            pending.append(request)
            if let window = MCPAsker.window(forPane: pane), isInFront(window) { showSheet(request.id, on: window) }
            Task { @MainActor [weak self] in
                try? await Task.sleep(for: timeout)
                self?.finish(request.id, .timedOut)
            }
        }
        MCPCallLog.shared.answered(outcome)
        return outcome
    }

    /// An agent's question (`ask_user`, ERA-N8), held as a write is — the
    /// pane's sheet when its window is in front, else the Inbox's card,
    /// the tab marked, a notification —: `.allowed` with the choice
    /// pressed, `.declined` for Not Now, `.timedOut` unanswered.
    package func ask(question: AgentQuestion, pane: String?) async -> Outcome {
        let confirmation = WriteConfirmation(
            title: "Asks you a question", detail: question.question, button: question.choices[0], cancel: AgentQuestion.notNow)
        return await request(confirmation, pane: pane, question: question)
    }

    /// How many hand-backs `pane` has waiting (`AgentHandBack.perPane`).
    package func handBacks(pane: String) -> Int {
        pending.count { $0.pane == pane && $0.handBack != nil }
    }

    /// The offer `pane` has waiting to show something, if any: one a pane.
    package func showing(pane: String) -> Request? {
        pending.first { $0.pane == pane && $0.show != nil }
    }

    /// Whether `pane` has a question waiting: one at a time a pane.
    package func asksQuestion(pane: String) -> Bool {
        pending.contains { $0.pane == pane && $0.question != nil }
    }

    /// The question's sheet: the agent's words under the asker, a button
    /// a choice, then Not Now.
    private static func questionAlert(_ request: Request, _ question: AgentQuestion) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = request.confirmation.title
        alert.alertStyle = .informational
        alert.informativeText = [request.confirmation.asker, AgentQuestion.wordsNote + "\n" + question.question].compactMap { $0 }
            .joined(separator: "\n\n")
        for choice in question.choices { alert.addButton(withTitle: choice) }
        alert.addButton(withTitle: AgentQuestion.notNow)
        return alert
    }

    /// Whether the card's Allow may be pressed: the name typed where the
    /// write asks for one (trimmed, as the callers check it).
    package nonisolated static func accepts(_ typed: String, name: String?) -> Bool {
        guard let name else { return true }
        return typed.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }

    /// The card's Allow (with what was typed) or Don't (nil).
    package func answer(_ id: UUID, typed: String?) {
        finish(id, typed.map(Outcome.allowed) ?? .declined)
    }

    /// The tab of `panes` was closed: what they still ask is refused.
    package func closed(panes: Set<String>) {
        for request in pending where request.pane.map(panes.contains) == true { finish(request.id, .closed) }
    }

    /// The oldest request a pane in `panes` made.
    package func first(forPanes panes: Set<String>) -> Request? {
        pending.first { $0.pane.map(panes.contains) ?? false }
    }

    /// A pane's request as today's sheet, on its window — when its tab is
    /// looked at again, or at once when that window is in front. Once.
    package func showSheet(_ id: UUID, on window: NSWindow) {
        guard sheets[id] == nil, window.attachedSheet == nil, let request = pending.first(where: { $0.id == id }), request.show == nil else { return }
        if let question = request.question {
            let alert = Self.questionAlert(request, question)
            sheets[id] = (window, alert.window)
            alert.beginSheetModal(for: window) { [weak self] response in
                MainActor.assumeIsolated {
                    guard let self, self.sheets.removeValue(forKey: id) != nil else { return }
                    let index = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
                    self.finish(id, question.choices.indices.contains(index) ? .allowed(question.choices[index]) : .declined)
                }
            }
            return
        }
        let (alert, field) = request.confirmation.alert()
        sheets[id] = (window, alert.window)
        alert.beginSheetModal(for: window) { [weak self] response in
            MainActor.assumeIsolated {
                guard let self, self.sheets.removeValue(forKey: id) != nil else { return }
                let index = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
                let choices = request.confirmation.choices
                // The first button, what was typed; a choice after it, its title; Cancel, declined.
                if index == 0 {
                    self.finish(id, .allowed(field?.stringValue ?? ""))
                } else if choices.indices.contains(index - 1) {
                    self.finish(id, .allowed(choices[index - 1]))
                } else {
                    self.finish(id, .declined)
                }
            }
        }
    }

    /// Whether `window` is in front: the app active and the window key.
    package func isInFront(_ window: NSWindow) -> Bool {
        if let inFront { return inFront(window) }
        return NSApp.isActive && window.isKeyWindow
    }

    private func finish(_ id: UUID, _ outcome: Outcome) {
        guard let continuation = continuations.removeValue(forKey: id) else { return }
        pending.removeAll { $0.id == id }
        // Answered elsewhere (the card, the clock): its sheet goes too.
        if let shown = sheets.removeValue(forKey: id) { shown.window.endSheet(shown.alert, returnCode: .cancel) }
        continuation.resume(returning: outcome)
    }

    private static func minutes(_ duration: Duration) -> String {
        let seconds = Int(duration.components.seconds)
        if seconds < 60 { return seconds == 1 ? "a second" : "\(seconds) seconds" }
        let minutes = seconds / 60
        return minutes == 1 ? "a minute" : "\(minutes) minutes"
    }
}
