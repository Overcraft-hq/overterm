import Darwin
import Foundation

/// A verb over several selected rows (docs/design/activity/analysis.md,
/// 6.10, The sheet: "a selection shows one sheet … listing each"): Stop,
/// Force Quit and Suspend, each a plain signal to each process alone. What
/// a row's own verb does differently — an agent's Stop Agent, a pane's job
/// suspended with its pane, an app's Quit, a terraform write's Interrupt —
/// is left out with why, to be done to that row alone.
package enum ActivitySelectionVerb: String, CaseIterable, Hashable, Sendable {
    case stop, forceQuit, suspend

    /// The signal each process gets.
    package var signal: ActivitySignal {
        switch self {
        case .stop: .term
        case .forceQuit: .kill
        case .suspend: .stop
        }
    }

    /// The policy's verb it is checked as.
    package var verb: ActivityVerb {
        switch self {
        case .stop: .stop
        case .forceQuit: .forceQuit
        case .suspend: .suspend
        }
    }

    /// The menu's title for `count` rows: "Stop 3 Processes…".
    package func title(_ count: Int) -> String {
        switch self {
        case .stop: "Stop \(count) Processes…"
        case .forceQuit: "Force Quit \(count) Processes…"
        case .suspend: "Suspend \(count) Processes…"
        }
    }

    /// The sheet's button for `count` processes.
    package func button(_ count: Int) -> String {
        let noun = count == 1 ? "Process" : "\(count) Processes"
        switch self {
        case .stop: return "Stop \(noun)"
        case .forceQuit: return "Force Quit \(noun)"
        case .suspend: return "Suspend \(noun)"
        }
    }

    /// The verb as a sentence begins it: "Stop", "Force Quit", "Suspend".
    package var word: String {
        switch self {
        case .stop: "Stop"
        case .forceQuit: "Force Quit"
        case .suspend: "Suspend"
        }
    }
}

/// What a selection verb may send now, and what not, with why: every
/// target read again — as the sheet opens and again at its button — and
/// asked of the policy (`ActivitySignalCheck`). Pure.
package enum ActivitySelection {
    /// The sheet's words.
    package struct Question: Hashable, Sendable {
        package var title: String
        package var detail: String
        package var button: String
        package var critical: Bool
        /// The count to type, past 50 (D-12); nil, none.
        package var typedCount: Int?
    }

    /// Each of `targets` as `snapshot` reads it now, for `verb`.
    package static func check(
        _ verb: ActivitySelectionVerb, _ targets: [ActivitySignalTarget], in snapshot: ActivitySnapshot, owners: ActivityAttribution,
        known: ActivityVerbSubject.Known, user: uid_t = getuid()
    ) -> LeftBehindStop.Checked {
        var checked = LeftBehindStop.Checked()
        for target in targets {
            guard let subject = ActivityVerbSubject.read(target.identity, in: snapshot, owners: owners, known: known),
                let process = snapshot.table.process(target.identity)
            else {
                checked.refused.append(LeftBehindStop.Refused(target: target, name: "a process", reason: LeftBehindStop.endedWords))
                continue
            }
            if let reason = refusal(verb, subject, process: process, owner: owners[target.identity], table: snapshot.table, user: user) {
                checked.refused.append(LeftBehindStop.Refused(target: target, name: subject.name, reason: reason))
            } else {
                checked.send.append(ActivitySignalTarget(target.identity, path: subject.signal.path ?? target.path))
            }
        }
        return checked
    }

    /// Why `subject` isn't sent `verb`'s signal alone here; nil when it is.
    /// The person picked each row, so a kept, nohup'd or detached process
    /// may go — but only where the policy answers with that plain signal.
    package static func refusal(
        _ verb: ActivitySelectionVerb, _ subject: ActivityVerbSubject, process: ActivityProcess, owner: ActivityOwner?, table: ProcessTable,
        user: uid_t = getuid()
    ) -> String? {
        let target = subject.target
        switch verb {
        case .stop:
            return LeftBehindStop.refusal(subject, process: process, owner: owner, pick: .picked, kept: [], table: table, user: user)
        case .forceQuit:
            switch ActivitySignalCheck.rule(.forceQuit, for: target, user: user) {
            case .allowed(.signal(.kill), _, _): return nil
            case .refused(let reason): return reason
            case .allowed(.forceQuitApp, _, _): return "an app: Force Quit… it alone"
            case .allowed, .route: return "not a process to signal: Force Quit… it alone"
            }
        case .suspend:
            switch ActivitySignalCheck.rule(.suspend, for: target, user: user) {
            case .allowed(.suspend, false, _): return nil
            case .allowed(.suspend, true, _): return target.isApp || target.insideApp ? "an app: Suspend it alone" : "a release write: Suspend it alone"
            case .refused(let reason): return reason
            case .route(.suspendPane, _): return "a pane's job: Suspend it alone, with its pane"
            case .route(.suspendTab, _): return "the pane's shell: Suspend Tab instead"
            case .allowed, .route: return "not a process to suspend: Suspend it alone"
            }
        }
    }

    /// Past this many targets the sheet is critical (6.10), and past
    /// `typedCountAbove` the count is typed (D-12) — `ActivityVerbQuestion`'s.
    package static let criticalAbove = 10
    package static let typedCountAbove = 50

    /// The one sheet (6.10): each target that goes listed, then each left
    /// alone with why, then the command it equals. Nil when none goes.
    package static func question(_ verb: ActivitySelectionVerb, _ checked: LeftBehindStop.Checked, names: [ActivityProcessID: String]) -> Question? {
        let count = checked.send.count
        guard count > 0 else { return nil }
        var lines = checked.send.prefix(20).map { target in
            "\(VisibleText.displayed(names[target.identity] ?? "a process")) (pid \(target.identity.pid))"
        }
        if count > 20 { lines.append("…and \(count - 20) more") }
        if !checked.refused.isEmpty {
            lines.append("")
            lines.append("Left alone:")
            lines += checked.refused.prefix(20).map { VisibleText.displayed($0.line) }
            if checked.refused.count > 20 { lines.append("…and \(checked.refused.count - 20) more") }
        }
        lines.append("")
        switch verb {
        case .stop: lines.append("Each gets SIGTERM, by the process listed, alone: its children keep running.")
        case .forceQuit: lines.append("Each gets SIGKILL, by the process listed, alone: it can't save anything first.")
        case .suspend: lines.append("Each gets SIGSTOP, by the process listed, alone; Resume All in the header continues them.")
        }
        lines.append("Read again at the button: one that ended or changed since is left alone.")
        let pids = checked.send.prefix(20).map { String($0.identity.pid) }.joined(separator: " ")
        lines.append("The command it equals: kill -\(verb.signal.rawValue) \(pids)\(count > 20 ? " …" : "")")
        let noun = count == 1 ? "1 process" : "\(count) processes"
        return Question(
            title: "\(verb.word) \(noun)?", detail: lines.joined(separator: "\n"), button: verb.button(count),
            critical: verb == .forceQuit || count > criticalAbove, typedCount: count > typedCountAbove ? count : nil)
    }

    /// At the button: of `asked`, only those `now` still sends — never one
    /// the sheet didn't list; what changed is refused with why.
    package static func atButton(asked: LeftBehindStop.Checked, now: LeftBehindStop.Checked) -> LeftBehindStop.Checked {
        let listed = Set(asked.send.map(\.identity))
        var result = LeftBehindStop.Checked()
        result.send = now.send.filter { listed.contains($0.identity) }
        result.refused = now.refused.filter { listed.contains($0.target.identity) }
        return result
    }
}
