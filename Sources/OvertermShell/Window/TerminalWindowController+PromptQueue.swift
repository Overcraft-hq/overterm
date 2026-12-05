import AppKit
import SwiftUI

// MARK: A prompt queue per agent pane (ERA-N4, PromptQueue)

extension TerminalWindowController {
    /// What the queue of `pane` (in `tab`) is decided from now. With the
    /// hooks saying the turn is over and nothing asked, a waiting mark is
    /// only the agent's "waiting for your input" — what the queue answers
    /// —; a Terraform ask's or an MCP write's mark is never that.
    package func promptQueueFacts(_ tab: Tab, _ pane: TerminalView) -> PromptQueue.Facts {
        let hook = agentHook(ofPane: pane)
        var mark = tab.activity.mark
        if mark == .waiting, hook?.phase == .idle, !tab.activity.fromTerraform, !tab.activity.fromMCP { mark = .none }
        return PromptQueue.Facts(
            hook: hook, mark: mark, terraformAsk: terraformAsking(tab), production: pane.kubePin?.isProduction == true, locked: pane.inputLocked)
    }

    /// The pane a tab's queue is for: the one its agent runs in.
    package func promptQueuePane(of tab: Tab) -> TerminalView { tab.askableAgent?.pane ?? tab.terminal }

    /// `text` at the end of `pane`'s queue; false when it can't be kept —
    /// nothing left of it, the queue full, or a pane pinned to production
    /// (#104 rule 4: never written to unwatched).
    @discardableResult
    package func queuePrompt(_ text: String, in pane: TerminalView) -> Bool {
        guard pane.kubePin?.isProduction != true, blocks(of: pane).promptQueue.add(text) else { return false }
        drainPromptQueues()
        return true
    }

    /// Every pane's queue looked at: why each first prompt waits, or —
    /// when nothing holds it — that prompt typed and sent. After every
    /// hook, and on the screen check's round (the turn's settle).
    package func drainPromptQueues(now: Date = Date()) {
        for tab in store.tabs {
            for pane in tab.terminals {
                let blocks = blocks(of: pane)
                guard !blocks.promptQueue.isEmpty else {
                    if blocks.promptQueueHold != nil { blocks.promptQueueHold = nil }
                    continue
                }
                let hold = blocks.promptQueue.hold(promptQueueFacts(tab, pane), now: now)
                if blocks.promptQueueHold != hold { blocks.promptQueueHold = hold }
                guard hold == nil, let item = blocks.promptQueue.take(now: now) else { continue }
                sendQueued(item, tab: tab, pane: pane, blocks: blocks, now: now)
            }
        }
    }

    /// One prompt typed as a paste, Return on its own once it settles —
    /// the checkout checkpointed first, as before any typing into an agent.
    private func sendQueued(_ item: PromptQueue.Item, tab: Tab, pane: TerminalView, blocks: PaneBlocks, now: Date) {
        guard typeAndSend(item.text, tab: tab, pane: pane, now: now) else {
            blocks.promptQueue.putBack(item)
            blocks.promptQueueHold = .locked
            return
        }
        blocks.promptQueueHold = blocks.promptQueue.isEmpty ? nil : .working
    }

    /// `text` typed into `pane` and sent: the checkout checkpointed, a
    /// paste, then Return on its own (a newline in a paste is literal),
    /// the pane working from now until its hooks say the turn ended. False
    /// when the pane took nothing (its input locked).
    @discardableResult
    package func typeAndSend(_ text: String, tab: Tab, pane: TerminalView, now: Date = Date()) -> Bool {
        checkpointBeforePrompt(in: tab, pane: pane)
        guard pane.insertText(text) else { return false }
        agentHookPanes[pane.processTag] = AgentHookPane(phase: .working, since: now)
        Task { @MainActor [weak pane] in
            try? await Task.sleep(for: .milliseconds(300))
            pane?.pressReturn()
        }
        return true
    }

    /// The hooks moved a pane on: its queue looked at now, and again once
    /// a turn's end has settled.
    package func promptQueuesAfterHook() {
        drainPromptQueues()
        DispatchQueue.main.asyncAfter(deadline: .now() + PromptQueue.settle + 0.2) { [weak self] in
            self?.drainPromptQueues()
        }
    }

    /// Edit ▸ Queue a Prompt for This Agent…, and the header's "N queued".
    @objc package func showPromptQueue(_ sender: Any?) {
        guard let tab = store.selected else { return NSSound.beep() }
        showPromptQueue(for: promptQueuePane(of: tab))
    }

    package func showPromptQueue(for pane: TerminalView) {
        guard let theme, let tab = tab(containing: pane) else { return }
        let blocks = blocks(of: pane)
        let agent = (tab.resume(of: pane)?.agent ?? tab.askableAgent?.agent ?? tab.agent)?.name ?? "the agent"
        presentSheet { [weak self] close in
            PromptQueueView(
                blocks: blocks, theme: theme, title: tab.title, agent: agent, production: pane.kubePin?.isProduction == true,
                add: { [weak self] text in self?.queuePrompt(text, in: pane) ?? false },
                changed: { [weak self] in self?.drainPromptQueues() }, close: close)
        }
    }
}

/// The queue's sheet: add a prompt, reorder, remove, pause, clear — and
/// why the first one waits.
package struct PromptQueueView: View {
    @ObservedObject package var blocks: PaneBlocks
    @ObservedObject package var theme: ChromeTheme
    package let title: String
    package let agent: String
    package let production: Bool
    package let add: (String) -> Bool
    package let changed: () -> Void
    package let close: () -> Void
    @State private var draft = ""

    package var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "Queue for \(agent) in \(title)").font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            Text(
                verbatim: production
                    ? PromptQueue.Hold.production.words
                    : "Each prompt is typed and sent when \(agent)'s turn has ended and it asks nothing — never at a question, a failed turn or a Terraform ask."
            )
            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).fixedSize(horizontal: false, vertical: true)
            if !production {
                TextField("Next prompt", text: $draft)
                    .textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(13)))
                    .padding(.horizontal, 10)
                    .frame(height: ChromeMetrics.row(30))
                    .background(RoundedRectangle(cornerRadius: 7).fill(theme.term))
                    .onSubmit(submit)
                    .accessibilityIdentifier("promptQueue.field")
            }
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(blocks.promptQueue.items.enumerated()), id: \.element.id) { index, item in
                    HStack(spacing: 6) {
                        Text(verbatim: "\(index + 1).").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                        Text(verbatim: item.text).font(.system(size: ChromeMetrics.text(12))).lineLimit(2).truncationMode(.tail)
                        Spacer(minLength: 4)
                        iconButton("arrow.up", "Move Up") { blocks.promptQueue.move(item.id, by: -1) }.disabled(index == 0)
                        iconButton("arrow.down", "Move Down") { blocks.promptQueue.move(item.id, by: 1) }
                            .disabled(index == blocks.promptQueue.count - 1)
                        iconButton("xmark", "Remove") {
                            blocks.promptQueue.remove(item.id)
                            changed()
                        }
                    }
                }
            }
            .accessibilityIdentifier("promptQueue.list")
            if let hold = blocks.promptQueueHold, hold != .empty {
                Text(verbatim: hold.words).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                    .accessibilityIdentifier("promptQueue.hold")
            }
            HStack {
                Button(blocks.promptQueue.paused ? "Resume" : "Pause") {
                    blocks.promptQueue.paused.toggle()
                    changed()
                }
                .disabled(blocks.promptQueue.isEmpty)
                Button("Clear") {
                    blocks.promptQueue.clear()
                    changed()
                }
                .disabled(blocks.promptQueue.isEmpty)
                Spacer()
                Button("Done", action: close).keyboardShortcut(.cancelAction)
                if !production {
                    Button("Queue  ↩", action: submit).keyboardShortcut(.defaultAction).disabled(PromptQueue.clean(draft) == nil)
                }
            }
        }
        .padding(14)
        .frame(width: 460)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    private func submit() {
        if add(draft) { draft = "" } else { NSSound.beep() }
    }

    private func iconButton(_ symbol: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10), weight: .semibold)) }
            .buttonStyle(.plain)
            .help(label)
            .accessibilityLabel(label)
    }
}
