import AppKit
import SwiftUI

/// The changes pane beside the terminal, laid out like Warp's: a header
/// (checkout, branch, file count, totals), the Uncommitted | Branch switch
/// (Commit beside it for uncommitted changes), the branch's commits, and one
/// foldable card per changed file with its diff inline — folded to start
/// with when many files changed, a list of them — and, under its header, why
/// it changed.
package struct DiffPanelView: View {
    @ObservedObject package var model: DiffModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    package let onClose: () -> Void
    /// Undo an attachment: back to following the agent / shell.
    package let onDetach: () -> Void
    /// Opens a changed file in the editor pane.
    package let onOpen: (URL) -> Void
    /// The scope shown in a review tab.
    package var onReview: (DiffModel.Scope) -> Void = { _ in }
    /// Under the scope bar: what a feature above says of the changes —
    /// Terraform's roots they touch, with Plan (TF-G1).
    package var accessory: AnyView = AnyView(EmptyView())
    /// What a feature says changed lines lead to, on the hunks (TF-G2).
    @ObservedObject package var marks: DiffHunkMarks
    /// The file whose Discard is awaiting confirmation.
    @State private var discarding: ChangedFile?
    /// A hunk's Discard, asked first: its file's name, the hunk.
    /// The hunk a Discard asks about, with the checkout it was chosen in.
    /// `lines`: the picked lines' hunk (`DiffModel.linesHunk`), not a whole one.
    @State private var discardingHunk: (path: String, hunk: DiffModel.DiffHunk, root: URL?, lines: Bool)?
    /// Commits whose message is shown.
    @State private var openCommits: Set<String> = []
    /// Restore… asked: the checkpoint and the files it changes back.
    @State private var restoring: (checkpoint: Checkpoint, files: [ChangedFile], left: Set<String>)?

    package init(
        model: DiffModel, theme: ChromeTheme, onClose: @escaping () -> Void, onDetach: @escaping () -> Void, onOpen: @escaping (URL) -> Void, onReview: @escaping (DiffModel.Scope) -> Void = { _ in },
        accessory: AnyView = AnyView(EmptyView()), marks: DiffHunkMarks = DiffHunkMarks()
    ) {
        self.accessory = accessory
        self._marks = ObservedObject(wrappedValue: marks)
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.onClose = onClose
        self.onDetach = onDetach
        self.onOpen = onOpen
        self.onReview = onReview
    }

    /// Stage, discard and commit act on the index: only for uncommitted changes.
    private var editable: Bool { model.shownScope == .uncommitted }
    private var palette: DiffPalette { DiffPalette(text: theme.textNS) }

    package var body: some View {
        VStack(spacing: 0) {
            header
            if let error = model.error {
                placeholder(error)
            } else if model.root == nil {
                placeholder("")
            } else {
                scopeBar
                accessory
                if let note = model.scopeNote {
                    Text(verbatim: note)
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.dimText)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                        .padding(.bottom, 6)
                        .help(branchHelp)
                }
                if model.composing, editable {
                    CommitComposer(model: model, theme: theme, onDone: { model.composing = false })
                } else if let error = model.actionError {
                    // A hunk's Stage, Unstage or Discard that failed, said
                    // with the composer closed too (it says it itself).
                    Text(verbatim: error)
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(DiffColors.removed)
                        .lineLimit(3)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                        .padding(.bottom, 6)
                        .help(error)
                        .accessibilityIdentifier("diff.actionError")
                }
                if model.shownScope == .checkpoint, model.checkpoint == nil {
                    placeholder("")
                } else if model.shownFiles.isEmpty, model.shownScope == .checkpoint {
                    placeholder("No changes since this checkpoint")
                } else if model.shownFiles.isEmpty, editable || model.commits.isEmpty {
                    placeholder(editable ? "No uncommitted changes" : "No changes on this branch", hint: editable)
                } else if editable, model.groupByReason {
                    ReasonGroupList(
                        model: model, theme: theme,
                        onReveal: { path in
                            model.groupByReason = false
                            model.reveal(path)
                        })
                } else {
                    cards
                }
            }
        }
        .background(theme.panelGround)
        .alert(
            "Discard changes to \((discarding?.path as NSString?)?.lastPathComponent ?? "")?",
            isPresented: Binding(get: { discarding != nil }, set: { if !$0 { discarding = nil } }),
            presenting: discarding
        ) { file in
            Button("Discard", role: .destructive) { Task { await model.discard(file) } }
            Button("Cancel", role: .cancel) {}
        } message: { file in
            Text(
                file.kind == .untracked || file.kind == .added
                    ? "The file is moved to the Trash."
                    : "Staged and unstaged changes are lost; the file goes back to HEAD.")
        }
        .alert(
            "Discard \(discardingHunk?.lines == true ? "these lines of" : "this change to") \((discardingHunk?.path as NSString?)?.lastPathComponent ?? "")?",
            isPresented: Binding(get: { discardingHunk != nil }, set: { if !$0 { discardingHunk = nil } })
        ) {
            Button("Discard", role: .destructive) {
                if let asked = discardingHunk, let root = asked.root {
                    Task {
                        if asked.lines { model.clearPicks(asked.path) }
                        await model.apply(asked.hunk, .discard, in: root)
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(
                discardingHunk?.lines == true
                    ? "Only the picked lines go back to what is staged; the rest of the file stays as it is."
                    : "Only this part of the file goes back to what is staged; the rest of the file stays as it is.")
        }
        .alert(
            "Restore the checkout to “\(restoring?.checkpoint.title ?? "")”?",
            isPresented: Binding(get: { restoring != nil }, set: { if !$0 { restoring = nil } })
        ) {
            Button("Restore") {
                let asked = restoring?.checkpoint
                Task {
                    if let asked, let error = await model.restoreCheckpoint(asked) { model.actionError = error }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(verbatim: Self.restoreMessage(restoring?.files ?? [], left: restoring?.left ?? []))
        }
    }

    private var cards: some View {
        ScrollViewReader { proxy in
            cardList
                .onChange(of: model.revealed?.ticket) { _, _ in
                    guard let path = model.revealed?.path else { return }
                    withMotion(.easeOut(duration: 0.2)) { proxy.scrollTo(path, anchor: .top) }
                }
        }
    }

    private var cardList: some View {
        ScrollView {
            LazyVStack(spacing: 10) {
                if model.shownScope == .branch, !model.commits.isEmpty {
                    CommitList(
                        commits: model.commits, more: model.moreCommits, open: openCommits, theme: theme,
                        onToggle: { id in
                            if openCommits.contains(id) { openCommits.remove(id) } else { openCommits.insert(id) }
                        })
                }
                ForEach(model.shownFiles) { file in
                    FileCard(
                        file: file, diff: model.diffs[file.path], collapsed: model.isFolded(file.path),
                        editable: editable, theme: theme, palette: palette,
                        why: model.why(for: file.path),
                        onToggleWhy: { model.toggleWhy(file.path) },
                        onToggle: { model.toggleFold(file.path) },
                        onStage: { Task { await model.toggleStaged(file) } },
                        onDiscard: { discarding = file },
                        onOpen: { model.root.map { onOpen($0.appendingPathComponent(file.path)) } },
                        onHunk: editable
                            ? { hunk, action in
                                if action == .discard {
                                    discardingHunk = (file.path, hunk, model.root, false)
                                } else {
                                    Task { await model.apply(hunk, action) }
                                }
                            } : nil
                    )
                    .with(
                        picked: model.pickedLines[file.path] ?? [],
                        onPick: { line, extend in model.pick(line, in: file.path, extend: extend) },
                        onLines: { action in
                            if action == .discard {
                                // Cut now: the picks go if the card changes while it is asked.
                                if let hunk = model.linesHunk(.discard, in: file.path) {
                                    discardingHunk = (file.path, hunk, model.root, true)
                                }
                            } else {
                                Task { await model.applyLines(action, in: file.path) }
                            }
                        }
                    )
                    .with(marks: marks.lines[file.path] ?? [:], noun: marks.noun) { lines in marks.onPress(file.path, lines) }
                    .id(file.path)
                }
            }
            .padding(12)
        }
    }

    private var header: some View {
        HStack(spacing: 8) {
            Text(headerTitle)
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text)
                .lineLimit(1)
                .truncationMode(.head)
                .help(model.root?.path ?? "")
            if !model.shownFiles.isEmpty {
                Image(systemName: "doc").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                Text(verbatim: "\(model.shownFiles.count)").foregroundStyle(theme.text)
                Text("·").foregroundStyle(theme.dimText)
                Text(verbatim: "+\(model.shownTotals.added)").foregroundStyle(DiffColors.added)
                Text(verbatim: "−\(model.shownTotals.removed)").foregroundStyle(DiffColors.removed)
            }
            Spacer(minLength: 0)
            sourceChip
            if !model.shownFiles.isEmpty {
                // Expand All once every card is folded, else Collapse All.
                if model.everyCardFolded {
                    iconButton("rectangle.expand.vertical", help: "Expand All") { model.expandAll() }
                } else {
                    iconButton("rectangle.compress.vertical", help: "Collapse All") { model.collapseAll() }
                }
            }
            iconButton("arrow.clockwise", help: "Refresh") { Task { await model.refresh() } }
            iconButton("xmark", help: KeyHints.help("Close", command: "changes.toggle", keys: keys), action: onClose)
        }
        .font(.system(size: ChromeMetrics.text(12)))
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(36))
    }

    /// Why this checkout: following the tab's agent into its worktree, or
    /// attached by hand (with Detach).
    @ViewBuilder private var sourceChip: some View {
        switch model.showing {
        case .agent(let agent):
            Label("following \(agent.name)" as String, systemImage: agent.symbol)
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(TabStatusStyle.signal)
                .help("\(agent.name) is working in this worktree" as String)
        case .attached:
            Button(action: onDetach) {
                Label("attached · Detach", systemImage: "pin.fill").font(.system(size: ChromeMetrics.text(11)))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .help("Pinned to this tab — Detach to follow the shell and agent again")
        case .shell:
            EmptyView()
        }
    }

    private var headerTitle: String {
        let path = model.root?.path ?? ""
        return model.branch.map { "\(path): \($0)" } ?? path
    }

    /// Uncommitted | Branch, each with its file count, and Commit.
    private var scopeBar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 2) {
                scopeButton(.uncommitted, "Uncommitted", count: model.files.count)
                    .help("Staged, unstaged and untracked changes, against HEAD")
                scopeButton(.branch, "Branch", count: model.comparison?.mergeBase == nil ? nil : model.branchFiles.count)
                    .help(branchHelp)
                scopeButton(.checkpoint, "Since Checkpoint", count: model.shownScope == .checkpoint && model.checkpoint != nil ? model.checkpointFiles.count : nil)
                    .help("What changed since a checkpoint — taken when an agent's turn ends and before Overterm types into its tab — untracked files too")
                    .accessibilityIdentifier("changes.sinceCheckpoint")
            }
            .padding(2)
            .background(RoundedRectangle(cornerRadius: 7).fill(theme.selected.opacity(0.5)))
            Spacer(minLength: 0)
            if model.shownScope == .checkpoint {
                checkpointControls
            } else if model.shownScope == .branch ? !model.branchFiles.isEmpty : !model.files.isEmpty {
                Button {
                    onReview(model.shownScope)
                } label: {
                    Label("Review", systemImage: "rectangle.split.2x1")
                }
                .controlSize(.small)
                .help(KeyHints.text("Review it in a tab of its own, side by side — %@", command: "review.branch", keys: keys) ?? "Review it in a tab of its own, side by side")
                .accessibilityIdentifier("changes.review")
            }
            if editable, !model.files.isEmpty {
                Toggle(isOn: $model.groupByReason) {
                    Label("By Reason", systemImage: "text.bubble")
                }
                .toggleStyle(.button)
                .controlSize(.small)
                .help("The changes not staged, under what the agent said making them — stage or commit one reason alone")
                .accessibilityIdentifier("changes.byReason")
                Button {
                    model.composing.toggle()
                } label: {
                    Label("Commit", systemImage: "arrow.triangle.merge")
                }
                .controlSize(.small)
            }
        }
        .foregroundStyle(theme.text)
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
    }

    /// Since Checkpoint's: which checkpoint, and Restore….
    @ViewBuilder private var checkpointControls: some View {
        if let picked = model.checkpoint {
            Menu {
                ForEach(model.checkpointList) { checkpoint in
                    Button {
                        model.pickCheckpoint(checkpoint)
                    } label: {
                        if checkpoint.id == picked.id {
                            Label(checkpoint.label(), systemImage: "checkmark")
                        } else {
                            Text(verbatim: checkpoint.label())
                        }
                    }
                }
            } label: {
                Label(picked.title, systemImage: "clock.arrow.circlepath")
            }
            .menuStyle(.button)
            .fixedSize()
            .controlSize(.small)
            .help("Compare with another checkpoint")
            .accessibilityIdentifier("changes.checkpointPicker")
            if !model.checkpointFiles.isEmpty {
                Button("Restore…") { restoring = (picked, model.checkpointFiles, model.checkpointLeft) }
                    .controlSize(.small)
                    .help("Put the checkout back as it was at this checkpoint — asked first; a checkpoint of how it is now is taken before")
                    .accessibilityIdentifier("changes.restoreCheckpoint")
            }
        }
    }

    /// The Restore question's text: what changes, and that it can be undone.
    static func restoreMessage(_ files: [ChangedFile], left: Set<String> = []) -> String {
        CheckpointRestorePlan.summary(files, left: left)
            + "\n\nThe checkout as it is now is kept as a checkpoint first, so the checkpoint menu can undo this. Your index, commits and stashes are left alone."
    }

    /// Highlighted: the scope listed below — Uncommitted when Branch is
    /// picked but has nothing to compare with (the note says why).
    private func scopeButton(_ scope: DiffModel.Scope, _ title: String, count: Int?) -> some View {
        let on = model.shownScope == scope
        return Button {
            model.choose(scope)
        } label: {
            HStack(spacing: 4) {
                Text(title)
                if let count { Text(verbatim: "\(count)").foregroundStyle(theme.dimText) }
            }
            .font(.system(size: ChromeMetrics.text(12), weight: on ? .semibold : .regular))
            .foregroundStyle(on ? theme.text : theme.dimText)
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(22))
            .background(RoundedRectangle(cornerRadius: 5).fill(on ? theme.selected : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var branchHelp: String {
        switch model.comparison {
        case .since(let mergeBase, let base)?:
            "Everything since this branch left \(base) — its commits and what is not committed yet — against their merge-base \(mergeBase.prefix(7))"
        case let other?: other.unavailable ?? ""
        case nil: ""
        }
    }

    /// `hint`: only on a clean working tree, where reviewing the branch is the next thing.
    private func placeholder(_ text: String, hint: Bool = false) -> some View {
        VStack(spacing: 4) {
            Text(text).foregroundStyle(theme.dimText)
            if hint { KeyHint("%@ reviews the whole branch", command: "review.branch", color: theme.dimText) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func iconButton(_ symbol: String, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(11))).frame(width: 22, height: 22).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.dimText)
        .help(help)
        // GIT-U15: named for what it does, not its symbol's name.
        .accessibilityLabel(Text(verbatim: help))
    }
}

/// Under a card's header, quiet: why the file changed. The agent's words at
/// its latest edit, two lines and when; a click shows them in full, and what
/// it said at the edits before. In Branch, the commits that touched the file.
/// With no reason and an agent in the tab whose sessions aren't read, that
/// said plainly (D-24). Nothing when there is nothing to say.
package struct WhyStrip: View {
    package let why: FileWhy
    @ObservedObject package var theme: ChromeTheme
    package let onToggle: () -> Void
    /// Commits listed at most; the rest are counted.
    private static let maxCommits = 3

    package var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(why.shownReasons.enumerated()), id: \.offset) { index, edit in
                ReasonRow(edit: edit, open: why.open, more: index == 0 ? why.hiddenReasons : 0, theme: theme)
            }
            if let note = why.unreadNote {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: "eye.slash").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText).frame(width: 12)
                    Text(verbatim: note)
                        .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .help("Overterm reads Claude Code's and Codex's sessions for why a file changed; this agent's aren't read")
                .accessibilityIdentifier("changes.why.unread")
            }
            ForEach(why.commits.prefix(Self.maxCommits)) { commit in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: "smallcircle.filled.circle").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.dimText).frame(width: 12)
                    Text(verbatim: commit.subject)
                        .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text.opacity(0.85))
                        .lineLimit(1).truncationMode(.tail)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Text(verbatim: commit.shortSHA).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
                }
                .help(Self.help(commit))
            }
            if why.commits.count > Self.maxCommits {
                Text(verbatim: "and \(why.commits.count - Self.maxCommits) more commits")
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText).padding(.leading, 18)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture(perform: onToggle)
    }

    /// A plain string: a subject is never read as markdown or localized.
    private static func help(_ commit: BranchCommit) -> String { "\(commit.shortSHA), \(commit.date): \(commit.subject)" }
}

/// One reason: what it is (the agent's words, your prompt, the session's title),
/// the text, and when.
private struct ReasonRow: View {
    let edit: AgentEdit
    let open: Bool
    /// Reasons not shown until opened.
    let more: Int
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText).frame(width: 12)
            Text(verbatim: edit.reason?.text ?? "")
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text.opacity(0.85))
                .lineLimit(open ? nil : 2)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 4) {
                if more > 0 { Text(verbatim: "+\(more)") }
                if let time = edit.time { Text(verbatim: ClaudeEdits.ago(time)) }
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.dimText)
            .fixedSize()
        }
        .help(help)
    }

    private var symbol: String {
        switch edit.reason?.source {
        case .said?: (edit.reason?.agent ?? .claude).symbol
        case .asked?: "person"
        case .title?, nil: "text.bubble"
        }
    }

    private var help: String { edit.reasonHelp }
}

extension AgentEdit {
    /// A why row's tooltip, naming the agent whose session it was read from.
    package var reasonHelp: String {
        let agent = (reason?.agent ?? .claude).name
        return switch reason?.source {
        case .said?: "What \(agent) said making this edit (\(tool))"
        case .asked?: "What \(agent) was asked: it said nothing before this edit (\(tool))"
        case .title?, nil: "The session's title: nothing was said or asked before this edit (\(tool))"
        }
    }
}

/// The branch's commits, newest first: subject and short hash; a click
/// shows when, the rest of the message and the files it touched.
private struct CommitList: View {
    let commits: [BranchCommit]
    /// There are more than those listed.
    let more: Bool
    let open: Set<String>
    @ObservedObject var theme: ChromeTheme
    let onToggle: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "smallcircle.filled.circle").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                Text("Commits").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
                Text(verbatim: more ? "\(commits.count)+" : "\(commits.count)").foregroundStyle(theme.dimText)
            }
            .font(.system(size: ChromeMetrics.text(12)))
            .padding(.horizontal, 10)
            .frame(height: ChromeMetrics.row(30))
            Divider().opacity(0.3)
            ForEach(commits) { commit in
                CommitRow(commit: commit, open: open.contains(commit.id), theme: theme, onToggle: { onToggle(commit.id) })
            }
        }
        .padding(.bottom, 4)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.selected.opacity(0.55)))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(theme.dimText.opacity(0.2)))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }
}

private struct CommitRow: View {
    let commit: BranchCommit
    let open: Bool
    @ObservedObject var theme: ChromeTheme
    let onToggle: () -> Void
    /// A huge commit's file list is cut here.
    private static let maxFiles = 20

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Image(systemName: open ? "chevron.down" : "chevron.right")
                    .font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.dimText).frame(width: 12)
                Text(verbatim: commit.subject).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1).truncationMode(.tail)
                Spacer(minLength: 4)
                Text(verbatim: commit.shortSHA).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
            }
            .frame(minHeight: 22)
            .contentShape(Rectangle())
            .onTapGesture(perform: onToggle)
            .help(commit.subject)
            if open {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: commit.date).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                    if !commit.body.isEmpty {
                        Text(verbatim: commit.body)
                            .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }
                    VStack(alignment: .leading, spacing: 1) {
                        ForEach(commit.files.prefix(Self.maxFiles), id: \.self) { path in
                            Text(verbatim: path).lineLimit(1).truncationMode(.head)
                        }
                        if commit.files.count > Self.maxFiles {
                            Text(verbatim: "and \(commit.files.count - Self.maxFiles) more")
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    .foregroundStyle(theme.dimText)
                }
                .padding(.leading, 18)
                .padding(.bottom, 4)
            }
        }
        .padding(.horizontal, 10)
    }
}

/// The commit message under "Uncommitted changes". Commits what is staged —
/// or, with nothing staged, everything. Its text and Amend are the
/// checkout's one draft (`DiffModel.commitDraft`), which Overgit's Changes
/// edits too (GIT-U4).
private struct CommitComposer: View {
    @ObservedObject var model: DiffModel
    @ObservedObject var theme: ChromeTheme
    let onDone: () -> Void
    @State private var committing = false
    /// The message takes the keyboard as the composer opens: Git ▸ Commit…
    /// opens it to type into.
    @FocusState private var focused: Bool

    private var trimmed: String { model.commitDraft.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            TextField(model.commitAmend ? "Amended message" : "Commit message", text: $model.commitDraft, axis: .vertical)
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1...5)
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 6).fill(theme.selected))
                .accessibilityIdentifier("changesCommitMessage")
                .focused($focused)
                .onAppear { DispatchQueue.main.async { focused = true } }
            if let error = model.actionError {
                Text(error).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(DiffColors.removed).lineLimit(3)
            }
            HStack {
                Toggle("Amend", isOn: Binding(get: { model.commitAmend }, set: { on in Task { await model.setAmend(on) } }))
                    .toggleStyle(.checkbox)
                    .help("Change the last commit instead of making a new one")
                Text(verbatim: model.commitAmend ? "Amends the last commit." : (model.stagedCount == 0 ? "Nothing staged — commits all changes." : "\(model.stagedCount) staged."))
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.dimText)
                Spacer()
                Button("Draft") { Task { await model.draftCommitMessage() } }
                    .disabled(!model.canDraftMessage || committing)
                    .help("Write a message from why the agent made these changes and how recent commits are worded — on this Mac, nothing sent")
                    .accessibilityIdentifier("changesCommitDraft")
                Button("Cancel", action: onDone)
                    .help("Close the composer; the message stays as a draft")
                Button(committing ? "Committing…" : (model.commitAmend ? "Amend" : (model.stagedCount == 0 ? "Commit All" : "Commit"))) { commit() }
                    .keyboardShortcut(.return, modifiers: .command)
                    .disabled(trimmed.isEmpty || committing)
            }
            .controlSize(.small)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    private func commit() {
        committing = true
        Task { @MainActor in
            let ok = await model.commitDraftNow()
            committing = false
            if ok { onDone() }
        }
    }
}

/// By Reason (GIT-N3): the changes not staged, a card per reason the agent
/// gave making them — its words, when, its hunks by file and lines — with
/// Stage and Commit Alone…; what no edit covers last, to stage by hand.
private struct ReasonGroupList: View {
    @ObservedObject var model: DiffModel
    @ObservedObject var theme: ChromeTheme
    /// A hunk's row: the file's card, By Reason left.
    let onReveal: (String) -> Void
    @State private var busy: String?

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                if model.stagedCount > 0 {
                    note("\(model.stagedCount) staged already: Commit Alone puts them back with the unstaged changes first, kept.")
                }
                if model.reasonGroups.isEmpty {
                    note("Nothing left unstaged.")
                } else if model.reasonGroups.allSatisfy({ $0.reason == nil }) {
                    note("No agent session's edits cover these changes.")
                }
                if let unread = FileWhy(reasons: [], commits: [], open: false, unread: model.unreadAgents).unreadNote {
                    note(unread + ".")
                }
                ForEach(Array(model.reasonGroups.enumerated()), id: \.element.id) { index, group in
                    card(group).accessibilityIdentifier("changes.reason.\(index)")
                }
                note("Hunks go to the newest edit whose lines they touch — approximate once lines are edited again.")
            }
            .padding(12)
        }
    }

    private func note(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.dimText)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func card(_ group: ReasonGroups.Group) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: symbol(group)).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText).frame(width: 12)
                Text(verbatim: group.reason?.text ?? "No reason found")
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(group.reason == nil ? theme.dimText : theme.text)
                    .lineLimit(3)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .help(group.reason?.text ?? "Changes no edit of an agent session covers")
                if let time = group.time {
                    Text(verbatim: ClaudeEdits.ago(time)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText).fixedSize()
                }
            }
            VStack(alignment: .leading, spacing: 1) {
                ForEach(group.items) { item in
                    Text(verbatim: item.label)
                        .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .foregroundStyle(theme.dimText)
                        .lineLimit(1).truncationMode(.head)
                        .contentShape(Rectangle())
                        .onTapGesture { onReveal(item.path) }
                        .help("Show \(item.path)'s diff" as String)
                }
            }
            .padding(.leading, 18)
            HStack(spacing: 8) {
                Text(verbatim: group.summary).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                Spacer(minLength: 0)
                Button("Stage") { run(group) { await model.stage(group) } }
                    .help("These changes into the index; the files stay as they are")
                if group.reason != nil {
                    Button("Commit Alone…") { run(group) { await model.commitAlone(group) } }
                        .help("Only these changes staged, the composer opened with a message from the reason")
                }
            }
            .controlSize(.small)
            .disabled(busy != nil)
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.selected.opacity(0.55)))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(theme.dimText.opacity(0.2)))
    }

    private func symbol(_ group: ReasonGroups.Group) -> String {
        switch group.reason?.source {
        case .said?: (group.reason?.agent ?? .claude).symbol
        case .asked?: "person"
        case .title?: "text.bubble"
        case nil: "questionmark.circle"
        }
    }

    private func run(_ group: ReasonGroups.Group, _ action: @escaping @MainActor () async -> Bool) {
        busy = group.id
        Task { @MainActor in
            _ = await action()
            busy = nil
        }
    }
}
