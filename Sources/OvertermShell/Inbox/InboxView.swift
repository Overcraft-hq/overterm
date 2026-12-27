import AppKit
import SwiftUI

/// What the inbox can do to an entry.
package struct InboxActions {
    /// Type a choice's key and Return into that tab's agent.
    package var answer: (Tab.ID, AgentPrompt.Choice) -> Void
    /// A reply in words, typed into the asking pane with Return (AGT-N4);
    /// whether it was.
    package var reply: (Tab.ID, String) -> Bool = { _, _ in false }
    package var open: (Tab.ID) -> Void
    /// Ask Why on a cluster's mark (KubeAttention): the brief to the tab's agent.
    package var askWhy: (Tab.ID) -> Void = { _ in }
    /// Show on a Left Behind note: Activity's Left Behind for the tab.
    package var showLeftBehind: (Tab.ID) -> Void = { _ in }
    /// Show in Disk on a disk-full mark (disk 6.9): the Disk page's Tools.
    package var showInDisk: (Tab.ID) -> Void = { _ in }
    /// A CI card's Show Log: the pull request in the pane, the failed logs open.
    package var showCILog: (Tab.ID) -> Void = { _ in }
    /// A CI card's Ask an Agent to Fix It: the brief typed into the tab's agent, not sent.
    package var fixCI: (Tab.ID) -> Void = { _ in }
    /// Dismiss (X): a finished or failed entry let go of without going to its tab (AGT-U6).
    package var dismiss: (Tab.ID) -> Void = { _ in }
    /// Clear Finished: every entry Dismiss could let go of (AGT-U6).
    package var clearFinished: () -> Void = {}
    package var close: () -> Void
}

/// The column of everything waiting on you.
package struct InboxView: View {
    @ObservedObject package var model: InboxModel
    @ObservedObject package var theme: ChromeTheme
    /// So the header and the empty state follow a rebound key (DISC-N3).
    @ObservedObject var keys = Keybindings.shared
    package let actions: InboxActions

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Inbox").font(.system(size: ChromeMetrics.text(13), weight: .bold)).foregroundStyle(theme.text)
                Spacer()
                if !model.finished.isEmpty {
                    // Every finished or failed entry let go of at once (AGT-U6).
                    Button("Clear Finished", action: actions.clearFinished)
                        .controlSize(.small)
                        .accessibilityIdentifier("inbox.clearFinished")
                }
            }
            .padding(.horizontal, 4)
            .padding(.top, 2)
            // Every key the Inbox takes, and how to give it the keyboard (AGT-U1, AGT-U2).
            VStack(alignment: .leading, spacing: 2) {
                ForEach(
                    InboxModel.keyLegend(focus: KeyHints.key("columns.inbox", keys: keys), close: KeyHints.key("inbox.show", keys: keys)), id: \.self
                ) { line in
                    Text(verbatim: line).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
            }
            .padding(.horizontal, 4)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("inbox.keys")

            if model.isEmpty {
                Spacer()
                Text("Nothing is waiting for you")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text3)
                    .frame(maxWidth: .infinity)
                // What lands here, and the way to it (onboarding 7.5).
                Text(EmptyStates.inbox)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text3)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity)
                    .accessibilityIdentifier("inbox.emptyText")
                KeyHint(EmptyStates.inboxNext, command: "tabs.nextAttention", color: theme.text3)
                    .frame(maxWidth: .infinity)
                    .accessibilityIdentifier("inbox.emptyHint")
                Spacer()
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(model.entries) { entry in
                            InboxCard(
                                entry: entry, highlighted: entry.id == model.highlighted, theme: theme,
                                actions: actions)
                        }
                    }
                }
            }
            Text("Also the Dock badge, and the menu bar while something waits.")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .padding(.horizontal, 4)
                .padding(.bottom, 2)
        }
        .padding(10)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(theme.card)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }
}

private struct InboxCard: View {
    let entry: InboxModel.Entry
    let highlighted: Bool
    @ObservedObject var theme: ChromeTheme
    let actions: InboxActions

    private var glyph: (String, Color) {
        if entry.approval?.show != nil { return ("eye.fill", TabStatusStyle.waiting) }
        if entry.approval?.proposesTask == true { return ("arrow.triangle.branch", TabStatusStyle.waiting) }
        if let approval = entry.approval {
            return ("hand.raised.fill", approval.confirmation.production ? WriteConfirmationColors.production : TabStatusStyle.waiting)
        }
        if let ask = entry.terraform { return ("exclamationmark.octagon.fill", ask.isProduction ? TerraformPanelView.production : TabStatusStyle.waiting) }
        switch entry.mark {
        case .waiting: return ("exclamationmark.circle.fill", TabStatusStyle.waiting)
        case .failed: return ("xmark.circle.fill", TabStatusStyle.failed)
        case .done: return ("checkmark.circle.fill", TabStatusStyle.done)
        case .none: return ("circle", theme.text3)
        }
    }

    /// The glyph in words (AGT-U11): a write asked, Terraform's ask, else the mark's.
    private var glyphWords: String {
        if entry.approval?.show != nil { return "Offers to show you something" }
        if entry.approval?.proposesTask == true { return "Proposes a task" }
        if let approval = entry.approval { return approval.confirmation.production ? "Asks for a write on production" : "Asks for a write" }
        if let ask = entry.terraform { return ask.isProduction ? "Terraform write on production asked" : "Terraform write asked" }
        return StatusWords.mark(entry.mark) ?? "No mark"
    }

    /// A question gets a card; anything else is a line.
    private var isQuestion: Bool { entry.prompt != nil }

    /// So many lines of what a question is about fit on its card.
    private static let previewLines = 14

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: glyph.0).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(glyph.1)
                    // A11Y (AGT-U11): what the glyph and its colour say.
                    .accessibilityLabel(Text(verbatim: glyphWords))
                    .accessibilityIdentifier("inbox.state")
                Text(entry.headline).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                Spacer(minLength: 6)
                if let since = entry.since {
                    // Read again every half minute: the list itself isn't redrawn for it.
                    TimelineView(.periodic(from: .now, by: 30)) { context in
                        Text(verbatim: InboxModel.waited(since: since, now: context.date))
                            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                            .accessibilityIdentifier("inbox.waited")
                    }
                }
                if let group = entry.group {
                    HStack(spacing: 4) {
                        RoundedRectangle(cornerRadius: 2).fill(group.color.color).frame(width: 7, height: 7)
                        Text(verbatim: group.name).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                    }
                }
            }
            if let tool = entry.hookTool {
                // The agent's own word for what it asks (ERA-G2), not the screen's.
                Text(verbatim: tool.text)
                    .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                    .foregroundStyle(theme.text2)
                    .lineLimit(2)
                    .truncationMode(.middle)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("inbox.hookTool")
            }
            if let approval = entry.approval {
                MCPApprovalCard(request: approval, theme: theme, open: { actions.open(entry.id) })
            } else if let ask = entry.terraform {
                VStack(alignment: .leading, spacing: 1) {
                    ForEach(Array(ask.preview.enumerated()), id: \.offset) { _, line in
                        Text(verbatim: line)
                            .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                            .foregroundStyle(ask.isProduction ? Color.white : theme.text2)
                            .lineLimit(2)
                            .truncationMode(.middle)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6).fill(ask.isProduction ? TerraformPanelView.production : theme.term))
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("inbox.terraform")
                HStack(spacing: 6) {
                    Spacer(minLength: 0)
                    // Never an answer: the person reads it in the tab and answers there.
                    button("Open tab") { actions.open(entry.id) }
                }
            } else if let prompt = entry.prompt {
                let about = prompt.shown(Self.previewLines)
                let rest = AgentPrompt.rest(more: about.more, beginsAbove: prompt.beginsAbove)
                if !about.lines.isEmpty || rest != nil {
                    VStack(alignment: .leading, spacing: 1) {
                        // Each line whole, over as many as it takes: a command
                        // cut in the middle hides what is allowed with it.
                        ForEach(Array(about.lines.enumerated()), id: \.offset) { _, line in
                            Text(verbatim: line.isEmpty ? " " : line)
                                .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                                .foregroundStyle(colour(of: line))
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        if let rest {
                            Text(verbatim: rest)
                                .font(.system(size: ChromeMetrics.text(11)))
                                .foregroundStyle(theme.text)
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.top, about.lines.isEmpty ? 0 : 3)
                                .accessibilityIdentifier("inbox.previewRest")
                        }
                    }
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 6).fill(theme.term))
                }
                HStack(spacing: 6) {
                    if let answer = prompt.default {
                        button(answer.shown.prefix(18) + "  ↩", filled: true) { actions.answer(entry.id, answer) }
                    }
                    if let always = prompt.always, always != prompt.default {
                        button(always.shown.prefix(24) + "  A") { actions.answer(entry.id, always) }.accessibilityIdentifier("inbox.always")
                    }
                    if let deny = prompt.deny, deny != prompt.default {
                        button("Deny  ⌫") { actions.answer(entry.id, deny) }.accessibilityIdentifier("inbox.deny")
                    }
                    Spacer(minLength: 0)
                    button("Open tab") { actions.open(entry.id) }
                }
            } else if InboxModel.repliable(entry), let agent = entry.askingAgent {
                InboxReplyRow(
                    agent: agent, theme: theme, send: { actions.reply(entry.id, $0) },
                    open: { actions.open(entry.id) })
            } else if entry.note != nil || entry.mark != .waiting || entry.dialog {
                HStack {
                    Spacer(minLength: 0)
                    if entry.asksWhy { button("Ask Why") { actions.askWhy(entry.id) } }
                    if entry.leftBehind { button("Show") { actions.showLeftBehind(entry.id) } }
                    if entry.disk { button("Show in Disk") { actions.showInDisk(entry.id) } }
                    if entry.ci != nil {
                        button("Show Log") { actions.showCILog(entry.id) }
                        button("Ask an Agent to Fix It") { actions.fixCI(entry.id) }
                    }
                    if InboxModel.dismissable(entry) {
                        button("Dismiss  X") { actions.dismiss(entry.id) }.accessibilityIdentifier("inbox.dismiss")
                    }
                    button("Open tab") { actions.open(entry.id) }
                }
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(theme.rowSel)
                .overlay(
                    RoundedRectangle(cornerRadius: 10)
                        .strokeBorder(highlighted ? TabStatusStyle.working : .clear, lineWidth: 1.5))
        )
        .contentShape(Rectangle())
        .onTapGesture { actions.open(entry.id) }
    }

    /// A diff in the preview reads as one.
    private func colour(of line: String) -> Color {
        if line.contains(" - ") || line.hasPrefix("-") { return TabStatusStyle.failed }
        if line.contains(" + ") || line.hasPrefix("+") { return TabStatusStyle.done }
        return theme.text2
    }

    private func button(_ title: some StringProtocol, filled: Bool = false, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(String(title))
                .font(.system(size: ChromeMetrics.text(12), weight: filled ? .semibold : .regular))
                .lineLimit(1)
                .padding(.horizontal, 12)
                .frame(height: ChromeMetrics.row(28))
                .background(RoundedRectangle(cornerRadius: 6).fill(filled ? TabStatusStyle.working : theme.iconBg))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(filled ? Color.white : theme.text)
        // Its name without the key drawn after it: "Deny", not "Deny delete left" (AGT-U11).
        .accessibilityLabel(Text(verbatim: StatusWords.buttonName(String(title))))
    }
}

/// A question with no choices read, answered in words (AGT-N4): one
/// line, shown as it will be typed before Send — the agent's pane gets
/// it and a Return. Nothing is sent from the line under it alone.
private struct InboxReplyRow: View {
    let agent: Agent
    @ObservedObject var theme: ChromeTheme
    let send: (String) -> Bool
    let open: () -> Void
    @State private var text = ""

    private var line: String? { InboxModel.reply(text) }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                TextField("Reply to \(agent.name)…" as String, text: $text)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .onSubmit(submit)
                    .accessibilityIdentifier("inbox.reply")
                Button("Send", action: submit)
                    .disabled(line == nil)
                    .accessibilityIdentifier("inbox.reply.send")
                Button("Open tab", action: open)
            }
            .controlSize(.small)
            if let line {
                // What will be typed, as it will be: one line, then Return.
                Text(verbatim: "Types “\(line)” and Return into \(agent.name)'s pane")
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2).truncationMode(.middle)
                    .accessibilityIdentifier("inbox.reply.preview")
            }
        }
    }

    private func submit() {
        guard line != nil, send(text) else { return }
        text = ""
    }
}

/// The inbox's panel, which takes the keyboard when you click into it, or
/// with Focus the Inbox (`columns.inbox`, its header says the key), so J
/// and K mean something.
///
/// It does not take it on its own: the inbox is a column you leave open,
/// and a panel that grabbed focus whenever it appeared would stop you
/// typing in the terminal beside it.
package final class InboxHostingView<Content: View>: NSHostingView<Content> {
    package var onKey: ((String) -> Bool)?

    package override var acceptsFirstResponder: Bool { true }

    package override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        super.mouseDown(with: event)
    }

    package override func keyDown(with event: NSEvent) {
        // Delete is "delete": the Deny button says ⌫ (AGT-U1).
        let key =
            event.keyCode == 53 ? "escape" : event.keyCode == 36 ? "return" : event.keyCode == 51 ? "delete" : (event.charactersIgnoringModifiers ?? "")
        if event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty, onKey?(key) == true { return }
        super.keyDown(with: event)
    }
}

/// The colours an agent's write asked in the Inbox is drawn in.
@MainActor enum WriteConfirmationColors {
    static let production = Color(nsColor: WriteConfirmation.productionRed)
}

/// An agent's MCP write, asked in the Inbox (D-6 (b)): who asks, what and
/// where — every character of it —, the name to type where the write asks
/// for one, then Allow and Don't. Return answers nothing here.
private struct MCPApprovalCard: View {
    let request: MCPApprovals.Request
    @ObservedObject var theme: ChromeTheme
    let open: () -> Void
    @State private var typed = ""

    private var confirmation: WriteConfirmation { request.confirmation }
    private var matches: Bool { MCPApprovals.accepts(typed, name: confirmation.typedName) }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let asker = confirmation.asker {
                Text(verbatim: asker).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2)
                    .accessibilityIdentifier("inbox.approval.asker")
            }
            if let scope = confirmation.scope {
                Text(verbatim: (confirmation.production ? WriteConfirmation.productionMark : "") + scope)
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                    .foregroundStyle(confirmation.production ? WriteConfirmationColors.production : theme.text2)
                    .lineLimit(2)
            }
            if request.question != nil {
                // An agent's question (ERA-N8): its words, never Overterm's.
                Text(verbatim: AgentQuestion.wordsNote).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
            if confirmation.words != nil {
                // Overterm's words, then the agent's under their own line.
                Text(verbatim: confirmation.detail).font(ChromeText.body.font()).foregroundStyle(theme.text2)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("inbox.approval.says")
                Text(verbatim: AgentQuestion.wordsNote).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
            ScrollView {
                Text(verbatim: confirmation.words ?? confirmation.detail)
                    .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                    .foregroundStyle(theme.text2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .frame(maxHeight: 160)
            .padding(8)
            .background(RoundedRectangle(cornerRadius: 6).fill(theme.term))
            .accessibilityIdentifier("inbox.approval.detail")
            if let name = confirmation.typedName {
                TextField("Type \(name) to allow" as String, text: $typed)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .accessibilityIdentifier("inbox.approval.name")
            }
            if let question = request.question {
                // A button a choice, then Not Now; the choice pressed goes back to the agent.
                HStack(spacing: 6) {
                    ForEach(question.choices, id: \.self) { choice in
                        Button {
                            MCPApprovals.shared.answer(request.id, typed: choice)
                        } label: {
                            Text(verbatim: choice).lineLimit(1).truncationMode(.tail)
                        }
                        .accessibilityIdentifier("inbox.question.choice")
                    }
                    Button(AgentQuestion.notNow) { MCPApprovals.shared.answer(request.id, typed: nil) }
                        .accessibilityIdentifier("inbox.question.notNow")
                    Spacer(minLength: 0)
                    Button("Open tab", action: open)
                }
                .controlSize(.small)
            } else {
                HStack(spacing: 6) {
                    Button(confirmation.button) { MCPApprovals.shared.answer(request.id, typed: typed) }
                        .disabled(!matches)
                        .accessibilityIdentifier("inbox.approval.allow")
                    // An agent tool's other ways to allow (AgentToolGate): the title goes back.
                    ForEach(confirmation.choices, id: \.self) { choice in
                        Button {
                            MCPApprovals.shared.answer(request.id, typed: choice)
                        } label: {
                            Text(verbatim: choice).lineLimit(1)
                        }
                        .accessibilityIdentifier("inbox.approval.choice")
                    }
                    Button(confirmation.cancel) { MCPApprovals.shared.answer(request.id, typed: nil) }
                        .accessibilityIdentifier("inbox.approval.decline")
                    Spacer(minLength: 0)
                    Button("Open tab", action: open)
                }
                .controlSize(.small)
            }
        }
    }
}
