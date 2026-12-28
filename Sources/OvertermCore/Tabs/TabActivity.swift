import Foundation

/// Something a terminal reported that can matter to someone not looking.
package enum TerminalEvent: Equatable {
    case bell
    case notification(title: String, body: String)
    /// OSC 9;4. `active` for set/indeterminate/pause, false for remove.
    /// `percent`: how far along, 0–100, when the program said.
    case progress(active: Bool, failed: Bool, percent: Int? = nil)
    /// Shell integration: a command ended after `seconds`.
    case commandFinished(exitCode: Int?, seconds: Double)
    /// The viewport moved in the scrollback: `total` rows exist, the top of
    /// the view is row `offset`, and `rows` of them are on screen. Pushed by
    /// libghostty whenever it changes; there is no way to ask for it.
    case scrolled(total: UInt64, offset: UInt64, rows: UInt64)
    /// The pointer entered a link, or left one (nil).
    case linkHover(String?)
}

/// Whether a tab is busy and what it has to tell you — the tab-strip marks,
/// the notification and the Dock badge all come from this.
///
/// Claude Code needs no setup for it (checked against 2.1.280): it sees
/// TERM_PROGRAM=ghostty, so its default notification channel ("auto")
/// sends Ghostty's OSC 777 desktop notification when it wants input, and
/// its default-on terminalProgressBarEnabled emits OSC 9;4 while working —
/// spinner while it works, flagged when it finishes out of sight.
package struct TabActivity: Equatable {
    /// What a tab has to tell you, by urgency. A tab shows the most urgent
    /// one it has had since you last looked.
    package enum Mark: Int, Comparable {
        case none
        /// Finished while you weren't looking.
        case done
        /// Failed (error progress, or a long command with a non-zero exit).
        case failed
        /// Wants you: a bell, or the agent's notification (a permission
        /// prompt, a question, "waiting for your input").
        case waiting

        package static func < (a: Mark, b: Mark) -> Bool { a.rawValue < b.rawValue }
    }

    package private(set) var isWorking = false {
        didSet {
            if !isWorking {
                workingSince = nil
                percent = nil
            } else if !oldValue {
                workingSince = Date()
            }
        }
    }
    /// How far along its work is, 0–100 (OSC 9;4's number); nil while it
    /// doesn't work or gave none.
    package private(set) var percent: Int?
    /// Since when it works (`isWorking`): what a quiet agent's time counts
    /// from when nothing newer was seen (`AgentQuiet`).
    package private(set) var workingSince: Date?
    package private(set) var mark: Mark = .none {
        didSet {
            if mark != .waiting {
                waitingSince = nil
            } else if oldValue != .waiting {
                waitingSince = Date()
                // Set before the words and whose they are, everywhere: these are still the failure's.
                if oldValue == .failed {
                    beneath = Failure(
                        note: note, fromCluster: fromCluster, fromCI: fromCI, diskNote: note == diskNote ? diskNote : nil,
                        pageNote: note == pageNote ? pageNote : nil)
                }
            }
        }
    }
    /// A failure that nobody has looked at yet, under a question's mark: the
    /// mark is the failure's again once the question is answered (`answered`).
    private struct Failure: Equatable {
        var note: String?
        var fromCluster: Bool
        var fromCI: Bool
        var diskNote: String?
        var pageNote: String?
    }
    private var beneath: Failure?
    /// Since when the tab waits for you (`.waiting`): what Activity's "idle
    /// but burning" counts from (docs/design/activity/analysis.md, 6.11).
    package private(set) var waitingSince: Date?
    /// What to say about it, when there is something specific.
    package private(set) var note: String?
    /// The mark is a cluster's (`clusterFailed`): it goes on its own once
    /// what failed has (`clusterRecovered`).
    package private(set) var fromCluster = false
    /// The mark is a Terraform ask's (`terraformAsked`): it goes once the
    /// ask has left the screen (`terraformAnswered`).
    package private(set) var fromTerraform = false
    /// The mark is Left Behind's (`leftBehind`): an agent run that ended
    /// left processes running (docs/design/activity/analysis.md, 6.9, D-17).
    package private(set) var fromLeftBehind = false
    /// The mark is the screen check's (`agentAsked`, `AgentScreenCheck`):
    /// it goes once the question has left the screen (`agentAnswered`).
    package private(set) var fromScreen = false
    /// The mark is CI's (`ciFailed`): the tab's branch's pull request went
    /// red; it goes once CI is green again (`ciRecovered`).
    package private(set) var fromCI = false
    /// The mark is an agent's MCP write asked (`mcpAsked`, MCPApprovals):
    /// it goes once that request is answered or ends (`mcpAnswered`), while
    /// its words are still the note.
    package private(set) var fromMCP = false

    package init(waitingSince: Date? = nil, note: String? = nil) {
        self.waitingSince = waitingSince
        self.note = note
    }

    /// Anything to tell you — the Dock badge counts these.
    package var needsAttention: Bool { mark != .none }

    /// "waiting 4 min": how long a tab has waited, from `waitingSince` —
    /// the Inbox's cards, the attention chip's rows and the Agents cards
    /// say it alike (AGT-U7). Pure.
    package static func waited(since: Date, now: Date = Date()) -> String {
        let seconds = max(0, now.timeIntervalSince(since))
        if seconds < 60 { return "waiting <1 min" }
        let minutes = Int(seconds / 60)
        if minutes < 60 { return "waiting \(minutes) min" }
        let hours = minutes / 60
        return hours < 24 ? "waiting \(hours) h \(minutes % 60) min" : "waiting \(hours / 24) d"
    }

    /// The order the lists that wait on you go in (AGT-U7): the more
    /// urgent mark first, then — among the waiting — the one that has
    /// waited longest; `nil` where neither comes first, for the caller's
    /// own order to decide. Pure.
    package static func comesFirst(_ a: TabActivity, _ b: TabActivity) -> Bool? {
        if a.mark != b.mark { return a.mark > b.mark }
        guard a.mark == .waiting else { return nil }
        switch (a.waitingSince, b.waitingSince) {
        case let (x?, y?) where x != y: return x < y
        case (.some, nil): return true
        case (nil, .some): return false
        default: return nil
        }
    }

    /// A foreground command shorter than this finishing is not news —
    /// the default of `notifications.longCommandSeconds`.
    package static let longCommand: Double = 10

    /// Applies an event. `visible`: the tab is selected in the key window of
    /// the active app — then nothing needs marking, you saw it happen.
    /// Working state is tracked either way. Returns true when the mark just
    /// went up (the moment to notify). `longCommand`: how long a command
    /// must have run for its end to be news; `bellMarks`: whether a bell
    /// marks the tab (Settings ▸ Terminal ▸ Bell, `terminal.bell`).
    @discardableResult
    package mutating func handle(
        _ event: TerminalEvent, visible: Bool, longCommand: Double = TabActivity.longCommand, bellMarks: Bool = true
    ) -> Bool {
        var raised: Mark = .none
        var text: String?
        switch event {
        case .bell:
            guard bellMarks else { return false }
            raised = .waiting
        case .notification(let title, let body):
            raised = .waiting
            // Codex says the command it asks for: masked, wherever the note
            // is shown (the card, the strip, macOS's notification).
            text = [title, body].filter { !$0.isEmpty }.map(AgentPrompt.masked).joined(separator: " — ")
        case .progress(let active, let failed, let reported):
            if active { lastSeen = nil }
            let finished = isWorking && !active
            isWorking = active
            percent = active ? reported.map { min(max($0, 0), 100) } : nil
            if failed {
                raised = .failed
                text = "Failed"
            } else if finished {
                raised = .done
                text = "Finished"
            }
        case .commandFinished(let exitCode, let seconds):
            lastSeen = nil
            if seconds >= longCommand {
                let ok = exitCode.map { $0 == 0 } ?? true
                raised = ok ? .done : .failed
                text = ok ? "Command finished" : "Command failed (exit \(exitCode ?? -1))"
            }
        case .scrolled, .linkHover:
            // Neither is news about the tab — they are the terminal
            // reporting where it is, for the scroll map and the link
            // popovers. They go past here on their way to the window.
            return false
        }
        // A new signal means the agent moved on: a question answered, work
        // resumed. Not where Overterm or Terraform waits for the word: an
        // agent that called a tool works until the tool has answered, and
        // the write it asked for waits all the while.
        if case .progress(true, _, _) = event, mark == .waiting, !fromMCP, !fromTerraform { answered() }
        guard raised != .none, !visible, raised > mark else { return false }
        mark = raised
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return true
    }

    /// An agent run in the tab ended and left processes running (6.9,
    /// D-17): "Claude finished — left node :3001 running". `.done`, never
    /// `.failed` — the agent did finish —, looked at or not: what it left
    /// isn't on the screen. Under a higher mark the mark stays; a newer
    /// Left Behind note says itself over the last. True when the mark or
    /// its words just changed and nobody is looking (the moment to notify).
    @discardableResult
    package mutating func leftBehind(_ text: String, visible: Bool) -> Bool {
        guard mark < .done || (mark == .done && (fromLeftBehind || note != text)) else { return false }
        let changed = mark != .done || note != text
        mark = .done
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = true
        fromCI = false
        fromScreen = false
        fromCI = false
        return changed && !visible
    }

    /// A pane of the tab asks for a Terraform write (TerraformPrompt,
    /// analysis 3.3): marked waiting, with what it asks — looked at or not:
    /// a person's own pane gets the mark, and the caller notifies only for
    /// an agent's. True when the mark or its words just changed and nobody
    /// is looking (the moment to notify).
    @discardableResult
    package mutating func terraformAsked(_ text: String, visible: Bool) -> Bool {
        let changed = mark != .waiting || note != text
        mark = .waiting
        note = text
        fromCluster = false
        fromTerraform = true
        fromCI = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return changed && !visible
    }

    /// The ask left the screen (answered, in the tab): its mark goes,
    /// unless something else has marked the tab since.
    @discardableResult
    package mutating func terraformAnswered() -> Bool {
        guard fromTerraform, mark == .waiting else { return false }
        answered()
        return true
    }

    /// An agent that sent no signal asks something on a pane's screen
    /// (`AgentScreenCheck`): marked waiting with its question, unless the
    /// tab is in front of you. True when the mark or its words just
    /// changed (the moment to notify).
    @discardableResult
    package mutating func agentAsked(_ text: String, visible: Bool) -> Bool {
        guard !visible, mark < .waiting || (mark == .waiting && fromScreen && note != text) else { return false }
        mark = .waiting
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = true
        fromCI = false
        return true
    }

    /// The question left the screen (answered, in the tab): its mark goes,
    /// unless something else has marked the tab since.
    @discardableResult
    package mutating func agentAnswered() -> Bool {
        guard fromScreen, mark == .waiting else { return false }
        answered()
        return true
    }

    /// A container of the tab's checkout went wrong on its own
    /// (DockerAttention): a failure, as a long command failing is. Returns
    /// true when the mark just went up.
    @discardableResult
    package mutating func containerFailed(_ text: String, visible: Bool) -> Bool {
        guard !visible, Mark.failed > mark else { return false }
        mark = .failed
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return true
    }

    /// A page of the tab's browser logged an error, or one of its requests
    /// failed (Stage 8 (c) of docs/design/browser/analysis.md): a failure,
    /// as a container's is — only while nobody looks, never over a higher
    /// mark. True when the mark just went up.
    ///
    /// A mark that is still the page's own (`fromPage`) takes a later
    /// problem's words — the newest, and how many (BROW-N3) — without
    /// going up again.
    @discardableResult
    package mutating func pageFailed(_ text: String, visible: Bool) -> Bool {
        if !visible, fromPage {
            note = text
            pageNote = text
            return false
        }
        guard containerFailed(text, visible: visible) else { return false }
        pageNote = text
        return true
    }

    /// The words a page's mark carries: the mark is the page's while the
    /// note still says them.
    package private(set) var pageNote: String?

    /// The mark is a page's problem's (`pageFailed`), nothing else's since.
    package var fromPage: Bool { pageNote != nil && note == pageNote && mark == .failed }

    /// An agent of the tab went past a spend budget (ERA-N5): `.failed`,
    /// looked at or not — the spend isn't on the screen —, never over a
    /// higher mark. True when the mark went up or said something new.
    @discardableResult
    package mutating func budgetPassed(_ text: String) -> Bool {
        guard Mark.failed > mark || (mark == .failed && note != text) else { return false }
        mark = .failed
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return true
    }

    /// A Terraform run of the tab's checkout ended while nobody looked
    /// (TF-U6): a plan, an apply, a drift check or a test — `.failed` or
    /// `.done`, never over a higher mark. True when the mark went up or
    /// said something new (the moment to notify).
    @discardableResult
    package mutating func terraformRunEnded(_ text: String, failed: Bool, visible: Bool) -> Bool {
        guard !visible else { return false }
        let raised: Mark = failed ? .failed : .done
        guard raised > mark || (raised == mark && note != text) else { return false }
        mark = raised
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return true
    }

    /// A rollout or a GitOps object followed from this tab settled
    /// (K8S-N1): done, or failed — said as a run's end is, never over a
    /// higher mark.
    @discardableResult
    package mutating func clusterFollowEnded(_ text: String, failed: Bool, visible: Bool) -> Bool {
        terraformRunEnded(text, failed: failed, visible: visible)
    }

    /// A watch asked on the Activity page came true (ACT-N2): a process
    /// ended, a port listens or is free — done, said as a run's end is,
    /// never over a higher mark.
    @discardableResult
    package mutating func watchCameTrue(_ text: String, visible: Bool) -> Bool {
        terraformRunEnded(text, failed: false, visible: visible)
    }

    /// What the tab's checkout deploys failed in its bound namespace
    /// (KubeAttention): a failure, as a container's is — and a newer one
    /// says itself over the last cluster mark, which isn't news any more.
    /// Returns true when the mark just went up (or said something new).
    @discardableResult
    package mutating func clusterFailed(_ text: String, visible: Bool) -> Bool {
        guard !visible else { return false }
        guard Mark.failed > mark || (mark == .failed && fromCluster && note != text) else { return false }
        mark = .failed
        note = text
        fromCluster = true
        fromCI = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return true
    }

    /// A cluster failure that came while the tab's mark is something
    /// else's — an agent waiting for you (higher), a command that failed:
    /// the mark stays what it is, but the failure is still news and is
    /// told (`markClusterFailure`), with Ask Why on the tab's alerts.
    package func clusterNewsUnderOtherMark(visible: Bool) -> Bool {
        !visible && (mark > .failed || (mark == .failed && !fromCluster))
    }

    /// Every cluster failure behind the mark has gone (its pods replaced,
    /// its rollout progressing): the mark goes, unless something else has
    /// marked the tab since.
    @discardableResult
    package mutating func clusterRecovered() -> Bool {
        if beneath?.fromCluster == true { beneath = nil }
        guard fromCluster, mark == .failed else { return false }
        cleared()
        return true
    }

    /// The tab's branch's pull request went red (GIT-G5): a failure, as a
    /// container's is — a newer one says itself over the last CI mark.
    /// Returns true when the mark just went up (or said something new).
    @discardableResult
    package mutating func ciFailed(_ text: String, visible: Bool) -> Bool {
        guard !visible else { return false }
        guard Mark.failed > mark || (mark == .failed && fromCI && note != text) else { return false }
        mark = .failed
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = true
        return true
    }

    /// Its CI is green again: the mark goes, unless something else has
    /// marked the tab since.
    @discardableResult
    package mutating func ciRecovered() -> Bool {
        if beneath?.fromCI == true { beneath = nil }
        guard fromCI, mark == .failed else { return false }
        cleared()
        return true
    }

    /// An agent's MCP call asks for a write (D-6, MCPApprovals): marked
    /// waiting with what it asks, looked at or not — the sheet shows over
    /// a tab in front. True when the mark or its words just changed and
    /// nobody is looking (the moment to notify).
    @discardableResult
    package mutating func mcpAsked(_ text: String, visible: Bool) -> Bool {
        let changed = mark != .waiting || note != text
        mark = .waiting
        note = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        fromMCP = true
        return changed && !visible
    }

    /// The request was answered, or ran out of time: its mark goes, unless
    /// something else has marked the tab since (its note is another's).
    @discardableResult
    package mutating func mcpAnswered(_ text: String) -> Bool {
        guard fromMCP, mark == .waiting, note == text else { return false }
        answered()
        return true
    }

    /// A clipboard request kept for this tab until you look (TERM-U13):
    /// marked as an MCP ask is — waiting, with what it asks — and its mark
    /// goes the same way once it is asked or refused.
    @discardableResult
    package mutating func clipboardAsked(_ text: String, visible: Bool) -> Bool { mcpAsked(text, visible: visible) }

    @discardableResult
    package mutating func clipboardAnswered(_ text: String) -> Bool { mcpAnswered(text) }

    /// The words a disk-full mark carries (`diskFull`, design 6.9): the
    /// mark is the disk's while the note still says them.
    package private(set) var diskNote: String?

    /// The mark is the disk's (`diskFull`), nothing else's since.
    package var fromDisk: Bool { diskNote != nil && note == diskNote && mark == .failed }

    /// A pane's command failed for want of space (`DiskFailure`, disk
    /// design 6.9): a failure that says so — over the command's own
    /// "Command failed", never over a higher mark — while nobody looks; a
    /// newer figure says itself over the last, quietly. True when the mark
    /// became the disk's (the moment to notify).
    @discardableResult
    package mutating func diskFull(_ text: String, visible: Bool) -> Bool {
        guard !visible else { return false }
        guard Mark.failed > mark || (mark == .failed && note != text) else { return false }
        let became = !fromDisk
        mark = .failed
        note = text
        diskNote = text
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return became
    }

    /// The volume has room again: the disk's mark goes, unless something
    /// else has marked the tab since.
    @discardableResult
    package mutating func diskRecovered() -> Bool {
        if beneath?.diskNote != nil { beneath = nil }
        guard fromDisk else {
            diskNote = nil
            return false
        }
        cleared()
        return true
    }

    /// The words a mark from an agent's own hooks carries (ERA-G2,
    /// `AgentHooks`): the mark is the hook's while the note still says them.
    package private(set) var hookNote: String?

    /// The mark is the agent's hooks' (`hookAsked`): it goes once the
    /// agent moves on (`hookAnswered`).
    package var fromHook: Bool { hookNote != nil && note == hookNote && mark == .waiting }

    /// An agent's hooks say it asks to run something (ERA-G2): marked
    /// waiting with what — the tool and its command, masked — unless the
    /// tab is in front of you. Over the terminal's own notification for
    /// the same question (OSC 777, "needs your permission") the words get
    /// better and nobody is told twice; a Terraform ask's or an MCP
    /// write's mark stays. True when the mark just went up.
    @discardableResult
    package mutating func hookAsked(_ text: String, visible: Bool) -> Bool {
        guard !visible, !fromTerraform, !fromMCP else { return false }
        let rose = mark < .waiting
        guard rose || note != text else { return false }
        mark = .waiting
        note = text
        hookNote = text
        fromCluster = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
        return rose
    }

    /// The agent moved on — the tool allowed and running, a new prompt,
    /// its turn over: the hooks' mark goes, unless something else has
    /// marked the tab since.
    @discardableResult
    package mutating func hookAnswered() -> Bool {
        guard fromHook else { return false }
        answered()
        return true
    }

    /// What the mark was when you last looked, until something new happens
    /// in the tab: what Mark as Unread puts back.
    private struct Seen: Equatable {
        var mark: Mark
        var note: String?
        var waitingSince: Date?
    }

    private var lastSeen: Seen?

    /// You looked at the tab.
    package mutating func seen() {
        let before = mark == .none ? lastSeen : Seen(mark: mark, note: note, waitingSince: waitingSince)
        cleared()
        lastSeen = before
    }

    /// Mark as Unread: the mark you last looked at is back — with its words
    /// and its clock —, or a plain one when there was none or the tab has
    /// moved on since. Silent: nothing is raised for the caller to tell.
    /// It goes with the next visit, as any mark does.
    package mutating func markedUnread() {
        guard mark == .none else { return }
        guard let before = lastSeen else {
            mark = .done
            note = "Marked as unread"
            return
        }
        mark = before.mark
        note = before.note
        if mark == .waiting, let since = before.waitingSince { waitingSince = since }
    }

    /// The question behind the mark is answered: the mark goes, or is the
    /// failure's that nobody has looked at since.
    private mutating func answered() {
        let failure = beneath
        cleared()
        guard let failure else { return }
        mark = .failed
        note = failure.note
        fromCluster = failure.fromCluster
        fromCI = failure.fromCI
        diskNote = failure.diskNote
        pageNote = failure.pageNote
    }

    /// The mark goes: looked at, or what raised it is over.
    private mutating func cleared() {
        lastSeen = nil
        beneath = nil
        hookNote = nil
        diskNote = nil
        pageNote = nil
        fromMCP = false
        mark = .none
        note = nil
        fromCluster = false
        fromTerraform = false
        fromLeftBehind = false
        fromScreen = false
        fromCI = false
    }
}
