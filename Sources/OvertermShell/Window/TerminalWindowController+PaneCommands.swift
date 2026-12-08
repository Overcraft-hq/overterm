import AppKit
import SwiftUI

// MARK: A pane's commands (TERM-N1)

extension TerminalWindowController {
    /// ⇧⌘H, Edit ▸ Commands Run in This Pane…, the pane's menu: what the
    /// focused pane has run (its ledger, up to `CommandLedger.limit`), newest
    /// first, failures filterable — each to jump to, type again, copy, ask
    /// an agent about or put in today's note.
    @objc package func showPaneCommands(_ sender: Any?) {
        guard let tab = store.selected else { return NSSound.beep() }
        showCommands(of: tab.terminal)
    }

    package func showCommands(of pane: TerminalView) {
        let blocks = blocks(of: pane).ledger.blocks
        guard !blocks.isEmpty else {
            NSSound.beep()
            return alert(
                "Nothing run here yet",
                "The list is what this pane's shell said it ran — its shell integration's titles and exit codes. A pane without it keeps none.")
        }
        if let paneCommandsRecorder { return paneCommandsRecorder(blocks) }
        presentSheet { [weak self, weak pane] close in
            PaneCommandsView(
                blocks: blocks,
                act: { action, block in
                    close()
                    guard let self, let pane else { return }
                    self.perform(action, on: block, in: pane)
                },
                onCancel: close)
        }
    }

    /// What a row of the list does.
    package enum PaneCommandAction: Equatable, CaseIterable {
        case jump, rerun, copyOutput, askAgent, toNote
    }

    package func perform(_ action: PaneCommandAction, on block: CommandBlock, in pane: TerminalView) {
        switch action {
        case .jump:
            let ledger = blocks(of: pane).ledger
            guard block.isLocated, let now = ledger.blocks.first(where: { $0.id == block.id }) else { return NSSound.beep() }
            let lines = ledger.lines(toReach: now.startRow)
            if lines != 0 { pane.perform(binding: "scroll_page_lines:\(lines)") }
            window?.makeFirstResponder(pane)
        case .rerun:
            // Typed, never run: the Return is yours (⌘R's rule).
            pane.insertText(block.command)
            window?.makeFirstResponder(pane)
        case .copyOutput:
            guard let text = commandOutput(of: block, in: pane), !text.isEmpty else { return NSSound.beep() }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        case .askAgent:
            guard let tab = tab(containing: pane) else { return }
            // A Terraform-sensitive pane's output never goes: the command and its exit code only.
            let sensitive = terraformSensitive(pane)
            let text = sensitive ? "" : commandOutput(of: block, in: pane).map { PaneCommandList.bounded($0) } ?? ""
            let pinned = pane.kubePin != nil || pane.kubePinLost != nil || sensitive
            let env = pane.kubePodEnv
            let said = sensitive ? PaneCommandList.withheld(block) : text.isEmpty ? "(its output is no longer in the scrollback)" : text
            presentAskAgent(
                text: AskSelection.text(said, kind: tab.kind, pinned: pinned, env: env),
                command: AskSelection.command(block, kind: tab.kind, pinned: pinned, env: env), folder: pane.workingDirectory ?? tab.workingDirectory,
                targets: store.tabs.filter { $0.askableAgent != nil && $0.id != tab.id }, message: PaneCommandList.question(block), subject: "its output")
        case .toNote:
            guard let text = commandOutput(of: block, in: pane), !text.isEmpty else { return NSSound.beep() }
            appendToTodaysNote(text, command: block.command, folder: pane.workingDirectory)
        }
    }

    /// Ask Why on a failed command's header (FLOW-U4): the pane's last
    /// finished command through the list's Ask path — scrubbed on a pod's
    /// or pinned pane; of a Terraform-sensitive pane only the command and
    /// its exit code, nothing of its scrollback; never typed into an
    /// agent's tab at a Terraform ask.
    package func askWhyFailed(in pane: TerminalView) {
        let ledger = blocks(of: pane).ledger
        guard let block = ledger.lastFinished else { return blocks(of: pane).sayNothingRecorded(shellReported: pane.shellReported) }
        perform(.askAgent, on: block, in: pane)
    }

    /// One command's output, out of the pane's text now: the scrollback's
    /// (the screen's for a pane that never scrolled).
    package func commandOutput(of block: CommandBlock, in pane: TerminalView) -> String? {
        guard let whole = pane.scrollbackText ?? pane.visibleText else { return nil }
        return PaneCommandList.outputs(whole, blocks: blocks(of: pane).ledger.blocks)[block.id]
    }
}

/// The list's sheet: a filter, failures only, the rows newest first; the
/// picked row's actions below. ↩ jumps to it, Esc closes.
struct PaneCommandsView: View {
    let blocks: [CommandBlock]
    let act: (TerminalWindowController.PaneCommandAction, CommandBlock) -> Void
    let onCancel: () -> Void
    @State private var filter = ""
    @State private var failuresOnly = false
    @State private var picked: Int?

    private var rows: [CommandBlock] { PaneCommandList.rows(blocks, failuresOnly: failuresOnly, filter: filter) }
    private var current: CommandBlock? { rows.first { $0.id == picked } ?? rows.first { !$0.isRunning } }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Commands Run in This Pane").font(.headline)
            HStack(spacing: 10) {
                TextField("Filter", text: $filter).textFieldStyle(.roundedBorder).frame(maxWidth: 260)
                Toggle("Failures only", isOn: $failuresOnly).toggleStyle(.checkbox)
                Spacer()
                Text(verbatim: "\(blocks.filter(\.failed).count) failed of \(blocks.count)").font(.system(size: 11)).foregroundStyle(.secondary)
            }
            List(selection: $picked) {
                ForEach(rows) { block in
                    HStack(spacing: 8) {
                        Image(systemName: block.isRunning ? "circle.dotted" : block.failed ? "xmark.octagon.fill" : "checkmark.circle")
                            .foregroundStyle(block.failed ? Color.red : Color.secondary).frame(width: 14)
                        Text(verbatim: block.command).font(.system(size: 12, design: .monospaced)).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 6)
                        Text(verbatim: block.detail).font(.system(size: 11, design: .monospaced)).foregroundStyle(block.failed ? Color.red : Color.secondary)
                    }
                    .tag(block.id)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("paneCommands.row.\(block.id)")
                }
            }
            .frame(minHeight: 240)
            .accessibilityIdentifier("paneCommands.list")
            HStack(spacing: 8) {
                button("Jump", .jump, enabled: current?.isLocated == true, help: "Scroll the pane to it — one whose output never scrolled is on screen already")
                    .keyboardShortcut(.defaultAction)
                button("Rerun", .rerun, help: "Type it at the prompt; Return is yours")
                button("Copy Output", .copyOutput, help: "Its output, out of the scrollback")
                button("Ask an Agent About This Output…", .askAgent, help: "Its output to an agent, with the question — shown before it is sent")
                button("To Today's Note", .toNote, help: "Its output under the command, in today's note")
                Spacer()
                Button("Close", action: onCancel).keyboardShortcut(.cancelAction)
            }
        }
        .padding(16)
        .frame(width: 620)
        .accessibilityIdentifier("paneCommands")
    }

    private func button(_ title: String, _ action: TerminalWindowController.PaneCommandAction, enabled: Bool = true, help: String) -> some View {
        Button(title) { if let current { act(action, current) } }
            .disabled(current == nil || current?.isRunning == true || !enabled)
            .help(help)
            .accessibilityIdentifier("paneCommands.\(action)")
    }
}
