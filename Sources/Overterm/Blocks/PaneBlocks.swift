import AppKit
import Combine

/// One pane's command ledger, kept up to date from what libghostty pushes.
///
/// Also decides when the scroll map is on screen. macOS hides scrollbars
/// until you scroll unless you have asked for them always, and a map that
/// is always there would cost every pane 16 pt of width for something you
/// look at while scrolling — so it follows the same rule as the system's
/// own.
@MainActor
package final class PaneBlocks: ObservableObject {
    package init() {}

    @Published package private(set) var ledger = CommandLedger()
    /// The link under the pointer, if any. libghostty pushes the URL and
    /// nothing else — no rectangle — so this is all anyone can know about
    /// where it is, and the header is where it can be said.
    @Published package private(set) var hoveredLink: String?
    /// Whether the map is drawn right now.
    @Published package private(set) var showMap = NSScroller.preferredScrollerStyle == .legacy
    private var hiding: Task<Void, Never>?
    /// A short word in the pane's header about what was just done to its
    /// commands (TERM-U6) — "Copied 12 lines of make test", "No command
    /// recorded here" — gone after `noticeLasts`.
    @Published package private(set) var notice: Notice?
    private var noticeClearing: Task<Void, Never>?
    package static let noticeLasts: Duration = .seconds(4)

    /// What a clipboard request of this pane's came to while nobody looked
    /// (TERM-U13): kept until its tab is looked at, or refused — said in
    /// the header until then, since a refusal is otherwise silent.
    @Published package var clipboardWord: ClipboardWord?

    package struct ClipboardWord: Equatable {
        package var text: String
        /// Still waiting to be asked; else refused.
        package var held: Bool

        package init(text: String, held: Bool) {
            self.text = text
            self.held = held
        }
    }

    package struct Notice: Equatable {
        package var text: String
        /// Done as asked, or nothing to do it on.
        package var done: Bool

        package init(text: String, done: Bool) {
            self.text = text
            self.done = done
        }
    }

    package func say(_ text: String, done: Bool) {
        notice = Notice(text: text, done: done)
        noticeClearing?.cancel()
        noticeClearing = Task { [weak self] in
            try? await Task.sleep(for: Self.noticeLasts)
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    /// Whether this pane has said once why it records nothing (TERM-G8).
    package private(set) var explainedIntegration = false

    /// A block command (Copy Last Output, Rerun, Last Output to Note) with
    /// no finished command to act on: says why in the header rather than
    /// nothing — once a pane in full, then briefly.
    package func sayNothingRecorded(shellReported: Bool) {
        let words = Self.nothingRecorded(ledger: ledger, shellReported: shellReported, explained: explainedIntegration)
        if words.explains { explainedIntegration = true }
        say(words.text, done: false)
    }

    /// What a block command says when the ledger has no finished command.
    ///
    /// The ledger is as good as shell integration (`CommandLedger`): with
    /// none — a shell started without it, a server reached by ssh — it stays
    /// empty, or holds only the command still running (`ssh host`), and
    /// what runs inside that is never recorded. Said in full once a pane;
    /// a shell whose integration reported (`TerminalView.shellReported`)
    /// and has run nothing yet just says so.
    package nonisolated static func nothingRecorded(
        ledger: CommandLedger, shellReported: Bool, explained: Bool
    ) -> (text: String, explains: Bool) {
        if let running = ledger.running {
            let name = PaneCommandList.short(running.command)
            if explained { return ("Nothing finished here yet: \(name) is still running", false) }
            return ("Nothing finished here yet: \(name) is still running. What runs inside it isn't recorded without shell integration", true)
        }
        if shellReported, ledger.blocks.isEmpty { return ("No command recorded here yet", false) }
        if explained { return ("No command recorded here", false) }
        return (noIntegration, true)
    }

    package nonisolated static let noIntegration = "No commands recorded here. Shell integration isn't loaded"

    /// Prompts waiting for this pane's agent's turn to end (ERA-N4), and
    /// why the first one waits now; the header says "2 queued".
    @Published package var promptQueue = PromptQueue()
    @Published package var promptQueueHold: PromptQueue.Hold?

    /// An agent here running without Overterm's tools (MCP-U5), as the
    /// census last saw it: said in the header with Copy for the line that
    /// starts it with them, until dismissed for that run.
    @Published package private(set) var bridgeHint: AgentBridgeHint?
    /// The run whose hint was dismissed.
    @Published package var bridgeHintDismissed: ActivityProcessID?

    /// The hint to say, if any: none once its run was dismissed.
    package var shownBridgeHint: AgentBridgeHint? {
        guard let bridgeHint, bridgeHint.identity != bridgeHintDismissed else { return nil }
        return bridgeHint
    }

    package func noteBridgeHint(_ hint: AgentBridgeHint?) {
        if bridgeHint != hint { bridgeHint = hint }
    }

    /// The line this pane was opened with and never typed: no prompt came
    /// (`FirstLine`). Said in the header with Try Again.
    @Published package var untypedLine: String?

    /// The shell's `AgentStart` this pane was opened with, if any.
    package var agentStart: Any?

    /// The agent this pane was to start and didn't (`AgentRefusal`): said in
    /// the header with Try Again, until it is started.
    @Published package var refusedStart: RefusedStart?

    package struct RefusedStart {
        package let refusal: AgentRefusal
        /// The shell's `AgentStartRequest`: what Try Again asks for again.
        package let request: Any
        /// What its first line held before the agent's command — a New
        /// Task's setup, `{ …; } && ` — inert until Try Again starts the
        /// agent, then typed in front of the command made then.
        package var before: String?

        package init(refusal: AgentRefusal, request: Any, before: String? = nil) {
            self.refusal = refusal
            self.request = request
            self.before = before
        }
    }

    /// The person declined its agent's proposed tasks until none is asked
    /// (`AgentTaskHolds`): the header says so, with Allow Again.
    @Published package var taskProposalsHeld = false

    /// The last command its sandboxed agent ran that the sandbox refused,
    /// as the agent's hook told it (`AgentSandbox.Refusal`): said in the
    /// header beside the sandbox's chip, and how many so far.
    @Published package private(set) var sandboxRefusal: AgentSandbox.Refusal?

    package func noteSandboxRefusal(_ refusal: AgentSandbox.Refusal) {
        var next = refusal
        next.count = (sandboxRefusal?.count ?? 0) + 1
        sandboxRefusal = next
    }

    /// Its agent went: what its sandbox refused no longer stands.
    package func clearSandboxRefusal() {
        if sandboxRefusal != nil { sandboxRefusal = nil }
    }

    /// libghostty's renderer said it is unhealthy (TERM-G9): what is drawn
    /// may be stale. Said in the header until it says it is well again.
    @Published package private(set) var rendererUnhealthy = false
    /// The keys of a multi-key binding typed so far ("⌃A"), while Ghostty
    /// waits for the next one (TERM-G9); nil when none is pending.
    @Published package private(set) var pendingKeys: String?

    package func rendererHealth(healthy: Bool) {
        if rendererUnhealthy == healthy { rendererUnhealthy = !healthy }
    }

    package func keySequence(active: Bool, key: String?) {
        let next = Self.pendingKeys(after: pendingKeys, active: active, key: key)
        if next != pendingKeys { pendingKeys = next }
    }

    /// What is pending after one `KEY_SEQUENCE`: an active one adds its key
    /// (a sequence may be longer than two); an ended one clears them all.
    package nonisolated static func pendingKeys(after current: String?, active: Bool, key: String?) -> String? {
        guard active else { return nil }
        let key = key ?? "a key"
        guard let current else { return key }
        return current + " " + key
    }

    /// The header's words while a sequence waits.
    package nonisolated static func waiting(for keys: String) -> String { "\(keys) … waiting for the next key" }

    /// The header's words while the renderer is unhealthy.
    package nonisolated static let unhealthy = "Drawing failed: the terminal's output may be out of date"

    /// Told when a command finishes, so the palette's history gets it.
    package var onCommandFinished: ((CommandBlock) -> Void)?

    /// How long the map stays after the last scroll, matching the feel of
    /// an overlay scrollbar.
    package static let linger: Duration = .milliseconds(1200)

    /// Bumped whenever the pane says something happened on screen — a
    /// scroll (new lines), a title, a bell, a notification, a command's end —
    /// not an agent's progress, which ticks while it works: the Terraform
    /// pane monitor reads a screen again only when it moved (3.2's budget).
    package private(set) var outputMark: UInt64 = 0
    /// When the pane last grew new lines (the scrollbar's total changed):
    /// what a quiet agent is judged by (`AgentQuiet`) — never a title,
    /// which an agent may animate, nor a scroll of the view.
    package private(set) var linesChangedAt = Date()
    private var lastTotal: UInt64?

    package func handle(_ event: TerminalEvent) {
        switch event {
        case .linkHover, .progress: break
        default: outputMark &+= 1
        }
        switch event {
        case .scrolled(let total, let offset, let rows):
            if lastTotal != total {
                if lastTotal != nil { linesChangedAt = Date() }
                lastTotal = total
            }
            ledger.scrolled(total: total, offset: offset, rows: rows)
            flashMap()
        case .commandFinished(let exitCode, let seconds):
            ledger.finished(exitCode: exitCode, seconds: seconds)
            ledger.lastFinished.map { onCommandFinished?($0) }
        case .linkHover(let url):
            if hoveredLink != url { hoveredLink = url }
        case .bell, .notification, .progress:
            break
        }
    }

    /// A command begun in a pane, as Kubernetes hears it (`KubeAmbientContexts`):
    /// set at install (`OvertermFeatures`).
    package static var commandNoticed: [@MainActor (_ title: String, _ cwd: String?) -> Void] {
        FeatureHooks.ensure()
        return commandNoticedStorage
    }
    package nonisolated(unsafe) static var commandNoticedStorage: [@MainActor (_ title: String, _ cwd: String?) -> Void] = []

    /// The shell set its title. With shell integration that is the command
    /// about to run — the only name a command ever gets — except when it
    /// is the directory, which means the prompt came back.
    package func titleChanged(_ title: String, cwd: String?) {
        outputMark &+= 1
        if CommandLedger.isPrompt(title, cwd: cwd) {
            ledger.prompted()
        } else {
            // A title while a command runs is its program's own, not a new
            // command (`CommandLedger.began`): the folder stays the command's.
            if ledger.running == nil { commandFolder = cwd }
            ledger.began(command: title)
            // Terraform printing secrets in clear: the pane keeps no scrollback (5.6 rule 6).
            if TerraformCommandLine.all(in: title).contains(where: \.printsSecrets) { printedTerraformSecrets = true }
            // A kubectl-family command: the files its context comes from are
            // read the first time (KubeAmbientContexts), never per command.
            for hook in Self.commandNoticed { hook(title, cwd) }
        }
    }

    /// A command run here printed what Terraform keeps secret
    /// (`TerraformCommandLine.printsSecrets`): the pane's
    /// `terraformSensitive` reads it.
    package private(set) var printedTerraformSecrets = false

    /// The folder the latest command began in: what a relative
    /// `--kubeconfig ./prod.yaml` in it is relative to.
    package private(set) var commandFolder: String?

    /// The command running, else the last one run: what the header's
    /// Kubernetes warning is about (3.11): a quick `kubectl delete` ends
    /// before anyone reads a header, so what it reached stays said until
    /// the next command.
    package var latestCommand: String? { ledger.blocks.last?.command }

    /// Where the map last asked the viewport to be, while a press on it
    /// lasts. libghostty reports the scroll a frame later, so a drag's
    /// next step counted from the ledger's offset would count the last
    /// step twice and overshoot.
    private var mapOffset: UInt64?

    /// How many rows to scroll for a press on the scroll map `fraction` of
    /// the way down it (TERM-U7): a mark under the pointer puts its
    /// command at the top, a click elsewhere that row, and a drag keeps
    /// the viewport centred under the pointer. Positive is down.
    package func mapScroll(toFraction fraction: Double, dragging: Bool, tolerance: Double = 0) -> Int {
        let target: UInt64
        if dragging {
            target = ledger.offset(centredOn: ledger.row(atFraction: fraction))
        } else if let mark = ledger.block(nearFraction: fraction, tolerance: tolerance) {
            target = ledger.offset(top: mark.startRow)
        } else {
            target = ledger.offset(top: ledger.row(atFraction: fraction))
        }
        let from = mapOffset ?? ledger.offset
        mapOffset = target
        return Int(clamping: Int64(bitPattern: target) - Int64(bitPattern: from))
    }

    /// The press on the map is over: the ledger's offset is the truth again.
    package func mapScrollEnded() { mapOffset = nil }

    /// Shown while the pointer is over the right edge, as a scrollbar is.
    package func hoverMap(_ inside: Bool) {
        hiding?.cancel()
        showMap = inside || NSScroller.preferredScrollerStyle == .legacy
    }

    private func flashMap() {
        guard NSScroller.preferredScrollerStyle != .legacy else { return }
        hiding?.cancel()
        showMap = true
        hiding = Task { [weak self] in
            try? await Task.sleep(for: Self.linger)
            guard !Task.isCancelled else { return }
            self?.showMap = false
        }
    }
}
