import SwiftUI

/// ⇧⌘A: every tab as a card over the window — agents waiting for you
/// first. A click goes to the tab.
package struct AgentOverviewView: View {
    @ObservedObject package var model: AgentOverviewModel
    @ObservedObject package var worktrees: WorktreeModel
    @ObservedObject package var theme: ChromeTheme
    package let onChoose: (Tab.ID) -> Void
    /// Show in Activity (6.12): the page at the card's agent.
    package var onActivity: ((AgentOverviewModel.Card) -> Void)? = nil
    /// A server's pill: its URL opened as a link in that tab is (6.12).
    package var onOpen: ((AgentOverviewModel.Card, URL) -> Void)? = nil
    /// A waiting card's answer (AGT-U3): typed as the Inbox types it.
    package var onAnswer: ((AgentOverviewModel.Card, AgentPrompt.Choice) -> Void)? = nil
    /// Save Session to Note (NOTE-N3): the card's tab's session as a note.
    package var onSaveSession: ((AgentOverviewModel.Card) -> Void)? = nil
    /// A board row chosen (ERA-N1): its tab, else the task opened again.
    package var onTask: ((TaskBoard.Row) -> Void)? = nil
    /// A row's record forgotten.
    package var onForgetTask: ((TaskBoard.Row) -> Void)? = nil
    /// A row's task archived (#61): asked first.
    package var onArchiveTask: ((TaskBoard.Row) -> Void)? = nil
    package let onDismiss: () -> Void

    package init(
        model: AgentOverviewModel, worktrees: WorktreeModel, theme: ChromeTheme, onChoose: @escaping (Tab.ID) -> Void, onActivity: ((AgentOverviewModel.Card) -> Void)? = nil,
        onOpen: ((AgentOverviewModel.Card, URL) -> Void)? = nil, onAnswer: ((AgentOverviewModel.Card, AgentPrompt.Choice) -> Void)? = nil,
        onSaveSession: ((AgentOverviewModel.Card) -> Void)? = nil,
        onTask: ((TaskBoard.Row) -> Void)? = nil, onForgetTask: ((TaskBoard.Row) -> Void)? = nil,
        onArchiveTask: ((TaskBoard.Row) -> Void)? = nil, onDismiss: @escaping () -> Void
    ) {
        self.onTask = onTask
        self.onForgetTask = onForgetTask
        self.onArchiveTask = onArchiveTask
        self._model = ObservedObject(wrappedValue: model)
        self._worktrees = ObservedObject(wrappedValue: worktrees)
        self._theme = ObservedObject(wrappedValue: theme)
        self.onChoose = onChoose
        self.onActivity = onActivity
        self.onOpen = onOpen
        self.onAnswer = onAnswer
        self.onSaveSession = onSaveSession
        self.onDismiss = onDismiss
    }

    package var body: some View {
        ZStack {
            Color.black.opacity(0.35).onTapGesture(perform: onDismiss)
            VStack(alignment: .leading, spacing: 12) {
                header
                if model.mode == .tasks {
                    TaskBoardView(
                        rows: model.board, highlighted: model.highlightedTask, theme: theme, onTask: { onTask?($0) }, onForget: onForgetTask,
                        onArchive: onArchiveTask)
                } else {
                    cardGrid
                }
            }
            .padding(16)
            .frame(maxWidth: 1100, maxHeight: .infinity, alignment: .top)
            .background(RoundedRectangle(cornerRadius: 14).fill(theme.strip))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(theme.dimText.opacity(0.25)))
            .shadow(color: .black.opacity(0.4), radius: 30, y: 12)
            .padding(28)
        }
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    private var cardGrid: some View {
        ScrollViewReader { scroller in
            ScrollView {
                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: AgentOverviewKeys.minimum, maximum: 420), spacing: AgentOverviewKeys.spacing, alignment: .top)],
                    alignment: .leading, spacing: AgentOverviewKeys.spacing
                ) {
                    ForEach(Array(model.cards.enumerated()), id: \.element.id) { index, card in
                        AgentCard(
                            card: card, pullRequest: card.branch.flatMap { worktrees.pullRequests[$0] }, theme: theme,
                            highlighted: model.highlighted == card.id, number: index < 9 ? index + 1 : nil,
                            onActivity: Settings.shared.activityEnabled ? onActivity.map { act in { act(card) } } : nil,
                            onOpen: onOpen.map { open in { open(card, $0) } },
                            onAnswer: onAnswer.map { answer in { answer(card, $0) } }
                        )
                        .id(card.id)
                        .onTapGesture { onChoose(card.id) }
                        // VoiceOver's press does what a click does: to the tab (AGT-U11).
                        .accessibilityAction { onChoose(card.id) }
                        .contextMenu {
                            if let prompt = card.prompt, let onAnswer {
                                ForEach(prompt.choices, id: \.key) { choice in
                                    Button("\(choice.key). \(choice.shown)" as String) { onAnswer(card, choice) }
                                }
                                Divider()
                            }
                            Button("Go to Tab") { onChoose(card.id) }
                            if Settings.shared.activityEnabled, let onActivity { Button("Show in Activity") { onActivity(card) } }
                            if Settings.shared.notesEnabled, card.agent != nil, let onSaveSession {
                                Button(SessionNote.commandTitle) { onSaveSession(card) }
                            }
                        }
                    }
                }
                // ERA-N1: a task whose tab was closed stays listed, to open again.
                let closed = model.tasksWithoutTab
                if !closed.isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(verbatim: closed.count == 1 ? "1 task without a tab" : "\(closed.count) tasks without a tab")
                            .font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.dimText)
                            .accessibilityIdentifier("overview.closedTasks")
                        LazyVGrid(
                            columns: [GridItem(.adaptive(minimum: 240, maximum: 360), spacing: 10, alignment: .top)], alignment: .leading, spacing: 10
                        ) {
                            ForEach(closed) { row in
                                TaskTile(row: row, theme: theme, highlighted: false, onOpen: { onTask?(row) }, onForget: onForgetTask.map { forget in { forget(row) } })
                            }
                        }
                    }
                    .padding(.top, 14)
                }
            }
            .onChange(of: model.highlighted) { _, id in
                guard let id else { return }
                withAnimation(.easeOut(duration: 0.15)) { scroller.scrollTo(id) }
            }
        }
    }

    private var header: some View {
        HStack(spacing: 10) {
            Picker("", selection: $model.mode) {
                Text("Agents").tag(AgentOverviewModel.Mode.agents)
                Text("Tasks").tag(AgentOverviewModel.Mode.tasks)
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
            .help("Cards, one a tab, or the task board, one row a worktree (t)")
            .accessibilityIdentifier("overview.mode")
            Text(verbatim: model.mode == .tasks ? TaskBoardView.summary(model.board) : summary).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                .accessibilityIdentifier("overview.summary")
            Spacer()
            Text(verbatim: "←→↑↓ to move · ↩ to open · 1–9 · t for \(model.mode == .tasks ? "agents" : "tasks") · Esc to close").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(
                theme.dimText
            )
            .accessibilityIdentifier("overview.keys")
        }
    }

    private var summary: String { AgentOverviewModel.summary(of: model.cards) }
}

private struct AgentCard: View {
    let card: AgentOverviewModel.Card
    let pullRequest: PullRequestSummary?
    @ObservedObject var theme: ChromeTheme
    /// The keys' highlight is on it (AGT-U3).
    var highlighted = false
    /// The digit that opens it: 1–9 for the first nine.
    var number: Int?
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    var onActivity: (() -> Void)?
    var onOpen: ((URL) -> Void)?
    var onAnswer: ((AgentPrompt.Choice) -> Void)?
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 7) {
                if let number {
                    Text(verbatim: "\(number)").font(.system(size: ChromeMetrics.text(10), weight: .semibold, design: .monospaced))
                        .foregroundStyle(theme.dimText).help("Press \(number) to go to this tab" as String)
                }
                status.frame(width: 18)
                if let color = card.color { Circle().fill(color.color).frame(width: 7, height: 7) }
                Text(verbatim: card.title).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                Spacer(minLength: 4)
                if card.panes > 1 {
                    Label("\(card.panes)" as String, systemImage: "rectangle.split.2x1").labelStyle(.titleAndIcon).font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.dimText)
                }
                if let agent = card.agent {
                    Image(systemName: agent.symbol).font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(card.agentRunning ? theme.text : theme.dimText)
                        .help(card.agentRunning ? "\(agent.name) is running" : "\(agent.name) tab — not running")
                }
                if let onActivity {
                    Button(action: onActivity) {
                        Image(systemName: "gauge.with.dots.needle.33percent").font(.system(size: ChromeMetrics.text(11)))
                    }
                    .buttonStyle(.borderless).foregroundStyle(theme.dimText)
                    .help(
                        card.agentProcess == nil
                            ? KeyHints.help("Show the tab in Activity", command: "activity.page", keys: keys)
                            : KeyHints.help("Show its agent in Activity", command: "activity.page", keys: keys) + ": its processes, CPU and ports"
                    )
                    .accessibilityIdentifier("overview.showInActivity")
                }
            }
            HStack(spacing: 5) {
                Image(systemName: "folder").font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: card.directory.map { ($0 as NSString).lastPathComponent } ?? "—").lineLimit(1)
                if let branch = card.branch {
                    Image(systemName: "arrow.triangle.branch").font(.system(size: ChromeMetrics.text(10)))
                    Text(verbatim: branch).lineLimit(1).truncationMode(.middle)
                }
                if let pullRequest {
                    Text(verbatim: "#\(pullRequest.number)").foregroundStyle(StatePill.color(pullRequest.state))
                    CIGlyph(overall: pullRequest.checks.overall).font(.system(size: ChromeMetrics.text(9), weight: .bold))
                }
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.dimText)
            .help(card.directory ?? "")
            if let task = card.task {
                Label(Self.oneLine(task), systemImage: "checklist").font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text.opacity(0.85)).lineLimit(2)
                    .help(task).accessibilityIdentifier("overview.task")
            }

            if let note = card.activity.note, card.activity.mark == .waiting || card.activity.mark == .failed {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(card.activity.mark == .failed ? TabStatusStyle.failed : TabStatusStyle.signal).lineLimit(2)
            }
            // How long it has waited, whatever its agent (AGT-U7): the tab's own clock, not a transcript's.
            if card.activity.mark == .waiting, let since = card.activity.waitingSince {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    Text(verbatim: TabActivity.waited(since: since, now: context.date))
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.signal).lineLimit(1)
                        .accessibilityIdentifier("overview.waited")
                }
            }
            if let prompt = card.prompt, let onAnswer { answers(prompt, onAnswer) }
            // What its agent said of itself (ERA-N8): its words, labelled as its own.
            if let status = card.status {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    Text(verbatim: status.shown(now: context.date))
                        .font(.system(size: ChromeMetrics.text(11)).italic()).foregroundStyle(theme.dimText).lineLimit(2)
                        .accessibilityIdentifier("overview.agentStatus")
                }
            }
            if let claude = card.claude {
                if let title = claude.title {
                    Text(verbatim: title).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text).lineLimit(1)
                }
                if let prompt = claude.lastPrompt {
                    Text(verbatim: "You: \(Self.oneLine(prompt))").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText).lineLimit(2)
                }
                if let tool = claude.currentTool {
                    Label(Self.oneLine(tool), systemImage: "play.fill").font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .foregroundStyle(card.activity.isWorking ? TabStatusStyle.signal : theme.dimText).lineLimit(1)
                } else if let reply = claude.lastReply {
                    Text(verbatim: Self.oneLine(reply)).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(3)
                }
                if let updated = claude.updated {
                    Text(updated, format: .relative(presentation: .named)).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                }
            } else if let codex = card.codex {
                // Codex's rollout: the same lines as Claude's, but no title.
                if let prompt = codex.lastPrompt {
                    Text(verbatim: "You: \(Self.oneLine(prompt))").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText).lineLimit(2)
                }
                if let tool = codex.currentTool {
                    Label(Self.oneLine(tool), systemImage: "play.fill").font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .foregroundStyle(card.activity.isWorking ? TabStatusStyle.signal : theme.dimText).lineLimit(1)
                } else if let reply = codex.lastReply {
                    Text(verbatim: Self.oneLine(reply)).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(3)
                }
                if let updated = codex.updated {
                    Text(updated, format: .relative(presentation: .named)).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                }
            } else if card.readsScreen {
                // AGT-U4: an agent whose session isn't read — its screen's
                // last lines, and a sentence saying that is what they are.
                if !card.screen.isEmpty {
                    VStack(alignment: .leading, spacing: 1) {
                        ForEach(Array(card.screen.enumerated()), id: \.offset) { _, line in
                            Text(verbatim: line).lineLimit(1).truncationMode(.tail)
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    .foregroundStyle(theme.text.opacity(0.85))
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("overview.screen")
                }
                if let note = card.sessionNote {
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(10)).italic()).foregroundStyle(theme.dimText).lineLimit(2)
                        .help("Overterm reads Claude Code's and Codex's sessions; for this agent the card shows what its pane shows")
                        .accessibilityIdentifier("overview.sessionNote")
                }
            } else if card.agent == nil {
                Text(card.activity.isWorking ? "A command is running" : "Shell").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            }
            if let usage = card.usage { usageRow(usage) }
            if card.left > 0 {
                // 6.9: what its agent's ended runs left running.
                Label {
                    Text(verbatim: "left \(card.left) behind")
                } icon: {
                    Image(systemName: "arrow.uturn.backward.circle")
                }
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.dimText)
                .help("Processes its agent's runs left running when it finished: Activity ▸ Left Behind")
                .accessibilityIdentifier("overview.left")
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, minHeight: 96, alignment: .topLeading)
        .background(RoundedRectangle(cornerRadius: 10).fill(hovering ? theme.selected : theme.selected.opacity(0.55)))
        .overlay(
            RoundedRectangle(cornerRadius: 10).strokeBorder(
                highlighted ? theme.text.opacity(0.85) : card.activity.mark == .waiting ? TabStatusStyle.signal.opacity(0.8) : theme.dimText.opacity(0.18),
                lineWidth: highlighted ? 2 : card.activity.mark == .waiting ? 1.5 : 1)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        // A11Y (AGT-U11): the card is one element with one spoken summary;
        // its buttons are its named actions, its press goes to the tab.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: AgentOverviewModel.spokenSummary(of: card, pullRequest: pullRequest?.number)))
        .accessibilityAddTraits(highlighted ? [.isButton, .isSelected] : .isButton)
        .accessibilityIdentifier("overview.card.\(card.id.uuidString)")
        .accessibilityActions {
            if let onActivity {
                Button(card.agentProcess == nil ? "Show the Tab in Activity" : "Show Its Agent in Activity", action: onActivity)
            }
            if let prompt = card.prompt, let onAnswer {
                ForEach(prompt.choices, id: \.key) { choice in
                    Button("Answer: \(choice.shown)" as String) { onAnswer(choice) }
                }
            }
            if let usage = card.usage, let onOpen {
                ForEach(usage.servers.prefix(4)) { server in
                    if let url = server.url { Button("Open port \(server.port)" as String) { onOpen(url) } }
                }
            }
        }
    }

    /// A waiting agent's own choices, read off its screen as the Inbox
    /// reads them (AGT-U3): typed only if the screen still asks it.
    /// What they allow stands over them, as on the Inbox's card.
    private func answers(_ prompt: AgentPrompt, _ answer: @escaping (AgentPrompt.Choice) -> Void) -> some View {
        let about = prompt.shown(4)
        return VStack(alignment: .leading, spacing: 4) {
            VStack(alignment: .leading, spacing: 1) {
                ForEach(Array(about.lines.enumerated()), id: \.offset) { _, line in
                    Text(verbatim: line.isEmpty ? " " : line).fixedSize(horizontal: false, vertical: true)
                }
                if let rest = AgentPrompt.rest(more: about.more, beginsAbove: prompt.beginsAbove) {
                    Text(verbatim: rest).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
                }
            }
            .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
            .foregroundStyle(theme.text.opacity(0.85))
            .accessibilityIdentifier("overview.about")
            HStack(spacing: 6) {
                ForEach(prompt.choices, id: \.key) { choice in
                    Button {
                        answer(choice)
                    } label: {
                        Text(verbatim: choice.shown).lineLimit(1).truncationMode(.tail)
                            .font(.system(size: ChromeMetrics.text(11), weight: choice.isDefault ? .semibold : .regular))
                            .padding(.horizontal, 7).padding(.vertical, 2)
                            .background(Capsule().fill(choice.isDefault ? TabStatusStyle.signal.opacity(0.22) : theme.dimText.opacity(0.14)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.text)
                    .help("Type \(choice.key) into its agent: \(choice.shown)" as String)
                    .accessibilityIdentifier("overview.answer.\(choice.key)")
                }
            }
        }
    }

    /// Its agent's CPU and footprint, it and what it started, and its
    /// servers as pills with Open (6.12) — from the census.
    private func usageRow(_ usage: AgentOverviewModel.AgentUsage) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "cpu").font(.system(size: ChromeMetrics.text(10)))
            Text(verbatim: "\(InfoText.cpu(usage.cpu)) · \(InfoText.memory(usage.footprint))")
                .help("Its agent and every process under it: CPU (100% is one core) and memory, as Activity Monitor counts it")
                .accessibilityIdentifier("overview.usage")
            // Its last 15 minutes beside the number (6.12, ACT-G3).
            if let strip = usage.strip {
                CPUStripView(percents: strip, dark: theme.isDark, track: theme.text3, identifier: "overview.cpuStrip")
            }
            if let memory = usage.memoryStrip {
                MemoryStripView(bytes: memory, dark: theme.isDark, track: theme.text3, identifier: "overview.memoryStrip")
            }
            ForEach(usage.servers.prefix(4)) { server in
                Button {
                    if let url = server.url { onOpen?(url) }
                } label: {
                    Text(verbatim: ":\(server.port)").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold, design: .monospaced))
                        .padding(.horizontal, 6).padding(.vertical, 1)
                        .background(Capsule().fill(TabStatusStyle.done.opacity(0.16)))
                }
                .buttonStyle(.plain)
                .disabled(server.url == nil || onOpen == nil)
                .help(server.url.map { "Open \($0.absoluteString)" } ?? "\(server.process) on :\(server.port)")
                .accessibilityIdentifier("overview.server.\(server.port)")
            }
            if usage.servers.count > 4 {
                Text(verbatim: "+\(usage.servers.count - 4)")
            }
        }
        .font(.system(size: ChromeMetrics.text(11)))
        .foregroundStyle(theme.dimText)
    }

    @ViewBuilder private var status: some View {
        if card.activity.mark == .waiting {
            WaitingDot()
        } else if card.activity.isWorking {
            WorkingGlyph(symbol: card.agent?.symbol ?? "terminal", size: 12)
        } else if card.activity.mark == .failed || card.activity.mark == .done {
            ResultMark(failed: card.activity.mark == .failed, size: 12)
        } else {
            Circle().fill(theme.dimText.opacity(0.5)).frame(width: 6, height: 6)
        }
    }

    /// Markdown and line breaks flattened: a card shows a gist.
    static func oneLine(_ text: String) -> String {
        text.replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "**", with: "")
            .replacingOccurrences(of: "`", with: "", options: .literal).trimmingCharacters(in: .whitespaces)
    }
}

/// The overview's host: takes the keyboard while shown so Esc closes it
/// (there is no text field to catch it), and the cards' keys go to
/// `onKey` (AGT-U3) with how many a row holds at its width.
package final class AgentOverviewHostingView<Content: View>: NSHostingView<Content> {
    package var onEscape: (() -> Void)?
    package var onKey: ((AgentOverviewKeys.Action) -> Void)?
    package override var acceptsFirstResponder: Bool { true }
    package override func keyDown(with event: NSEvent) {
        let columns = AgentOverviewKeys.columns(width: bounds.width)
        switch AgentOverviewKeys.action(keyCode: event.keyCode, characters: event.charactersIgnoringModifiers, modifiers: event.modifierFlags, columns: columns) {
        case .close?: onEscape?()
        case let action?: onKey?(action)
        case nil: super.keyDown(with: event)
        }
    }
    package override func cancelOperation(_ sender: Any?) { onEscape?() }
}
