import Foundation

/// A second agent an agent proposes (`task_start`): a branch, where it
/// starts, which agent, and what it is to do — nothing else. Pure.
///
/// It starts nothing. The card shows it and opens New Task filled in,
/// where the person edits it and presses Create: New Task's own path, with
/// every check it has. What isn't an argument here — the permission mode,
/// extra arguments, a setup command, folders to copy, the isolation, the
/// network, the repository — is the person's alone, and naming one is
/// refused rather than ignored.
package struct AgentTaskProposal: Equatable, Sendable {
    /// The new branch, or an existing one checked out as it is.
    package let branch: String
    /// Where a new branch starts; nil: New Task's own From.
    package let base: String?
    /// nil: New Task's own agent.
    package let agent: Agent?
    /// The agent's words as the person reads them (`shown`), which is what
    /// is sent: nothing in it is out of sight.
    package let text: String

    package static let toolName = "task_start"
    /// Its settings key: off until the person turns it on.
    package static let settingKey = "agents.startTasks"
    package static let maxText = 4_000
    /// Tasks proposed from one pane open at once.
    package static let maxOpen = 3

    package struct Refusal: Error, Equatable {
        package let message: String
        package init(_ message: String) { self.message = message }
    }

    package static let arguments: Set<String> = ["branch", "base", "agent", "task"]

    /// The proposal from a call's arguments, or what is wrong with them.
    package static func parse(_ given: [String: Any]) -> Result<AgentTaskProposal, Refusal> {
        if let extra = given.keys.sorted().first(where: { !arguments.contains($0) }) {
            return .failure(
                Refusal(
                    "task_start takes branch, base, agent and task only — not “\(VisibleText.displayed(String(extra.prefix(60))))”: how the task runs is the person's to choose in New Task."
                ))
        }
        guard let branch = given["branch"] as? String, !branch.isEmpty else { return .failure(Refusal("task_start needs “branch”: the task's branch name.")) }
        guard AgentShow.isRef(branch), TaskFields.branchProblem(branch) == nil else {
            return .failure(Refusal("task_start's “branch” isn't a branch name git takes — fix/login-timeout, for one."))
        }
        var base: String?
        if let raw = given["base"], !(raw is NSNull) {
            guard let named = raw as? String, isBase(named) else {
                return .failure(
                    Refusal("task_start's “base” is a branch, a tag or a commit by its name — not HEAD, which would be the main checkout's, not yours."))
            }
            base = named
        }
        var agent: Agent?
        if let raw = given["agent"], !(raw is NSNull) {
            guard let named = (raw as? String).flatMap(Agent.init(rawValue:)) else {
                return .failure(Refusal("task_start's “agent” is one of: " + Agent.allCases.map(\.rawValue).joined(separator: ", ") + "."))
            }
            agent = named
        }
        guard let words = given["task"] as? String else { return .failure(Refusal("task_start needs “task”: what the agent is to do.")) }
        let tooLong = Refusal("task_start's “task” is over \(maxText) characters: the person reads all of it, so say it shorter.")
        guard words.unicodeScalars.count <= maxText else { return .failure(tooLong) }
        let text = shown(words)
        guard !text.isEmpty else { return .failure(Refusal("task_start's “task” is empty.")) }
        guard text.unicodeScalars.count <= maxText else { return .failure(tooLong) }
        return .success(AgentTaskProposal(branch: branch, base: base, agent: agent, text: text))
    }

    /// A ref that means the same in every worktree: `HEAD`, `@` and git's
    /// other `*HEAD`s are each checkout's own.
    static func isBase(_ ref: String) -> Bool {
        guard AgentShow.isRef(ref) else { return false }
        let name = ref.prefix { $0 != "~" && $0 != "^" }
        return !name.isEmpty && name != "@" && !name.hasSuffix("HEAD")
    }

    // MARK: The agent's words

    /// Indentation kept as it is; deeper is said as a count.
    static let maxIndent = 12

    /// `words` with credentials masked and every character visible, its
    /// lines kept: a control or invisible character as its code, a long run
    /// of blanks or of empty lines said as such, so no part of it sits out
    /// of sight past the edge or below the fold.
    package static func shown(_ words: String) -> String {
        let scrubbed = AgentText.scrub(words).replacingOccurrences(of: "\r\n", with: "\n")
        var lines: [String] = []
        var empty = 0
        func flushEmpty() {
            if empty > 2 { lines.append("⟨\(empty) empty lines⟩") } else { lines += Array(repeating: "", count: empty) }
            empty = 0
        }
        for line in scrubbed.split(separator: "\n", omittingEmptySubsequences: false) {
            let plain = visible(String(line))
            let indent = plain.prefix { $0 == " " }.count
            let rest = plain.dropFirst(indent)
            guard !rest.isEmpty else {
                empty += 1
                continue
            }
            // Empty lines before the first words say nothing.
            if lines.isEmpty { empty = 0 } else { flushEmpty() }
            var body = Substring(VisibleText.displayed(String(rest)))
            while body.last == " " { body.removeLast() }
            lines.append((indent > maxIndent ? "⟨\(indent) spaces⟩ " : String(repeating: " ", count: indent)) + body)
        }
        return lines.joined(separator: "\n")
    }

    /// One line with every kind of blank a plain space and what draws
    /// nothing as its code — what `VisibleText` leaves alone: a no-break or
    /// wide space, the braille blank, a filler or a run of variation
    /// selectors, which can carry text nobody sees.
    private static func visible(_ line: String) -> String {
        var out = ""
        var afterSelector = false
        for scalar in line.unicodeScalars {
            if scalar == "\t" {
                out += "    "
            } else if scalar.properties.generalCategory == .spaceSeparator || scalar.value == 0x2800 {
                out += " "
            } else if scalar.properties.isDefaultIgnorableCodePoint, scalar.value != 0xFE0F || afterSelector || out.isEmpty {
                out += "\\u{\(String(scalar.value, radix: 16, uppercase: true))}"
            } else {
                out.unicodeScalars.append(scalar)
            }
            afterSelector = scalar.value == 0xFE0F
        }
        return out
    }

    /// What is typed into the task's agent: whose words they are first,
    /// for they arrive as a person's prompt would.
    package static func sent(_ text: String, by agent: String) -> String {
        "Proposed by \(agent) in another worktree and approved by the person:\n\n" + text
    }

    // MARK: The card — Overterm's words but for `text`, shown under its own label

    package static func title(by agent: String, branch: String) -> String { "\(agent) proposes a task on \(branch)" }

    package static let button = "Open New Task…"
    package static let notNow = "Not Now"

    /// What pressing it does: `from` is where the branch starts, nil for a
    /// branch that exists.
    package static func detail(branch: String, from: String?, repository: String, starts agent: String) -> String {
        (from.map { "\(branch), a new branch from \($0), in \(repository)" } ?? "\(branch), an existing branch checked out as it is, in \(repository)")
            + ", with \(agent) started on it.\nOpens New Task filled in: you change what you like and press Create. Nothing starts from this card."
    }

    // MARK: What the agent reads back

    /// What was made: siblings when the person tried several agents.
    package struct Made: Equatable, Sendable {
        package var tasks: [(branch: String, folder: String)]
        /// The person's word on what differs from what was proposed — names, never values.
        package var changed: [String]
        /// nil: a shell alone.
        package var agent: String?

        package init(tasks: [(branch: String, folder: String)], changed: [String], agent: String?) {
            self.tasks = tasks
            self.changed = changed
            self.agent = agent
        }

        package static func == (a: Made, b: Made) -> Bool {
            a.tasks.map(\.branch) == b.tasks.map(\.branch) && a.tasks.map(\.folder) == b.tasks.map(\.folder) && a.changed == b.changed && a.agent == b.agent
        }
    }

    package static func created(_ made: Made) -> String {
        let what = made.tasks.map { "branch \($0.branch) in \($0.folder)" }.joined(separator: "; ")
        return "Started: the person created \(made.tasks.count == 1 ? "the task" : "\(made.tasks.count) tasks") — \(what)"
            + (made.agent == nil ? ", with a shell and no agent" : "") + "."
            + (made.changed.isEmpty ? "" : " They changed \(made.changed.formatted(.list(type: .and).locale(Locale(identifier: "en_US")))) first.")
            + " It is theirs from here: you can't read it, type into it or stop it, and you won't hear when it ends."
    }

    /// Which of the proposal's parts the person changed.
    package static func changes(branch: String, base: String, agent: Agent?, text: String, from asked: NewTaskProposal) -> [String] {
        var changed: [String] = []
        if branch != asked.branch { changed.append("the branch") }
        if base != asked.base { changed.append("where it starts") }
        if agent != asked.agent { changed.append("the agent") }
        if text.trimmingCharacters(in: .whitespacesAndNewlines) != asked.text { changed.append("the task's text") }
        return changed
    }

    package static let declined = "The person chose not to: nothing was started. Don't propose the same task again — go on without it, or say what you wanted in your answer."
    package static func stillOpen(_ minutes: String) -> String {
        "New Task is open in front of the person, who hasn't pressed Create in \(minutes): nothing has started. Go on without it — you won't be told if they create it later."
    }

    // MARK: Refused before anyone is asked

    package static let unavailable = "Proposing a task is off — Settings ▸ Agents."
    package static let noChains = "An agent started from another agent's proposal can't propose tasks: this one is the person's to start. Say what you wanted in your answer."
    package static let noAgent = "task_start answers to an agent running in an Overterm pane, and none was found in this one."
    package static let waiting = "This pane already has a task proposed and waiting for the person: wait for its answer."
    package static let tooManyOpen =
        "\(maxOpen) tasks proposed from here are still open: nothing more is proposed until the person finishes or archives one."
}

/// New Task opened from a proposal: what its fields start with, and what
/// it says about where they came from.
package struct NewTaskProposal: Equatable, Sendable {
    package var branch: String
    package var base: String
    package var agent: Agent
    package var text: String
    /// Who proposed it: the agent's full name and its tab's title.
    package var by: String
    package var tab: String
    /// How the proposing agent itself is kept in: the task's Isolation
    /// starts no weaker.
    package var isolation: AgentIsolation

    package init(branch: String, base: String, agent: Agent, text: String, by: String, tab: String, isolation: AgentIsolation) {
        self.branch = branch
        self.base = base
        self.agent = agent
        self.text = text
        self.by = by
        self.tab = tab
        self.isolation = isolation
    }

    /// The line over the fields.
    package var note: String { "From \(by) in “\(tab)”. Everything here can be changed; nothing starts until you press Create." }

    /// The Isolation `agent` starts with: the proposer's own where that
    /// agent takes one. `offered`: whether it does.
    package func startingIsolation(offered: Bool) -> AgentIsolation { isolation == .none || !offered ? .none : .sandbox }

    /// Said when the task would run less kept in than the proposer: nil
    /// when it wouldn't. `conflict`: arguments that turn the sandbox off.
    package func weakerNote(_ chosen: AgentIsolation, conflict: Bool = false) -> String? {
        guard isolation != .none, chosen == .none || conflict else { return nil }
        return "\(by) runs in a sandbox; this task’s agent wouldn’t."
    }

    /// Whether Create waits for the text to be read to its end: only while
    /// it is the agent's own, untouched, and would be sent.
    package func holdsCreate(text now: String, startsAgent: Bool, readToEnd: Bool) -> Bool { startsAgent && now == text && !readToEnd }
}

/// What a No holds: the same proposal for the rest of that agent's process,
/// any proposal from its pane for a minute, and after three in ten minutes
/// all of them until the person presses Allow Again. Pure; memory only —
/// a relaunch starts a new agent.
package struct AgentTaskHolds: Equatable, Sendable {
    package static let pause: TimeInterval = 60
    package static let window: TimeInterval = 600
    package static let most = 3

    private struct Declined: Equatable, Sendable {
        let branch: String
        let text: String
    }

    private struct Pane: Equatable, Sendable {
        var agent: ActivityProcessID
        var declined: [Declined] = []
        var noes: [Date] = []
        var held = false
    }

    private var panes: [String: Pane] = [:]

    package init() {}

    /// Why `pane`'s agent may not propose this now; nil when it may.
    package func refusal(pane: String, agent: ActivityProcessID, branch: String, text: String, now: Date) -> String? {
        guard let known = panes[pane] else { return nil }
        if known.held {
            return "The person declined \(Self.most) proposals in a row: no more are asked until they press Allow Again on your pane's header. Go on without it."
        }
        if known.agent == agent, known.declined.contains(where: { $0.branch == Self.key(branch) || $0.text == Self.key(text) }) {
            return "The person already declined this task: it isn't asked again."
        }
        if let last = known.noes.last, now.timeIntervalSince(last) < Self.pause {
            return "The person just declined a task: nothing is proposed for a minute after that. Go on without it."
        }
        return nil
    }

    /// A No: whether the pane is held from now on.
    package mutating func declined(pane: String, agent: ActivityProcessID, branch: String, text: String, now: Date) -> Bool {
        var known = panes[pane] ?? Pane(agent: agent)
        if known.agent != agent {
            known.agent = agent
            known.declined = []
        }
        known.declined.append(Declined(branch: Self.key(branch), text: Self.key(text)))
        known.noes = known.noes.filter { now.timeIntervalSince($0) < Self.window } + [now]
        if known.noes.count >= Self.most { known.held = true }
        panes[pane] = known
        return known.held
    }

    package func isHeld(pane: String) -> Bool { panes[pane]?.held == true }

    /// Allow Again: the pane may propose; what was declined stays declined.
    package mutating func allowAgain(pane: String) {
        panes[pane]?.held = false
        panes[pane]?.noes = []
    }

    package mutating func forget(pane: String) { panes[pane] = nil }

    /// The same words spaced or cased another way are the same words.
    private static func key(_ text: String) -> String { text.lowercased().split(whereSeparator: \.isWhitespace).joined(separator: " ") }
}
