import Foundation

/// `proc_stop` (ACT-N4, D-19): an agent asks to stop one of its own
/// processes. Off unless `activity.agentWrites` is on (held when edited
/// outside the page). The scope is `ActivityAgentStop`'s — the calling
/// agent's own subtree in its pane, found through the tree — and
/// `ActivitySignalCheck`'s policy on top; every call is asked in the
/// calling pane's window or Inbox (`MCPApprovals`), Cancel the default,
/// the agent and the process named; KILL only after this tool's TERM of
/// the same process in the last two minutes, the pid typed. The process
/// is read again from a fresh census after the answer, then signalled by
/// its audit token (`ProcessSignals`) — never by the pid alone.
///
/// Not yet: the design's naming of the bridge client's own process (the
/// loopback pairing that would refuse a call from a process that isn't
/// under the pane's agent, D-19) — the pane's token and the person's yes
/// stand for it; nor a left-behind server of the agent's earlier run.
extension ActivityMCP {
    /// When this tool last sent a TERM to each process: what lets a KILL
    /// through (`ActivityAgentStop.killWindow`).
    private static var termSent: [ActivityProcessID: Date] = [:]
    /// Set by tests: the person's answer, instead of a sheet — the typed
    /// text, or nil for Cancel.
    package static var stopAnswer: ((WriteConfirmation) -> String?)?
    /// Set by tests: what a send would do, instead of `ProcessSignals`.
    package static var stopSend: (@Sendable (ActivitySignal, ActivitySignalTarget) -> ActivitySignalAnswer)?

    static func stop(_ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard Settings.shared.activityAgentWrites else {
            return BrowserMCP.errorResult(
                "Stopping processes isn't available to agents — Settings ▸ Activity ▸ Agents can ask to change their own processes. Ask the person instead.")
        }
        guard let pid = integer(arguments["pid"]) else { throw BrowserMCP.ToolError(message: "pid: the process's number, as proc_mine names it.") }
        let start = integer(arguments["start"]).flatMap { $0 >= 0 ? UInt64($0) : nil }
        let word = (arguments["signal"] as? String)?.uppercased().replacingOccurrences(of: "SIG", with: "") ?? "TERM"
        guard let signal = ActivityAgentStop.Signal(rawValue: word) else { throw BrowserMCP.ToolError(message: "signal: TERM or KILL.") }
        guard let pane, let scene = await scene?(pane) else {
            return BrowserMCP.errorResult("proc_stop answers for the pane you run in, and this call came from none Overterm knows (a pane closed since).")
        }
        // What it is now: a fresh census, never an older snapshot.
        guard let snapshot = await monitor.census(within: 0) else {
            return BrowserMCP.errorResult("Overterm couldn't read the processes just now; nothing was asked.")
        }
        let identity: ActivityProcessID
        switch ActivityAgentStop.target(pid: pid, start: start, in: snapshot) {
        case .success(let found): identity = found
        case .failure(let refusal): return BrowserMCP.errorResult(refusal.message)
        }
        if let why = ActivityAgentStop.refusal(identity, pane: scene.caller.pane, in: snapshot) { return BrowserMCP.errorResult(why) }
        let now = Date()
        termSent = ActivityAgentStop.pruned(termSent, now: now)
        if signal == .kill, let why = ActivityAgentStop.killRefusal(identity, termSent: termSent, now: now) { return BrowserMCP.errorResult(why) }
        guard let subject = await Self.subject(identity, snapshot, scene.options) else {
            return BrowserMCP.errorResult("pid \(pid) ended: nothing was asked.")
        }
        let rule = ActivitySignalCheck.rule(.send(signal.activitySignal), for: subject.target, user: snapshot.uid)
        guard case .allowed(.signal(let sent), _, _) = rule else {
            return BrowserMCP.errorResult("Overterm doesn't do that to pid \(pid): \(rule.refusal ?? "not a process an agent may signal").")
        }

        // Asked, every time: Cancel the default (`destroys`), the process
        // and its command as masked, KILL typed.
        let name = ActivityText.forAgents(subject.name, limit: 120)
        let typedName = signal == .kill ? String(pid) : nil
        let asker = await MCPAsker.current()
        var detail = "“\(name)” (pid \(pid)), started under the agent asking, in its pane."
        if let command = subject.command { detail += "\n\(ActivityText.display(command))" }
        detail += "\n\nIt equals kill -\(signal.rawValue) \(pid)."
        if signal == .kill { detail += " KILL gives it no chance to clean up." }
        let confirmation = WriteConfirmation(
            title: signal == .kill ? "Force Quit “\(name)”?" : "Stop “\(name)”?", detail: VisibleText.displayed(detail),
            button: signal == .kill ? "Force Quit" : "Stop", cancel: "Don't", typedName: typedName, critical: signal == .kill, asker: asker,
            destroys: true)
        let typed: String?
        if let stopAnswer {
            typed = stopAnswer(confirmation)
        } else if MCPAsker.window(forPane: pane) == nil, AppEnvironment.isIsolated {
            // An isolated run never waits out a question nobody can see: no window, no.
            return BrowserMCP.errorResult("No window to ask the user in: nothing was sent to pid \(pid).")
        } else {
            typed = try await MCPApprovals.shared.ask(confirmation)
        }
        guard let typed else { return BrowserMCP.errorResult("The user declined: nothing was sent to pid \(pid).") }
        if let typedName, typed.trimmingCharacters(in: .whitespaces) != typedName {
            return BrowserMCP.errorResult("The pid typed wasn't \(typedName): nothing was sent.")
        }

        // At the button: read again; what was asked about, or nothing.
        guard let fresh = await monitor.census(within: 0), fresh.table.process(identity) != nil,
            ActivityAgentStop.refusal(identity, pane: scene.caller.pane, in: fresh) == nil,
            let again = await Self.subject(identity, fresh, scene.options),
            ActivitySignalCheck.rule(.send(signal.activitySignal), for: again.target, user: fresh.uid) == rule
        else {
            return BrowserMCP.errorResult("pid \(pid) ended or changed while the person was asked: nothing was sent.")
        }
        let target = again.signal
        let send = stopSend
        let answer = await Task.detached(priority: .userInitiated) { () -> ActivitySignalAnswer in
            send?(sent, target) ?? ProcessSignals().send(sent, to: target, alone: true)
        }.value
        if let said = ActivityPortFree.answer(answer, pid: pid_t(pid)) { return BrowserMCP.errorResult(said) }
        if signal == .term { termSent[identity] = Date() }
        return BrowserMCP.textResult(
            signal == .term
                ? "Sent TERM to “\(name)” (pid \(pid)). If it still runs in a few seconds, proc_stop with KILL asks again."
                : "Sent KILL to “\(name)” (pid \(pid)).")
    }

    /// `identity` as the policy sees it, off the main thread.
    private static func subject(_ identity: ActivityProcessID, _ snapshot: ActivitySnapshot, _ options: ActivityRows.Options) async -> ActivityVerbSubject? {
        await Task.detached(priority: .userInitiated) { ActivityRows.subject(identity, of: snapshot, options, attribution: nil) }.value
    }

    /// A JSON number, never a boolean: Foundation bridges `true` to 1.
    private static func integer(_ value: Any?) -> Int? {
        guard let value, !(value is String) else { return nil }
        if let number = value as? NSNumber, CFGetTypeID(number) == CFBooleanGetTypeID() { return nil }
        return value as? Int
    }
}
