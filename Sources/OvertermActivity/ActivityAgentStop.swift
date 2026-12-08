import Foundation

/// An agent's `proc_stop` (ACT-N4, D-19): what it may stop and how. Only
/// the calling agent's own subtree — found through the process tree from
/// the agent its pane runs, never through the pane's tag, which tmux and
/// apps started from the pane inherit —, never the agent itself, its
/// pane's shell, another tab's process, a container, Overterm's own or
/// macOS's (`ActivitySignalCheck` refuses those beside this). TERM first;
/// KILL only after this tool sent a TERM to the same process in the last
/// two minutes, and then typed. Pure.
package enum ActivityAgentStop {
    package enum Signal: String, Sendable, CaseIterable {
        case term = "TERM"
        case kill = "KILL"

        package var activitySignal: ActivitySignal { self == .term ? .term : .kill }
    }

    /// How long a TERM opens the way to a KILL of the same process.
    package static let killWindow: TimeInterval = 120
    /// How far up the tree a target is looked for under the agent.
    package static let depth = 64

    /// The process `pid` names in `snapshot` — pinned by `start` when the
    /// call gives one (a reused pid then fails) —, or why not.
    package static func target(pid: Int, start: UInt64?, in snapshot: ActivitySnapshot) -> Result<ActivityProcessID, Refusal> {
        guard pid > 1, pid <= Int(Int32.max), let process = snapshot.table.process(pid: pid_t(pid)) else {
            return .failure(Refusal("pid \(pid) isn't running: nothing was asked."))
        }
        if let start, process.identity.start != start {
            return .failure(Refusal("pid \(pid) is another process now: nothing was asked."))
        }
        return .success(process.identity)
    }

    /// Why the agent of `pane` may not stop `identity`; nil when it may.
    package static func refusal(_ identity: ActivityProcessID, pane: String, in snapshot: ActivitySnapshot) -> String? {
        guard let slice = snapshot.panes.first(where: { $0.tag == pane }), let agent = slice.agent else {
            return "No agent runs in your pane now: Overterm stops a process only for the agent that started it."
        }
        if identity == agent { return "That's you: Overterm doesn't stop the agent asking." }
        var current = identity
        for _ in 0..<depth {
            guard let parent = snapshot.table.parent(of: current)?.identity else { break }
            if parent == agent { return nil }
            current = parent
        }
        return "Not yours: only what you started — your own processes, under you in your pane — can be stopped this way. Ask the person about anything else."
    }

    /// Why a KILL isn't sent: no TERM of this tool's to it in the window.
    package static func killRefusal(_ identity: ActivityProcessID, termSent: [ActivityProcessID: Date], now: Date) -> String? {
        guard let sent = termSent[identity], now.timeIntervalSince(sent) < killWindow else {
            return "KILL only after a TERM: call proc_stop with TERM first, and KILL only if it is still running within two minutes."
        }
        return nil
    }

    /// `termSent` with what is older than the window gone.
    package static func pruned(_ termSent: [ActivityProcessID: Date], now: Date) -> [ActivityProcessID: Date] {
        termSent.filter { now.timeIntervalSince($0.value) < killWindow }
    }

    package struct Refusal: Error, Equatable, Sendable {
        package let message: String
        package init(_ message: String) { self.message = message }
    }
}
