import AppKit
import SwiftUI

/// Overgit's Changes: the working tree's files — staged or not — each with
/// its box, and the message and Commit under them; Push when the branch is
/// ahead. GitLens's Source Control, in the sidebar.
///
/// It reads nothing of its own: the files are `DiffModel`'s, which the
/// title bar's badge already keeps, and staging goes through it too
/// (CLAUDE.md: what a panel can get from a model the window has, it must
/// not ask git for a second time).
package struct OvergitChanges: View {
    @ObservedObject package var diff: DiffModel
    /// Where the keyboard stands, and the questions the rows' menus ask.
    @ObservedObject package var model: OvergitModel
    @ObservedObject package var theme: ChromeTheme
    /// How far the branch is ahead of its upstream (Push shows then).
    package let ahead: Int
    package let hasUpstream: Bool
    package let onOpen: (ChangedFile) -> Void
    /// Committed: the panel's history reads again.
    package let onCommitted: () -> Void
    /// Push or Publish: the window's, which picks the remote (GIT-U8) and
    /// says "Pushing…" in the overview.
    package var onPush: () -> Void = {}
    /// A conflicted file in the editor, at its first conflict (GIT-U5).
    package var onOpenConflict: (ChangedFile) -> Void = { _ in }
    /// Ask the checkout's agent to resolve them; `agentName` who that is
    /// (nil: several or none — the Ask Agent sheet picks).
    package var onAskToResolve: () -> Void = {}
    package var agentName: String?
    /// The changes pane, its changes grouped by the reason Claude gave (GIT-N3).
    package var onByReason: () -> Void = {}
    @State private var busy: String?
    @FocusState private var messageFocused: Bool

    /// One draft, `DiffModel`'s: the changes pane's composer edits the same (GIT-U4).
    private var trimmed: String { diff.commitDraft.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var amend: Bool { diff.commitAmend }
    private var staged: [ChangedFile] { OvergitChangeList.staged(diff.files) }
    private var unstaged: [ChangedFile] { OvergitChangeList.unstaged(diff.files) }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let conflicts = diff.conflicts { conflictGroup(conflicts) }
            if diff.files.isEmpty {
                if diff.conflicts == nil { OvergitEmpty(text: "No changes to commit", theme: theme) }
            } else {
                if !staged.isEmpty { group("Staged", files: staged, staged: true) }
                if !unstaged.isEmpty { group("Changes", files: unstaged, staged: false) }
            }
            composer
        }
        .confirmationDialog(
            "Discard changes to \((model.discarding?.path as NSString?)?.lastPathComponent ?? "")?",
            isPresented: Binding(get: { model.discarding != nil }, set: { if !$0 { model.discarding = nil } }),
            presenting: model.discarding
        ) { file in
            Button("Discard", role: .destructive) { Task { await diff.discard(file) } }
        } message: { file in
            Text(file.kind == .untracked || file.kind == .added ? "It goes to the Trash." : "Back to the last commit — this can't be undone.")
        }
        .confirmationDialog(
            takingTitle, isPresented: Binding(get: { model.taking != nil }, set: { if !$0 { model.taking = nil } }), presenting: model.taking
        ) { choice in
            Button(MergeConflict.takeTitle(choice.side, MergeConflict(choice.file), sideTitles).replacingOccurrences(of: "…", with: ""), role: .destructive) {
                Task { await diff.take(choice.side, of: choice.file) }
            }
        } message: { choice in
            Text(takingMessage(choice))
        }
        .confirmationDialog(
            "\((model.markingAnyway?.path as NSString?)?.lastPathComponent ?? "") still has conflict markers",
            isPresented: Binding(get: { model.markingAnyway != nil }, set: { if !$0 { model.markingAnyway = nil } }), presenting: model.markingAnyway
        ) { file in
            Button("Mark Resolved Anyway") { Task { await diff.markResolved(file) } }
            Button("Open at First Conflict") { onOpenConflict(file) }
        } message: { file in
            Text(verbatim: "\(diff.conflicts?.detail(of: file) ?? ""). Marked resolved, the markers are staged and committed as they are.")
        }
    }

    // MARK: Conflicts (GIT-U5)

    private var sideTitles: (ours: String, theirs: String) {
        (diff.conflicts?.operation ?? .merge).sideTitles(branch: diff.branch)
    }

    private var takingTitle: String {
        guard let taking = model.taking else { return "" }
        let name = (taking.file.path as NSString).lastPathComponent
        let side = taking.side == .ours ? sideTitles.ours : sideTitles.theirs
        return "\(side.replacingOccurrences(of: " Version", with: "")) — \(name)?"
    }

    private func takingMessage(_ choice: (file: ChangedFile, side: MergeConflict.Side)) -> String {
        let conflict = MergeConflict(choice.file)
        let missing = choice.side == .ours ? conflict?.oursMissing == true : conflict?.theirsMissing == true
        if missing { return "That side has no \(choice.file.path): it is removed, and marked resolved." }
        return "\(choice.file.path) becomes that side's version and is marked resolved. Edits made to it since it stopped are lost."
    }

    private func conflictGroup(_ conflicts: ConflictProgress) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(verbatim: "CONFLICTS").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.orangeText)
                Text(verbatim: conflicts.counter).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("overgitConflictCounter")
                Spacer(minLength: 0)
                if !conflicts.unresolved.isEmpty {
                    Button(agentName.map { "Ask \($0) to Resolve" } ?? "Ask an Agent About These Conflicts…") { onAskToResolve() }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(10.5), weight: .medium))
                        .foregroundStyle(theme.accentText)
                        .help("Types a brief of the conflicts into the checkout's agent — Return is yours")
                        .accessibilityIdentifier("overgitAskToResolve")
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 6)
            .padding(.bottom, 2)
            ForEach(conflicts.unresolved) { file in
                ConflictRow(
                    file: file, detail: conflicts.detail(of: file), theme: theme, model: model,
                    menu: OvergitMenus.conflict(file, diff: diff, model: model, onOpen: { onOpenConflict(file) }, onOpenDiff: { onOpen(file) }),
                    onOpen: {
                        model.clicked(.conflict(file.path))
                        onOpenConflict(file)
                    },
                    onResolve: { OvergitMenus.resolve(file, diff: diff, model: model) }
                )
                .id(OvergitModel.KeyItem.conflict(file.path))
            }
            ForEach(conflicts.resolved, id: \.self) { path in
                HStack(spacing: 6) {
                    Image(systemName: "checkmark.circle.fill").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(DiffColors.added)
                    Text(verbatim: (path as NSString).lastPathComponent).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).lineLimit(1)
                    Text(verbatim: "resolved").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 12)
                .frame(height: ChromeMetrics.row(22))
                .help(path)
            }
        }
    }

    // MARK: Files

    private func group(_ title: String, files: [ChangedFile], staged: Bool) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(verbatim: title.uppercased()).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
                Text(verbatim: "\(files.count)").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                Spacer(minLength: 0)
                if !staged {
                    Button("By Reason") { onByReason() }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(10.5), weight: .medium))
                        .foregroundStyle(theme.accentText)
                        .help("In the changes pane, under what Claude said making them: stage or commit one reason alone")
                        .accessibilityIdentifier("overgitByReason")
                }
                Button(staged ? "Unstage All" : "Stage All") {
                    Task { staged ? await diff.unstageAll() : await diff.stageAll() }
                }
                .buttonStyle(.plain)
                .font(.system(size: ChromeMetrics.text(10.5), weight: .medium))
                .foregroundStyle(theme.accentText)
            }
            .padding(.horizontal, 14)
            .padding(.top, 6)
            .padding(.bottom, 2)
            ForEach(files) { file in
                ChangeRow(
                    file: file, staged: staged, theme: theme, model: model,
                    menu: OvergitMenus.change(file, staged: staged, diff: diff, model: model, onOpen: { onOpen(file) }),
                    onToggle: { Task { staged ? await diff.unstage(file) : await diff.stage(file) } },
                    onOpen: {
                        model.clicked(.change(file.path, staged: staged))
                        onOpen(file)
                    }
                )
                .id(OvergitModel.KeyItem.change(file.path, staged: staged))
            }
        }
    }

    // MARK: Commit and push

    private var composer: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !diff.files.isEmpty || amend {
                TextField(amend ? "Amended message" : "Message (⌘↩ to commit)", text: $diff.commitDraft, axis: .vertical)
                    .textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .lineLimit(1...6)
                    .padding(7)
                    .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
                    .accessibilityIdentifier("overgitCommitMessage")
                    .focused($messageFocused)
                    // `c` from the keyboard: the field takes it once drawn.
                    .onAppear { takeCommitFocus() }
                    .onChange(of: model.wantsCommitFocus) { _, _ in takeCommitFocus() }
                HStack(spacing: 8) {
                    Toggle("Amend", isOn: Binding(get: { diff.commitAmend }, set: { on in Task { await diff.setAmend(on) } }))
                        .toggleStyle(.checkbox)
                        .font(.system(size: ChromeMetrics.text(11)))
                        .help("Change the last commit instead of making a new one")
                    Spacer(minLength: 0)
                    Button(commitTitle) { commit() }
                        .keyboardShortcut(.return, modifiers: .command)
                        .disabled(trimmed.isEmpty || busy != nil)
                        .controlSize(.small)
                }
            }
            if let error = diff.actionError {
                Text(verbatim: error).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(DiffColors.removed).lineLimit(4)
                    .textSelection(.enabled)
            }
            if ahead > 0 || (!hasUpstream && diff.branch != nil && diff.files.isEmpty) {
                Button {
                    push()
                } label: {
                    Label(
                        hasUpstream ? "Push \(ahead) commit\(ahead == 1 ? "" : "s")" : "Publish Branch",
                        systemImage: "arrow.up.circle"
                    )
                    .font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accentText)
                .disabled(busy != nil)
                .accessibilityIdentifier("overgitPush")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    private var commitTitle: String {
        if busy == "commit" { return "Committing…" }
        if amend { return "Amend" }
        return staged.isEmpty ? "Commit All" : "Commit \(staged.count)"
    }

    private func commit() {
        guard !trimmed.isEmpty, busy == nil else { return }
        busy = "commit"
        Task { @MainActor in
            let ok = await diff.commitDraftNow()
            busy = nil
            if ok { onCommitted() }
        }
    }

    private func push() { onPush() }

    private func takeCommitFocus() {
        guard model.wantsCommitFocus else { return }
        model.wantsCommitFocus = false
        messageFocused = true
    }
}

/// One conflicted file: its box (Mark Resolved), its name, what each side
/// did and how many conflicts are left; a click opens it at the first.
private struct ConflictRow: View {
    let file: ChangedFile
    let detail: String
    @ObservedObject var theme: ChromeTheme
    @ObservedObject var model: OvergitModel
    let menu: [OvergitMenuEntry]
    let onOpen: () -> Void
    let onResolve: () -> Void
    @State private var hovering = false

    private var highlighted: Bool { model.keyFocus == .conflict(file.path) }

    var body: some View {
        HStack(spacing: 6) {
            Button(action: onResolve) {
                Image(systemName: "square").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.orangeText)
            }
            .buttonStyle(.plain)
            .help("Mark Resolved (git add)")
            .accessibilityLabel(Text(verbatim: "Mark Resolved"))
            .accessibilityIdentifier("resolve-\(file.path)")
            Text(verbatim: "!").font(.system(size: ChromeMetrics.text(10), weight: .bold, design: .monospaced)).foregroundStyle(DiffColors.removed).frame(width: 10)
            Text(verbatim: (file.path as NSString).lastPathComponent).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1)
            Text(verbatim: detail).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.tail)
            Spacer(minLength: 2)
        }
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 5).fill(highlighted ? theme.rowSel : (hovering ? theme.rowHover : .clear)).padding(.horizontal, 4))
        .background { if highlighted { OvergitKeyAnchor(model: model) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: onOpen)
        .help(file.path)
        .contextMenu { OvergitMenuEntries(menu) }
        // GIT-U15: one element, a button that opens it at its first conflict;
        // the box and the menu are its named actions.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: GitRowSpeech.conflict(file, detail: detail)))
        .accessibilityAddTraits(highlighted ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, onOpen)
        .overgitRowActions(menu)
        .accessibilityIdentifier("overgit.conflict.\(file.path)")
    }
}

/// One changed file: its box, its letter, its name, its numbers.
private struct ChangeRow: View {
    let file: ChangedFile
    let staged: Bool
    @ObservedObject var theme: ChromeTheme
    @ObservedObject var model: OvergitModel
    let menu: [OvergitMenuEntry]
    let onToggle: () -> Void
    let onOpen: () -> Void
    @State private var hovering = false

    private var highlighted: Bool { model.keyFocus == .change(file.path, staged: staged) }

    private var letter: (String, Color) {
        switch file.kind {
        case .modified, .typeChanged: ("M", theme.orangeText)
        case .added: ("A", DiffColors.added)
        case .untracked: ("U", DiffColors.added)
        case .deleted: ("D", DiffColors.removed)
        case .renamed: ("R", theme.orangeText)
        case .conflicted: ("!", DiffColors.removed)
        }
    }

    var body: some View {
        HStack(spacing: 6) {
            Button(action: onToggle) {
                Image(systemName: staged ? "checkmark.square.fill" : "square")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(staged ? theme.accentText : theme.text3)
            }
            .buttonStyle(.plain)
            .help(staged ? "Unstage" : "Stage")
            .accessibilityLabel(Text(verbatim: staged ? "Unstage" : "Stage"))
            .accessibilityValue(Text(verbatim: GitRowSpeech.stage(staged ? .full : .none)))
            .accessibilityIdentifier("stage-\(file.path)")
            Text(verbatim: letter.0).font(.system(size: ChromeMetrics.text(10), weight: .bold, design: .monospaced)).foregroundStyle(letter.1).frame(width: 10)
            Text(verbatim: (file.path as NSString).lastPathComponent).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1)
            Text(verbatim: (file.path as NSString).deletingLastPathComponent)
                .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.head)
            Spacer(minLength: 2)
            if let added = file.added, let removed = file.removed {
                Text(verbatim: "+\(added)").font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(DiffColors.added)
                Text(verbatim: "−\(removed)").font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(DiffColors.removed)
            }
        }
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 5).fill(highlighted ? theme.rowSel : (hovering ? theme.rowHover : .clear)).padding(.horizontal, 4))
        .background { if highlighted { OvergitKeyAnchor(model: model) } }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: onOpen)
        .help(file.path)
        .contextMenu { OvergitMenuEntries(menu) }
        // GIT-U15: one element, a button that opens its diff, whose value
        // is the box's state; Stage or Unstage and the menu its actions.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: GitRowSpeech.file(file)))
        .accessibilityValue(Text(verbatim: GitRowSpeech.stage(staged ? .full : .none)))
        .accessibilityAddTraits(highlighted ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, onOpen)
        .overgitRowActions(menu)
        .accessibilityIdentifier("overgit.change.\(staged ? "staged" : "unstaged").\(file.path)")
    }
}

/// The search over Overgit's commits, with what it understands in its help.
package struct CommitSearchField: View {
    @ObservedObject package var model: OvergitModel
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Search commits", text: $model.commitQuery)
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .accessibilityIdentifier("overgitCommitSearch")
            if model.isSearching { ProgressView().controlSize(.mini) }
            if !model.commitQuery.isEmpty {
                Button {
                    model.commitQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill").font(.system(size: ChromeMetrics.text(10)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text3)
            }
            Menu {
                Button("Author…") { model.commitQuery += (model.commitQuery.isEmpty ? "" : " ") + "author:" }
                Button("File or Folder…") { model.commitQuery += (model.commitQuery.isEmpty ? "" : " ") + "path:" }
                Button("Changed Code…") { model.commitQuery += (model.commitQuery.isEmpty ? "" : " ") + "code:" }
                Button("Since…") { model.commitQuery += (model.commitQuery.isEmpty ? "" : " ") + "since:2.weeks" }
                Button("On Branch…") { model.commitQuery += (model.commitQuery.isEmpty ? "" : " ") + "branch:" }
            } label: {
                Image(systemName: "line.3.horizontal.decrease.circle").font(.system(size: ChromeMetrics.text(11)))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("Filters: author:, path:, code:, since:, branch: — words search the message, a hash finds its commit")
            .accessibilityLabel("Filter Commits")
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
    }
}

/// The Branches section's filter, as the commits have theirs.
package struct BranchSearchField: View {
    @ObservedObject package var model: OvergitModel
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Filter branches", text: $model.branchQuery)
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .accessibilityIdentifier("overgitBranchSearch")
            if !model.branchQuery.isEmpty {
                Button {
                    model.branchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill").font(.system(size: ChromeMetrics.text(10)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text3)
            }
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
    }
}
