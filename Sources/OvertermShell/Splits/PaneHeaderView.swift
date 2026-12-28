import AppKit
import SwiftUI

/// What a pane's header can do. Every action names its own pane, so a
/// button works on the pane you clicked rather than on whichever one
/// happens to have the keyboard.
package struct PaneHeaderActions {
    package var copyOutput: (TerminalView) -> Void
    /// Free… a pill's port, in its pane (docs/design/activity/analysis.md,
    /// 6.12): asked, and checked against the process the census listed —
    /// its owner's Stop for a container's or a forward's.
    package var freePort: (ListeningPort, TerminalView) -> Void
    package var rerun: (TerminalView) -> Void
    package var splitRight: (TerminalView) -> Void
    package var splitDown: (TerminalView) -> Void
    package var zoom: (TerminalView) -> Void
    package var close: (TerminalView) -> Void
    /// Opens its URL where Settings ▸ Browser says (`openLink`): the
    /// browser column, or the default browser.
    package var openPort: (ListeningPort) -> Void
    /// A Kubernetes forward's: the page's Forwards section.
    package var showForwards: () -> Void = {}
    /// Show in Activity (6.12): Listening with the port selected.
    package var showInActivity: (ListeningPort) -> Void = { _ in }
    /// Lock or unlock the pane against typing (TERM-N3).
    package var toggleLock: (TerminalView) -> Void = { _ in }
    /// Mirror Keys off (TERM-N8): the label on every mirrored pane.
    package var stopMirror: () -> Void = {}
    /// Copy the line that starts a hand-started agent with Overterm's
    /// tools (MCP-U5).
    package var copyBridgeLine: (AgentBridgeHint, TerminalView) -> Void = { _, _ in }
    /// Try Again on an agent that wasn't started (`AgentRefusal`).
    package var startAgentAgain: (TerminalView) -> Void = { _ in }
    /// Try Again on a first line that wasn't typed (`FirstLine`).
    package var typeFirstLineAgain: (TerminalView) -> Void = { _ in }
    /// The pane's prompt queue (ERA-N4).
    package var showPromptQueue: (TerminalView) -> Void = { _ in }
    /// New API Request to :N (API-N4): a draft in the API client, its
    /// address the port's.
    package var newAPIRequest: (ListeningPort) -> Void = { _ in }
    /// Ask Why on a failed command (FLOW-U4): the last finished command,
    /// its exit code and its output's end to an agent.
    package var askWhy: (TerminalView) -> Void = { _ in }
    /// Rename Pane: a double-click on the header.
    package var rename: (TerminalView) -> Void = { _ in }
    /// Allow Again on an agent's proposals held after three No's.
    package var allowTaskProposals: (TerminalView) -> Void = { _ in }
    /// What the header has to say changed: with headers shown on hover, the
    /// host keeps one that must be read (`PaneHeaderNeed`).
    package var needs: (TerminalView, PaneHeaderNeed) -> Void = { _, _ in }
}

/// Each chip that must be read says so where it is drawn: the host learns
/// from the header itself, never from a second list of what it may show.
private struct PaneHeaderNeedKey: PreferenceKey {
    static let defaultValue = PaneHeaderNeed.nothing
    static func reduce(value: inout PaneHeaderNeed, nextValue: () -> PaneHeaderNeed) { value = max(value, nextValue()) }
}

extension View {
    /// Shown whatever `appearance.paneHeaders` says about hovering.
    fileprivate func needsHeader(_ need: PaneHeaderNeed = .stays) -> some View { preference(key: PaneHeaderNeedKey.self, value: need) }
}

/// The bar across the top of every terminal pane: what is running here,
/// where, how it is doing, and what it is listening on.
///
/// A terminal says none of that itself — the title bar said it for the
/// whole tab, and a split said nothing at all. The cost is 38 pt a pane,
/// which is the trade: four panes of a 2×2 split can now be told apart,
/// and split, zoom and close stop being keyboard-only.
package struct PaneHeaderView: View {
    @ObservedObject package var tab: Tab
    package let pane: TerminalView
    @ObservedObject package var store: TabStore
    /// What this pane has run — the failure it is showing, if any.
    @ObservedObject package var blocks: PaneBlocks
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    /// The lock: Secure Keyboard Entry protecting this pane (TERM-N7).
    @ObservedObject var secure = SecureKeyboardEntry.shared
    package let actions: PaneHeaderActions

    package init(tab: Tab, pane: TerminalView, store: TabStore, blocks: PaneBlocks, theme: ChromeTheme, actions: PaneHeaderActions) {
        self._tab = ObservedObject(wrappedValue: tab)
        self.pane = pane
        self._store = ObservedObject(wrappedValue: store)
        self._blocks = ObservedObject(wrappedValue: blocks)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
    }

    private var isFocused: Bool { tab.terminal === pane }
    private var isSplit: Bool { tab.terminals.count > 1 }

    /// The pointer is on the header: its controls show, on an unfocused pane too.
    @State private var hovering = false
    private var showsControls: Bool { isFocused || hovering }

    /// The program, then its folder. The pane's own title where it has one —
    /// in a split the panes are different programs, and repeating the tab's
    /// title four times says nothing.
    private var title: PaneTitle {
        let own = isSplit ? pane.title.flatMap { $0.isEmpty ? nil : $0 } : nil
        return PaneTitle(
            name: pane.givenName ?? (own == nil ? tab.customTitle : nil), title: own ?? tab.shellTitle,
            directory: pane.workingDirectory ?? (isSplit ? nil : tab.workingDirectory))
    }

    package var body: some View {
        let title = title
        HStack(spacing: 8) {
            Text(verbatim: title.name)
                .font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                .foregroundStyle(isFocused ? theme.text : theme.text2)
                .lineLimit(1)
                .accessibilityIdentifier("pane.program")
            if let folder = title.folder {
                Text(verbatim: folder)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text3)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(pane.workingDirectory ?? tab.workingDirectory ?? folder)
                    .accessibilityIdentifier("pane.folder")
            }
            if let group = store.group(of: tab) {
                GroupLabel(group: group, theme: theme, folder: title.folder)
            }
            if let pin = pane.kubePin {
                KubePinLabel(pin: pin, theme: theme)
            } else if let lost = pane.kubePinLost {
                KubePinLostLabel(lost: lost)
            }
            KubeRunWarningLabel(blocks: blocks, pin: pane.kubePin, lost: pane.kubePinLost != nil)
            TerraformRunWarningLabel(tag: pane.processTag, pinnedRoot: pane.terraformRoot, agentGuard: pane.terraformAgentGuard)
            KillsNotGuardedLabel(guard: pane.killGuard, policy: pane.policyGuard)
            DiskFullLabel(tag: pane.processTag, theme: theme)
            SandboxLabel(launch: pane.sandbox, agent: tab.resume(of: pane)?.agent ?? tab.agent, theme: theme)
            if let refusal = blocks.sandboxRefusal {
                SandboxRefusalLabel(refusal: refusal, agent: tab.resume(of: pane)?.agent ?? tab.agent)
            }
            if isFocused, secure.protects(pane) {
                Image(systemName: "lock.fill")
                    .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    .foregroundStyle(theme.text2)
                    .help(
                        pane.passwordPrompt
                            ? "Secure Keyboard Entry: the terminal is asking for a password — other apps can't read what you type here"
                            : "Secure Keyboard Entry is on — other apps can't read what you type here"
                    )
                    .accessibilityElement()
                    .accessibilityLabel("Secure Keyboard Entry")
                    .accessibilityIdentifier("pane.secureInput")
            }
            if pane.isMirrored {
                // Says where what is typed here also goes; a click stops it.
                Button {
                    actions.stopMirror()
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "keyboard.badge.ellipsis").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        Text("Mirroring Keys").font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    }
                    .foregroundStyle(SplitHostView.mirrorSwiftUIColor)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(KeyHints.help("Keys typed here go to the other framed panes too — click to stop", command: "splits.mirrorKeys", keys: keys))
                .accessibilityLabel("Mirroring Keys")
                .accessibilityIdentifier("pane.mirroring")
                .needsHeader()
            }
            if let copyMode = pane.copyMode {
                // Says why nothing typed arrives; a click leaves.
                Button {
                    copyMode.press(.leave)
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "text.cursor").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        Text("Copy Mode").font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    }
                    .foregroundStyle(theme.orangeText)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Copy mode: keys move and select here, none reach the shell — click to leave")
                .accessibilityLabel("Copy Mode")
                .accessibilityIdentifier("pane.copyMode")
                .needsHeader()
            }
            if pane.inputLocked {
                // Says why nothing typed arrives; a click unlocks.
                Button {
                    actions.toggleLock(pane)
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "hand.raised.fill").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        Text("Input Locked").font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    }
                    .foregroundStyle(theme.orangeText)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(PaneInputLock.lockedHelp)
                .accessibilityLabel("Input Locked")
                .accessibilityIdentifier("pane.inputLocked")
                .needsHeader()
            }
            if !blocks.promptQueue.isEmpty {
                // What waits for the agent's turn to end, and why the first one waits.
                Button {
                    actions.showPromptQueue(pane)
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: blocks.promptQueue.paused ? "pause.circle" : "text.line.first.and.arrowtriangle.forward")
                            .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        Text(verbatim: Self.queueLabel(blocks)).font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    }
                    .foregroundStyle(theme.text2)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(blocks.promptQueueHold.map { "Prompt queue — \($0.words)" } ?? "Prompt queue")
                .accessibilityLabel(Self.queueLabel(blocks))
                .accessibilityValue(blocks.promptQueueHold?.words ?? "")
                .accessibilityIdentifier("pane.promptQueue")
                .needsHeader()
            }
            if blocks.rendererUnhealthy {
                // libghostty's renderer said it failed (TERM-G9): what shows
                // may be stale until it says it recovered.
                HStack(spacing: 4) {
                    Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    Text("Drawing Failed").font(.system(size: ChromeMetrics.text(11), weight: .medium))
                }
                .foregroundStyle(theme.orangeText)
                .help(PaneBlocks.unhealthy)
                .accessibilityElement(children: .combine)
                .accessibilityLabel(PaneBlocks.unhealthy)
                .accessibilityIdentifier("pane.rendererUnhealthy")
                .needsHeader()
            }
            if let refusal = blocks.refusedStart?.refusal {
                // What it is denied couldn't be written: nothing was started.
                HStack(spacing: 4) {
                    Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        .accessibilityHidden(true)
                    Text(verbatim: refusal.text).font(.system(size: ChromeMetrics.text(11), weight: .medium)).lineLimit(1)
                    Button("Try Again") { actions.startAgentAgain(pane) }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                        .foregroundStyle(theme.accentText)
                        .help("Write it again and start \(refusal.agent.name) in this pane" as String)
                        .accessibilityIdentifier("pane.agentRefusal.retry")
                }
                .foregroundStyle(theme.orangeText)
                .help(refusal.help)
                .accessibilityElement(children: .contain)
                .accessibilityLabel(refusal.text)
                .accessibilityIdentifier("pane.agentRefusal")
                .needsHeader()
            }
            if let line = blocks.untypedLine {
                // Opened to run something, and its shell never showed a prompt.
                HStack(spacing: 4) {
                    Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                        .accessibilityHidden(true)
                    Text(FirstLine.notTyped).font(.system(size: ChromeMetrics.text(11), weight: .medium)).lineLimit(1)
                    Button("Try Again") { actions.typeFirstLineAgain(pane) }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                        .foregroundStyle(theme.accentText)
                        .help("Type it once there is a prompt")
                        .accessibilityIdentifier("pane.untyped.retry")
                    Button {
                        pane.forgetFirstLine()
                    } label: {
                        Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    }
                    .buttonStyle(.plain)
                    .help("Don't type it")
                    .accessibilityLabel("Dismiss")
                }
                .foregroundStyle(theme.orangeText)
                .help(FirstLine.help(line))
                .accessibilityElement(children: .contain)
                .accessibilityLabel(FirstLine.notTyped)
                .accessibilityIdentifier("pane.untyped")
                .needsHeader()
            }
            if let hint = blocks.shownBridgeHint {
                // An agent started by hand gets none of Overterm's tools
                // (MCP-U5): the line that would, to copy — never a restart.
                HStack(spacing: 4) {
                    Image(systemName: "wrench.and.screwdriver").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    Text(verbatim: hint.text).font(.system(size: ChromeMetrics.text(11), weight: .medium)).lineLimit(1)
                    Button("Copy") { actions.copyBridgeLine(hint, pane) }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                        .foregroundStyle(theme.accentText)
                        .help("Copy the line that starts \(hint.agent.name) with Overterm's tools" as String)
                        .accessibilityIdentifier("pane.bridgeHint.copy")
                    Button {
                        blocks.bridgeHintDismissed = hint.identity
                    } label: {
                        Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                    }
                    .buttonStyle(.plain)
                    .help("Don't say it again for this run")
                    .accessibilityLabel("Dismiss")
                }
                .foregroundStyle(theme.text2)
                .help(hint.help)
                .accessibilityElement(children: .contain)
                .accessibilityLabel(hint.text)
                .accessibilityIdentifier("pane.bridgeHint")
                .needsHeader()
            }
            if blocks.taskProposalsHeld {
                // Three of its agent's proposed tasks declined: none is asked until this is pressed.
                HStack(spacing: 4) {
                    Image(systemName: "hand.raised").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).accessibilityHidden(true)
                    Text("Tasks held").font(.system(size: ChromeMetrics.text(11), weight: .medium)).lineLimit(1)
                    Button("Allow Again") { actions.allowTaskProposals(pane) }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                        .foregroundStyle(theme.accentText)
                        .fixedSize()
                        .accessibilityIdentifier("pane.tasksHeld.allow")
                }
                .foregroundStyle(theme.text2)
                .help("You declined three tasks this pane’s agent proposed, so it can’t propose more until you allow it again")
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Tasks held")
                .accessibilityIdentifier("pane.tasksHeld")
                .needsHeader()
            }
            Spacer(minLength: 4)
            if let link = blocks.hoveredLink {
                // Where the pointer is, since libghostty gives no rectangle
                // to anchor a popover to — and one placed at the pointer
                // would fight selecting the text it is over.
                HStack(spacing: 6) {
                    Image(systemName: "link").font(.system(size: ChromeMetrics.text(10)))
                    Text(link).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).lineLimit(1).truncationMode(.head)
                    Text("⌘-click to open").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                .foregroundStyle(theme.accentText)
                .layoutPriority(1)
            } else if let word = blocks.clipboardWord {
                // A clipboard request this pane made out of sight (TERM-U13).
                HStack(spacing: 5) {
                    Image(systemName: word.held ? "doc.on.clipboard" : "hand.raised").font(
                        .system(size: ChromeMetrics.text(10), weight: .semibold))
                    Text(verbatim: word.text).font(.system(size: ChromeMetrics.text(11.5))).lineLimit(1).truncationMode(.middle)
                }
                .foregroundStyle(theme.orangeText)
                .layoutPriority(1)
                .help(
                    word.held
                        ? "A program here asked about the clipboard while you were elsewhere. It waits for your answer until you look at this tab"
                        : "Nothing was read or written: nobody was looking when it asked"
                )
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("pane.clipboard")
                .needsHeader(.shows)
            } else if let keys = blocks.pendingKeys {
                // A multi-key binding's first key was pressed (TERM-G9): the
                // terminal waits for the next one instead of typing it.
                HStack(spacing: 5) {
                    Image(systemName: "keyboard").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    Text(verbatim: PaneBlocks.waiting(for: keys)).font(.system(size: ChromeMetrics.text(11.5))).lineLimit(1).truncationMode(.middle)
                }
                .foregroundStyle(theme.accentText)
                .layoutPriority(1)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("pane.keySequence")
                .needsHeader(.shows)
            } else if let notice = blocks.notice {
                // What ⇧⌘C or ⌘R just did, or why they did nothing (TERM-U6).
                HStack(spacing: 5) {
                    Image(systemName: notice.done ? "checkmark" : "exclamationmark.circle").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    Text(verbatim: notice.text).font(.system(size: ChromeMetrics.text(11.5))).lineLimit(1).truncationMode(.middle)
                }
                .foregroundStyle(notice.done ? theme.greenText : theme.orangeText)
                .layoutPriority(1)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("pane.notice")
                .needsHeader(.shows)
            } else if let failure = blocks.ledger.lastFinished, failure.failed, blocks.ledger.running == nil {
                failed(failure)
            } else if tab.statusTerminal === pane {
                // The pane that raised the mark says it; else the focused one (TERM-U8).
                status
            }
            // This pane's own servers. A checkout's compose stack isn't any
            // pane's: on every header of every tab in the checkout, it said
            // a pane listened where nothing in it did (Tab Info, the Docker
            // page and the browser still list them). A Kubernetes forward
            // is the tab's, asked from it: its pill stays.
            let pills = tab.ports(of: pane) + tab.forwardPorts
            let freeing = tab.portFreeing(of: pane)
            // At most three; past that two and a "+N" listing the rest
            // (ACT-U10): a narrow split's header stays one line.
            let split = PanePills.split(pills, freeing: freeing)
            ForEach(split.shown) { port in
                PortPill(
                    port: port, pane: pane, freeing: freeing.first { $0.port == port.port && $0.proto == port.proto }, theme: theme,
                    actions: actions)
            }
            if !split.more.isEmpty {
                MorePortsPill(ports: split.more, pane: pane, theme: theme, actions: actions)
            }
            // A port freed from here whose pill has gone: said, then gone.
            ForEach(freeing.filter { freed in !pills.contains { $0.port == freed.port && $0.proto == freed.proto } }, id: \.self) { freed in
                FreedPortLabel(freeing: freed, theme: theme)
            }
            HStack(spacing: 0) {
                button("rectangle.split.2x1", KeyHints.help("Split Right", command: "splits.right", keys: keys), id: "pane.splitRight") {
                    actions.splitRight(pane)
                }
                button("rectangle.split.1x2", KeyHints.help("Split Down", command: "splits.down", keys: keys)) { actions.splitDown(pane) }
                button(
                    tab.zoomed === pane ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                    KeyHints.help("Zoom Pane", command: "splits.zoom", keys: keys)
                ) { actions.zoom(pane) }
                button(
                    pane.inputLocked ? "hand.raised.fill" : "hand.raised",
                    pane.inputLocked
                        ? "Unlock Pane Input"
                        : KeyHints.help("Lock Pane Input — against typing by accident", command: "splits.lockInput", keys: keys),
                    id: "pane.lockInput"
                ) { actions.toggleLock(pane) }
                button("xmark", KeyHints.help("Close", command: "tabs.close", keys: keys)) { actions.close(pane) }
            }
            // Drawn clear, not taken out: they keep their place, so nothing
            // shifts when they come, and VoiceOver finds them on every pane
            // (SwiftUI drops what is at opacity 0 from accessibility).
            .foregroundStyle(showsControls ? theme.text2 : Color.clear)
        }
        .padding(.leading, 12)
        .padding(.trailing, 6)
        .frame(height: SplitHostView.headerHeight)
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { actions.rename(pane) }
        .onHover { hovering = $0 }
        .onPreferenceChange(PaneHeaderNeedKey.self) { [needs = actions.needs, weak pane] need in
            MainActor.assumeIsolated { if let pane { needs(pane, need) } }
        }
        .background(theme.card)
        .overlay(alignment: .bottom) {
            // A pane pinned to production carries the page's red band from the start.
            if pane.kubePin?.isProduction == true {
                Rectangle().fill(KubernetesPageView.production).frame(height: 3)
                    .accessibilityElement()
                    .accessibilityLabel("Production")
                    .accessibilityIdentifier("pane.productionBand")
            } else {
                Rectangle().fill(theme.border).frame(height: 1)
            }
        }
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    /// The last command failed. The ring in the grid says *where*; this
    /// says what, and is where the three things you then want live —
    /// pinned, rather than hanging off the output, which scrolls away.
    private func failed(_ block: CommandBlock) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "xmark.circle.fill").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed)
            Text(block.command)
                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(theme.text2)
            Text(block.detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed)
            smallButton("Copy output") { actions.copyOutput(pane) }
            smallButton(KeyHints.text("Rerun %@", command: "terminal.rerun", keys: keys) ?? "Rerun") { actions.rerun(pane) }
            // FLOW-U4: the command, its exit code and its output's end to an
            // agent — the question shown before it is sent.
            Button {
                actions.askWhy(pane)
            } label: {
                Label("Ask Why", systemImage: "sparkles")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .padding(.horizontal, 8)
                    .frame(height: ChromeMetrics.row(24))
                    .background(RoundedRectangle(cornerRadius: 5).fill(theme.rowSel))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text2)
            .help("Ask an agent why it failed: the command, its exit code and its output's last lines")
            .accessibilityIdentifier("pane.failed.askWhy")
        }
        .layoutPriority(1)
    }

    private func smallButton(_ title: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: ChromeMetrics.text(11)))
                .padding(.horizontal, 8)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 5).fill(theme.rowSel))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.text2)
    }

    /// The one thing the tab strip's badge cannot say in a word: what the
    /// mark is *about*.
    @ViewBuilder private var status: some View {
        switch tab.activity.mark {
        case .waiting:
            pill(tab.activity.note ?? "Waiting for you", theme.orangeText, theme.attnBg)
        case .failed:
            Text(tab.activity.note ?? "Failed").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed)
        case .done:
            Text(tab.activity.note ?? "Finished").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.greenText)
        case .none:
            if tab.activity.isWorking {
                Text("Working").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
            }
        }
    }

    private func pill(_ text: String, _ foreground: Color, _ background: Color) -> some View {
        Text(text)
            .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
            .foregroundStyle(foreground)
            .lineLimit(1)
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(22))
            .background(Capsule().fill(background))
    }

    private func button(_ symbol: String, _ help: String, id: String? = nil, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: ChromeMetrics.text(11)))
                .frame(width: 28, height: 26)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityIdentifier(id ?? "")
    }
}

/// The island this pane's tab is in. Its own view so a rename reaches the
/// header: the group is an object of its own, not part of the tab.
private struct GroupLabel: View {
    @ObservedObject var group: TabGroup
    @ObservedObject var theme: ChromeTheme
    /// The folder already said: a group is usually its checkout's name.
    var folder: String?

    var body: some View {
        if group.name != folder {
            Text(verbatim: group.name)
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text3)
                .lineLimit(1)
        }
    }
}

/// A port something in this pane's tree is listening on, and what you
/// usually want to do about it.
///
/// No preview of the page, which the design shows: rendering it would
/// mean a WebView per pill for a thumbnail. The process and its pid say
/// which of two servers this is, which is the question the thumbnail was
/// answering.
private struct PortPill: View {
    let port: ListeningPort
    let pane: TerminalView
    /// Freed from here, and watched (`PortFreeing`).
    let freeing: PortFreeing?
    @ObservedObject var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    let actions: PaneHeaderActions
    @State private var hovering = false
    @State private var showing = false

    var body: some View {
        Button {
            // ⌘-click opens it at once (ACT-U9); a click asks what to do.
            if NSEvent.modifierFlags.contains(.command), port.url != nil {
                actions.openPort(port)
            } else {
                showing.toggle()
            }
        } label: {
            HStack(spacing: 5) {
                if let forward = port.forward {
                    Image(systemName: "arrow.left.arrow.right").font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                    // The pod it is pinned to: a Service's forward moves with its pods.
                    Text(verbatim: ":\(port.port) → \(forward.pod ?? forward.target)")
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                } else {
                    Circle().fill(TabStatusStyle.done).frame(width: 6, height: 6)
                    Text(verbatim: ":\(port.port)")
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                }
            }
            .foregroundStyle(tint)
            .padding(.horizontal, 9)
            .frame(height: ChromeMetrics.row(24))
            .frame(maxWidth: port.forward == nil ? nil : 240)
            .background(Capsule().fill(fill.opacity(hovering ? 0.26 : 0.16)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(help)
        .accessibilityIdentifier("pill.\(port.proto).\(port.port)")
        .popover(isPresented: $showing, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 6) {
                    // Where it listens: 127.0.0.1, [::1] or the one address
                    // it is bound to, localhost only where both families do.
                    Text(verbatim: port.endpoint)
                        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        .foregroundStyle(theme.text)
                    Text(verbatim: origin)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.text3)
                }
                if let forward = port.forward {
                    Text(verbatim: "\(forward.target) in \(forward.context) · \(forward.namespace) — \(forward.state)")
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(forward.production ? KubernetesPageView.production : theme.text2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack(spacing: 6) {
                    // A link-local address has no URL to open (it needs a
                    // zone id): its address is copied only.
                    if port.url != nil {
                        action("Open", filled: true) {
                            showing = false
                            // Settings ▸ Browser decides where: the window's
                            // `openLink`, as Tab Info's links go.
                            actions.openPort(port)
                        }
                    }
                    action(port.url == nil ? "Copy Address" : "Copy URL") {
                        showing = false
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(port.url?.absoluteString ?? port.endpoint, forType: .string)
                    }
                    if port.forward != nil {
                        action("Kubernetes") {
                            showing = false
                            actions.showForwards()
                        }
                        action("Stop…") {
                            showing = false
                            actions.freePort(port, pane)
                        }
                    } else {
                        // Asked, and checked: Interrupt, Stop or the
                        // owner's own verb, as the class table says.
                        action("Free…") {
                            showing = false
                            actions.freePort(port, pane)
                        }
                    }
                }
                if Settings.shared.apiEnabled, let url = port.url, ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
                    Button {
                        showing = false
                        actions.newAPIRequest(port)
                    } label: {
                        Label("New API Request to :\(port.port)" as String, systemImage: "arrow.left.arrow.right")
                    }
                    .buttonStyle(.link).font(.system(size: ChromeMetrics.text(11.5)))
                    .help("A new, unsaved request in the API client, its address this port's")
                    .accessibilityIdentifier("pill.newAPIRequest")
                }
                if Settings.shared.activityEnabled {
                    Button {
                        showing = false
                        actions.showInActivity(port)
                    } label: {
                        Label("Show in Activity", systemImage: "gauge.with.dots.needle.33percent")
                    }
                    .buttonStyle(.link).font(.system(size: ChromeMetrics.text(11.5)))
                    .help(KeyHints.help("Listening with this port selected: who holds it, and whose it is", command: "activity.page", keys: keys))
                    .accessibilityIdentifier("pill.showInActivity")
                }
                if let freeing {
                    Text(verbatim: freeing.label)
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(theme.orangeText)
                }
            }
            .padding(12)
            .frame(width: 280)
            .environment(\.colorScheme, theme.isDark ? .dark : .light)
        }
    }

    private var tint: Color {
        if freeing != nil { return theme.orangeText }
        guard let forward = port.forward else { return theme.greenText }
        return forward.forwarding ? theme.accentText : theme.orangeText
    }

    private var fill: Color {
        guard let forward = port.forward else { return TabStatusStyle.done }
        return forward.forwarding ? TabStatusStyle.working : TabStatusStyle.waiting
    }

    private var origin: String {
        if let forward = port.forward { return forward.forwarding ? "· kubectl · pid \(port.pid)" : "· kubectl, restarting" }
        return "· \(port.process) · pid \(port.pid)"
    }

    private var help: String {
        if let freeing { return freeing.label }
        let opens = port.url == nil ? "" : " — ⌘-click opens it"
        if let forward = port.forward {
            return "kubectl port-forward \(forward.target) → pod \(forward.pod ?? "…") in \(forward.context)/\(forward.namespace): \(forward.state)" + opens
        }
        return "\(port.process) is listening on \(port.endpoint) · \(port.reach)" + opens
    }

    private func action(_ title: String, filled: Bool = false, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            Text(title)
                .font(.system(size: ChromeMetrics.text(12), weight: filled ? .semibold : .regular))
                .frame(maxWidth: .infinity)
                .frame(height: ChromeMetrics.row(26))
                .background(RoundedRectangle(cornerRadius: 6).fill(filled ? TabStatusStyle.working : theme.iconBg))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(filled ? Color.white : theme.text)
    }
}

/// The pills past the header's three (ACT-U10): "+N", whose popover lists
/// each port with Open, its Free… or Stop…, and Show in Activity — the
/// same actions as its own pill's.
private struct MorePortsPill: View {
    let ports: [ListeningPort]
    let pane: TerminalView
    @ObservedObject var theme: ChromeTheme
    let actions: PaneHeaderActions
    @State private var showing = false

    var body: some View {
        Button {
            showing.toggle()
        } label: {
            Text(verbatim: PanePills.moreTitle(ports))
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                .foregroundStyle(theme.text2)
                .padding(.horizontal, 9)
                .frame(height: ChromeMetrics.row(24))
                .background(Capsule().fill(theme.iconBg))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .help(ports.map { ":\($0.port)" }.joined(separator: " ") + " — more of this pane's servers")
        .accessibilityLabel(Text(verbatim: "\(ports.count) more servers"))
        .accessibilityIdentifier("pill.more")
        .popover(isPresented: $showing, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(ports) { port in
                    HStack(spacing: 8) {
                        Text(verbatim: PanePills.choiceTitle(port))
                            .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                            .foregroundStyle(theme.text)
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Spacer(minLength: 8)
                        if port.url != nil {
                            Button("Open") {
                                showing = false
                                actions.openPort(port)
                            }
                            .controlSize(.small)
                        }
                        Button(port.forward == nil ? "Free…" : "Stop…") {
                            showing = false
                            actions.freePort(port, pane)
                        }
                        .controlSize(.small)
                        if Settings.shared.activityEnabled {
                            Button {
                                showing = false
                                actions.showInActivity(port)
                            } label: {
                                Image(systemName: "gauge.with.dots.needle.33percent")
                            }
                            .buttonStyle(.plain)
                            .help("Show in Activity")
                            .accessibilityLabel("Show in Activity")
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("pill.more.\(port.proto).\(port.port)")
                }
            }
            .padding(12)
            .frame(width: 360)
            .environment(\.colorScheme, theme.isDark ? .dark : .light)
        }
    }
}

/// A port this pane's pill freed, after its pill has gone: ":3000 is
/// free", for a few seconds (`PortFreeing`).
private struct FreedPortLabel: View {
    let freeing: PortFreeing
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: freeing.state == .free ? "checkmark" : "exclamationmark.triangle")
                .font(.system(size: ChromeMetrics.text(9), weight: .semibold))
            Text(verbatim: freeing.label).font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
        }
        .foregroundStyle(freeing.state == .free ? theme.greenText : theme.orangeText)
        .padding(.horizontal, 9)
        .frame(height: ChromeMetrics.row(24))
        .background(Capsule().fill(theme.iconBg))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("pane.portFreed")
    }
}

/// The context a pinned pane's plain `kubectl` reaches (Terminal in this
/// context): `⎈ fake-dev · shop`, and on production white on the page's red.
private struct KubePinLabel: View {
    let pin: KubeTerminalPin
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: 4) {
            if pin.isProduction { Image(systemName: "exclamationmark.octagon.fill").font(.system(size: ChromeMetrics.text(10))) }
            Text(verbatim: pin.isProduction ? "PRODUCTION " + pin.label : pin.label)
                .font(.system(size: ChromeMetrics.text(11), weight: pin.isProduction ? .semibold : .medium, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .foregroundStyle(pin.isProduction ? Color.white : theme.text2)
        .padding(.horizontal, 7)
        .frame(height: 20)
        .background(RoundedRectangle(cornerRadius: 5).fill(pin.isProduction ? KubernetesPageView.production : theme.rowSel))
        .help(pin.help)
        .accessibilityIdentifier("pane.kubeContext")
        .needsHeader()
        // Onboarding T2: a pane pinned to production says so here, and
        // `KubeRunWarningLabel` leaves a pin's warning to this label.
        .onAppear {
            if pin.isProduction { Start.shared.note(.productionPane(.kubernetes(context: pin.displayName))) }
        }
    }
}

/// A pane whose saved pin couldn't be restored: its kubectl reaches no
/// cluster (`KubeTerminalLost`), and it says so, in the page's red.
private struct KubePinLostLabel: View {
    let lost: KubeTerminalLost

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10)))
            Text(verbatim: lost.label)
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .foregroundStyle(Color.white)
        .padding(.horizontal, 7)
        .frame(height: 20)
        .background(RoundedRectangle(cornerRadius: 5).fill(KubernetesPageView.production))
        .help(lost.help)
        .accessibilityIdentifier("pane.kubePinLost")
        .needsHeader()
    }
}

/// A kubectl-family command in this pane reaches production (3.11): what
/// it runs, else ran last, against what Overterm can know of its context —
/// `⎈ acme-prod` in the page's red, "probably" when only the kubeconfig's
/// current context says so (`KubePaneWarning`).
extension PaneHeaderView {
    /// "2 queued", or "2 queued, next 09:00" when every prompt left waits
    /// for its time (#61, scheduled sends).
    package static func queueLabel(_ blocks: PaneBlocks, now: Date = Date()) -> String {
        let count = "\(blocks.promptQueue.count) queued"
        guard case .scheduled(let at) = blocks.promptQueueHold else { return count }
        return "\(count), next \(PromptQueue.when(at, now: now))"
    }
}

package struct KubeRunWarningLabel: View {
    @ObservedObject package var blocks: PaneBlocks
    package let pin: KubeTerminalPin?
    package let lost: Bool
    @ObservedObject package var ambient: KubeAmbientContexts = .shared

    package var body: some View {
        if let warning = ambient.warning(command: blocks.latestCommand, cwd: blocks.commandFolder, pin: pin, lost: lost),
            warning.shown
        {
            HStack(spacing: 4) {
                Image(systemName: "exclamationmark.octagon.fill").font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: warning.label)
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .foregroundStyle(Color.white)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .background(RoundedRectangle(cornerRadius: 5).fill(KubernetesPageView.production.opacity(warning.probably ? 0.8 : 1)))
            .help(warning.help)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("pane.kubeWarning")
            .needsHeader()
            // Onboarding T2: the first pane whose header says production.
            .onAppear { Start.shared.note(.productionPane(.kubernetes(context: warning.displayName))) }
        }
    }
}

/// An agent started here with no way to deny what Overterm denies at
/// launch — mass process kills (ACT-N3, `AgentKillGuard`) and the policy
/// profiles (ERA-N6, `AgentPolicy`): Codex, pi — said for as long as the
/// pane lives, one chip for both.
/// The pane's agent in its own sandbox (`AgentSandbox`, Decision Y13):
/// what it is in, made from the launch — loopback open or closed (Y6),
/// builds outside in a macOS project (Y12) —, the rest in its help. An
/// agent asked for one that has none says "no sandbox".
package struct SandboxLabel: View {
    package let launch: AgentSandbox.Launch
    package var agent: Agent?
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        if let said = AgentSandbox.said(launch, agent: agent) {
            let contained = if case .contained = launch { true } else { false }
            let colour: Color = if case .sandboxed = launch { theme.text2 } else if contained { theme.text2 } else { TerraformPanelView.remote }
            HStack(spacing: 3) {
                Image(systemName: contained ? "shippingbox" : "shield.lefthalf.filled").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).accessibilityHidden(true)
                Text(verbatim: said.text).font(.system(size: ChromeMetrics.text(10), weight: .medium))
            }
            .foregroundStyle(colour)
            .padding(.horizontal, 5)
            .frame(height: 16)
            .background(RoundedRectangle(cornerRadius: 4).stroke(colour.opacity(0.6)))
            .lineLimit(1)
            .fixedSize()
            .help(said.help)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(said.text)
            .accessibilityIdentifier("pane.sandbox")
            .needsHeader()
        }
    }
}

/// What failed because of the sandbox (stage 2, `AgentSandbox.Refusal`):
/// the last refused command and how many so far, the line in its help.
package struct SandboxRefusalLabel: View {
    package let refusal: AgentSandbox.Refusal
    package var agent: Agent?

    package var body: some View {
        HStack(spacing: 3) {
            Image(systemName: "hand.raised.fill").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).accessibilityHidden(true)
            Text(verbatim: refusal.text).font(.system(size: ChromeMetrics.text(10), weight: .medium))
        }
        .foregroundStyle(TerraformPanelView.remote)
        .padding(.horizontal, 5)
        .frame(height: 16)
        .background(RoundedRectangle(cornerRadius: 4).stroke(TerraformPanelView.remote.opacity(0.6)))
        .lineLimit(1)
        .fixedSize()
        .help(refusal.help(agent: agent))
        .accessibilityElement(children: .combine)
        .accessibilityLabel(refusal.text)
        .accessibilityIdentifier("pane.sandboxRefusal")
        .needsHeader()
    }
}

package struct KillsNotGuardedLabel: View {
    package let `guard`: AgentKillGuard.Launch
    package var policy: AgentPolicy.Launch = .none

    /// The chip's words and its help; nil when everything was guarded.
    package static func said(kills: AgentKillGuard.Launch, policy: AgentPolicy.Launch) -> (text: String, help: String)? {
        var notes: [String] = []
        if case .notGuarded(let why) = kills { notes.append(why) }
        if case .notGuarded(let why, _) = policy { notes.append(why) }
        guard !notes.isEmpty else { return nil }
        let policyToo: Bool = if case .notGuarded = policy { true } else { false }
        return (policyToo ? "not guarded" : "kills not guarded", notes.joined(separator: ". ") + ". " + AgentPolicy.seatBelt)
    }

    package var body: some View {
        if let said = Self.said(kills: `guard`, policy: policy) {
            Text(verbatim: said.text)
                .font(.system(size: ChromeMetrics.text(10), weight: .medium))
                .foregroundStyle(TerraformPanelView.remote)
                .padding(.horizontal, 5)
                .frame(height: 16)
                .background(RoundedRectangle(cornerRadius: 4).stroke(TerraformPanelView.remote.opacity(0.6)))
                .lineLimit(1)
                .fixedSize()
                .help(said.help)
                .accessibilityIdentifier("pane.killsNotGuarded")
                .needsHeader()
        }
    }
}

/// Terraform runs in this pane, anywhere in its tree — an agent's own
/// commands included (analysis 3.2): the root, workspace, backend and
/// operation, white on red on production; amber when `TF_WORKSPACE` or
/// `TF_DATA_DIR` in its environment decides silently. A pane opened as
/// Terminal in this root says its root while nothing runs.
/// "disk full — 180 MB" (disk design 6.9): this pane's command failed for
/// want of space; gone when the volume has room again (`DiskLowWatch`).
/// Pressed, the Disk page's Tools — what could go.
package struct DiskFullLabel: View {
    package let tag: String
    @ObservedObject package var theme: ChromeTheme
    @ObservedObject package var marks: DiskPaneMarks = .shared
    /// The window's Show in Disk, set by the window.
    package nonisolated(unsafe) static var showInDisk: (@MainActor () -> Void)?

    package var body: some View {
        if let mark = marks.marks[tag] {
            Button {
                DiskFullLabel.showInDisk?()
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "externaldrive.badge.exclamationmark").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    Text(verbatim: mark.label).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).lineLimit(1)
                }
                .foregroundStyle(theme.orangeText)
                .padding(.horizontal, 7)
                .frame(height: 20)
                .background(RoundedRectangle(cornerRadius: 5).fill(theme.orangeText.opacity(0.16)))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .fixedSize()
            .help("A command here failed for want of space — the Disk page shows what could go; nothing is cleaned on its own")
            .accessibilityLabel(Text(verbatim: mark.label))
            .accessibilityIdentifier("pane.diskFull")
            .needsHeader()
        }
    }
}

package struct TerraformRunWarningLabel: View {
    package let tag: String
    package let pinnedRoot: String?
    /// How the agent started here was guarded (3.4): "not guarded" said beside a warning.
    package var agentGuard: TerraformAgentGuard.Launch = .none
    @ObservedObject package var monitor: TerraformPaneMonitor = .shared

    private var notGuarded: String? { if case .notGuarded(let why) = agentGuard { why } else { nil } }

    package var body: some View {
        HStack(spacing: 6) {
            said
            // An agent with no deny flag in a checkout with a production
            // root (3.4): said for as long as it runs, not only at an ask.
            if let notGuarded {
                Text(verbatim: "terraform writes not guarded")
                    .font(.system(size: ChromeMetrics.text(10), weight: .medium))
                    .foregroundStyle(TerraformPanelView.remote)
                    .padding(.horizontal, 5)
                    .frame(height: 16)
                    .background(RoundedRectangle(cornerRadius: 4).stroke(TerraformPanelView.remote.opacity(0.6)))
                    .lineLimit(1)
                    .fixedSize()
                    .help(notGuarded)
                    .accessibilityIdentifier("pane.terraformNotGuarded")
                    .needsHeader()
            }
        }
    }

    @ViewBuilder private var said: some View {
        if let shutting = monitor.shutting[tag] {
            // Interrupted by a close (4.8): Terraform stops gracefully, then a notice offers to close.
            HStack(spacing: 4) {
                ProgressView().controlSize(.mini)
                Text(verbatim: shutting).font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced)).lineLimit(1)
            }
            .foregroundStyle(TerraformPanelView.remote)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .background(RoundedRectangle(cornerRadius: 5).fill(TerraformPanelView.remote.opacity(0.18)))
            .accessibilityElement(children: .combine)
            .accessibilityLabel(Text(verbatim: shutting))
            .accessibilityIdentifier("pane.terraformShuttingDown")
            .needsHeader()
        } else if let ask = monitor.asks[tag] {
            // The ask before anyone answers (3.3): said, never answered here.
            HStack(spacing: 4) {
                Image(systemName: "exclamationmark.octagon.fill").font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: "⛰ " + ask.summary + (notGuarded == nil ? "" : " · agent not guarded"))
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .foregroundStyle(ask.isProduction ? Color.white : Color.primary)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .background(RoundedRectangle(cornerRadius: 5).fill(ask.isProduction ? TerraformPanelView.production : TerraformPanelView.remote.opacity(0.35)))
            .help(ask.preview.joined(separator: "\n") + (notGuarded.map { "\n" + $0 } ?? ""))
            .accessibilityElement(children: .combine)
            .accessibilityLabel(Text(verbatim: ask.summary))
            .accessibilityIdentifier("pane.terraformAsk")
            .needsHeader()
        } else if let warning = monitor.warnings[tag] {
            HStack(spacing: 4) {
                Image(systemName: warning.isProduction ? "exclamationmark.octagon.fill" : "square.stack.3d.up")
                    .font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: warning.isProduction ? warning.label + "  PRODUCTION" : warning.label)
                    .font(.system(size: ChromeMetrics.text(11), weight: warning.isProduction ? .semibold : .medium, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
                if warning.inheritedWorkspace != nil || warning.inheritedDataDir {
                    Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(warning.isProduction ? Color.white : TerraformPanelView.remote)
                }
            }
            .foregroundStyle(warning.isProduction ? Color.white : Color.primary)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .background(
                RoundedRectangle(cornerRadius: 5).fill(
                    warning.isProduction
                        ? TerraformPanelView.production.opacity(warning.probably ? 0.8 : 1)
                        : (warning.inheritedWorkspace != nil || warning.inheritedDataDir ? TerraformPanelView.remote.opacity(0.25) : Color.gray.opacity(0.18)))
            )
            .help(warning.help + (notGuarded.map { "\n" + $0 } ?? ""))
            .accessibilityElement(children: .combine)
            .accessibilityLabel(Text(verbatim: warning.isProduction ? warning.label + " PRODUCTION" : warning.label))
            .accessibilityIdentifier("pane.terraformWarning")
            .needsHeader()
            // Onboarding T2: the first pane whose header says production.
            .background {
                if warning.isProduction {
                    Color.clear.onAppear { Start.shared.note(.productionPane(.terraform(root: warning.root))) }
                }
            }
        } else if let pinnedRoot {
            Text(verbatim: "⛰ " + pinnedRoot)
                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(.secondary)
                .help("Terminal in this root: its terraform selects the workspace the root's .terraform/environment says.")
                .accessibilityIdentifier("pane.terraformRoot")
        }
    }
}
