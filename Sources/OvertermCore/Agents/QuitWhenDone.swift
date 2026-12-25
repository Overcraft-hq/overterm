import Foundation

/// Quit When Agents Finish (docs/design/keepalive/design.md, 3): what the
/// wait does now, from what the agents say. Pure; `QuitWait` holds it.
///
/// A turn that runs is waited for, one begun during the wait too, with no
/// time limit. An agent that asks something is in no turn, but quitting
/// would lose the question: the wait holds until it is answered. Once
/// nothing works and nothing is asked, `settle` seconds must pass — a turn's
/// progress ends for a moment between two tool calls — and then it quits.
package enum QuitWhenDone {
    /// An agent in a tab, as the chip lists it.
    package struct Agent: Equatable, Sendable, Identifiable {
        /// Its tab's.
        package let id: UUID
        package let name: String
        package let tab: String

        package init(id: UUID, name: String, tab: String) {
            self.id = id
            self.name = name
            self.tab = tab
        }

        /// "Claude Code in “api”".
        package var said: String { "\(name) in “\(tab)”" }
    }

    package struct Facts: Equatable, Sendable {
        /// Mid-turn.
        package var turns: [Agent]
        /// Asking you something.
        package var asking: [Agent]
        /// Running, but never said when it works: not waited for, and said so.
        package var silent: [Agent]

        package init(turns: [Agent] = [], asking: [Agent] = [], silent: [Agent] = []) {
            self.turns = turns
            self.asking = asking
            self.silent = silent
        }

        package var isQuiet: Bool { turns.isEmpty && asking.isEmpty }
    }

    package enum State: Equatable, Sendable {
        case waiting([Agent])
        case held(by: Agent)
        /// Nothing works any more: it goes at `until`.
        case settling(until: TimeInterval)
        case go
    }

    /// How long everything must have been quiet, in seconds.
    package static let settle: TimeInterval = 5

    /// `quietSince`: since when nothing worked and nothing was asked, on
    /// the clock `now` is on (monotonic); nil when something still is.
    package static func state(_ facts: Facts, quietSince: TimeInterval?, now: TimeInterval) -> State {
        if !facts.turns.isEmpty { return .waiting(facts.turns) }
        if let first = facts.asking.first { return .held(by: first) }
        let until = (quietSince ?? now) + settle
        return now >= until ? .go : .settling(until: until)
    }

    /// What it ends in.
    package enum Purpose: Equatable, Sendable {
        case quit, relaunch
    }

    // MARK: Words

    /// The chip's.
    package static func chip(_ state: State, purpose: Purpose, now: TimeInterval) -> String {
        let quits = purpose == .quit ? "Quits" : "Relaunches"
        switch state {
        case .waiting(let agents): return agents.count == 1 ? "\(quits) when 1 agent finishes" : "\(quits) when \(agents.count) agents finish"
        case .held(let agent): return "Waiting: \(agent.said) needs you"
        case .settling(let until): return "\(purpose == .quit ? "Quitting" : "Relaunching") in \(max(1, Int((until - now).rounded(.up)))) s"
        case .go: return purpose == .quit ? "Quitting…" : "Relaunching…"
        }
    }

    /// What the quit sheet says while turns run; nil when none does. The
    /// agents that don't say when they work, and the queued prompts — sent
    /// by nothing during the wait — are named only then: they are about the wait.
    package static func question(_ facts: Facts, queued: Int = 0) -> String? {
        guard !facts.turns.isEmpty else { return nil }
        let one = facts.turns.count == 1
        var said = "\(listed(facts.turns)) \(one ? "is" : "are") in the middle of a turn. Quitting now cuts \(one ? "it" : "them") off."
        if !facts.asking.isEmpty {
            said += " \(listed(facts.asking)) \(facts.asking.count == 1 ? "asks" : "ask") you something: the wait holds until it is answered."
        }
        if !facts.silent.isEmpty {
            let single = facts.silent.count == 1
            said += " \(listed(facts.silent)) \(single ? "doesn't" : "don't") say when \(single ? "it works, so it isn't" : "they work, so they aren't") waited for."
        }
        if queued > 0 {
            said += " \(queued == 1 ? "The queued prompt isn't" : "The \(queued) queued prompts aren't") sent meanwhile; only one with a time is kept for the next launch."
        }
        return said
    }

    /// "A", "A and B", "A, B, C and 2 more".
    package static func listed(_ agents: [Agent]) -> String {
        let names = agents.prefix(3).map(\.said)
        if agents.count > 3 { return names.joined(separator: ", ") + " and \(agents.count - 3) more" }
        guard names.count > 1, let last = names.last else { return names.first ?? "" }
        return names.dropLast().joined(separator: ", ") + " and " + last
    }

    // MARK: What the quit asked first, and what is new at its end

    /// What was still open when the wait was armed, each answered "quit
    /// anyway" then: at the end only what is new, or changed, asks again.
    package struct Answered: Equatable, Sendable {
        /// Each file with unsaved edits, and how far they went.
        package var unsaved: [String: Int]
        package var writes: Set<Int32>
        package var tests: Set<String>
        /// Processes Activity holds stopped.
        package var suspended: Set<String>
        package var applies: Set<String>
        /// The Docker page's live container shells.
        package var shells: Int

        package init(
            unsaved: [String: Int] = [:], writes: Set<Int32> = [], tests: Set<String> = [], suspended: Set<String> = [], applies: Set<String> = [],
            shells: Int = 0
        ) {
            self.unsaved = unsaved
            self.writes = writes
            self.tests = tests
            self.suspended = suspended
            self.applies = applies
            self.shells = shells
        }

        /// The files `now` holds that this didn't, or that were edited since.
        package func newlyUnsaved(_ now: [String: Int]) -> [String] {
            now.filter { unsaved[$0.key] != $0.value }.map(\.key).sorted()
        }
    }

    // MARK: A log-out

    /// Whether the quit is part of a log-out, a restart or a shut-down —
    /// the quit Apple event's reason (`why?`), as a four-character code.
    /// The wait is never offered then: cancelling the quit would stop the
    /// whole log-out.
    package static func isLogOut(reason: UInt32?) -> Bool {
        guard let reason else { return false }
        return ["logo", "rlgo", "rrst", "rsdn", "rest", "shut"].contains { code($0) == reason }
    }

    package static func code(_ text: String) -> UInt32 { text.utf8.reduce(0) { $0 << 8 | UInt32($1) } }
}
