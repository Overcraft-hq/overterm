import AppKit
import SwiftUI

/// Where you are, at the top of the panel: the branch, how it stands
/// against its upstream, what is uncommitted, and the pull request. The
/// one row a person reads before anything else — "where am I, and is
/// anything broken".
package struct OvergitOverview: View {
    package let branch: String?
    package let ref: BranchRef?
    package let badge: DiffModel.Badge?
    package let pullRequest: PullRequestSummary?
    /// Against its upstream, read whatever sections are open.
    package var tracking = BranchTracking()
    package var inProgress: GitInProgress?
    /// A command running ("Pulling…").
    package var running: String?
    /// The way back from the last move or deletion (GIT-N8).
    package var undo: OvergitUndo?
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    package let onChanges: () -> Void
    package let onPullRequest: () -> Void
    package var onCommand: (OvergitCommand) -> Void = { _ in }
    /// Opens the Changes section, where the message and Commit are.
    package var onCommit: () -> Void = {}
    /// Create Pull Request…, for a branch that has none.
    package var onCreatePullRequest: () -> Void = {}

    package var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 5) {
                Image(systemName: "arrow.triangle.branch").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                Text(verbatim: branch ?? "detached")
                    .font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
                    .lineLimit(1).truncationMode(.middle)
                if tracking.ahead > 0 { track("arrow.up", tracking.ahead) }
                if tracking.behind > 0 { track("arrow.down", tracking.behind) }
                Spacer(minLength: 0)
            }
            if let inProgress { banner(inProgress) }
            if let undo, running == nil, inProgress == nil { undoRow(undo) }
            sync
            HStack(spacing: 8) {
                Button(action: onChanges) {
                    HStack(spacing: 4) {
                        if let counts {
                            Text(verbatim: "+\(counts.added)").foregroundStyle(DiffColors.added)
                            Text(verbatim: "−\(counts.removed)").foregroundStyle(DiffColors.removed)
                        } else {
                            Text("No local changes").foregroundStyle(theme.text3)
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(KeyHints.help("Changes", command: "changes.toggle", keys: keys))
                if let pullRequest {
                    Button(action: onPullRequest) {
                        HStack(spacing: 4) {
                            Text(verbatim: "#\(pullRequest.number)")
                                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                .foregroundStyle(StatePill.color(pullRequest.state))
                            CIGlyph(overall: pullRequest.checks.overall).font(.system(size: ChromeMetrics.text(9)))
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(pullRequest.title)
                } else if branch != nil {
                    Button("Create PR…", action: onCreatePullRequest)
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.accentText)
                        .help("Create Pull Request… — this branch's commits, opened on GitHub, asked first")
                        .accessibilityIdentifier("overgit.createPullRequest")
                }
                Spacer(minLength: 0)
                if let upstream = ref?.upstream {
                    Text(verbatim: upstream).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                        .lineLimit(1).truncationMode(.head)
                } else if ref?.isGone == true {
                    Text("upstream gone").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.orangeText)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    /// Pull, Push, and the rest of what a checkout's branch does.
    /// "Undo Reset to 1a2b3c4": the last move or deletion, put back on a press (GIT-N8).
    private func undoRow(_ undo: OvergitUndo) -> some View {
        Button {
            onCommand(.undo(undo))
        } label: {
            HStack(spacing: 4) {
                Image(systemName: "arrow.uturn.backward").font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: undo.title).lineLimit(1).truncationMode(.middle)
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.accentText)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Put it back as it was — asked first when there are uncommitted changes")
        .accessibilityIdentifier("overgit.undo")
    }

    private var sync: some View {
        HStack(spacing: 6) {
            if branch != nil, tracking.upstream != nil {
                syncButton("Pull", symbol: "arrow.down", count: tracking.behind, help: "git pull from \(tracking.upstream ?? "")") {
                    onCommand(.pull(rebase: false))
                }
                .accessibilityIdentifier("overgitPull")
            }
            if branch != nil {
                let publish = tracking.upstream == nil
                syncButton(
                    publish ? "Publish" : "Push", symbol: "arrow.up", count: tracking.ahead,
                    help: publish
                        ? "Push the branch to a remote, tracking it — its pushRemote, remote.pushDefault or the one there is; asked when there are several"
                        : "git push to \(tracking.upstream ?? "")"
                ) { onCommand(.push) }
                .accessibilityIdentifier("overgitPushBranch")
            }
            Menu {
                Button("Commit…", action: onCommit)
                Button("Fetch All") { onCommand(.fetch) }
                if tracking.upstream != nil { Button("Pull with Rebase") { onCommand(.pull(rebase: true)) } }
                Divider()
                Button("New Branch…") { onCommand(.newBranch(from: nil)) }
                Button("Stash Changes…") { onCommand(.stash) }
                Button("Stash Staged Changes Only…") { onCommand(.stashStaged) }
            } label: {
                Image(systemName: "ellipsis").font(.system(size: ChromeMetrics.text(11)))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("More: commit, fetch, a new branch, stash all or only what is staged")
            .accessibilityLabel("More Git Actions")
            if let running {
                ProgressView().controlSize(.small).scaleEffect(0.6).frame(width: 14, height: 14)
                Text(verbatim: running).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .disabled(running != nil)
    }

    private func syncButton(_ title: String, symbol: String, count: Int, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 3) {
                Image(systemName: symbol).font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                Text(title).font(.system(size: ChromeMetrics.text(11), weight: .medium))
                if count > 0 { Text(verbatim: "\(count)").font(.system(size: ChromeMetrics.text(10), design: .monospaced)) }
            }
            .foregroundStyle(count > 0 ? theme.text : theme.text2)
            .padding(.horizontal, 7)
            .frame(height: ChromeMetrics.row(22))
            .background(RoundedRectangle(cornerRadius: 5).fill(theme.iconBg))
            .contentShape(Rectangle())
            .fixedSize()
        }
        .buttonStyle(.plain)
        .help(help)
    }

    /// A merge or rebase stopped half way: what it is, and the two ways out.
    private func banner(_ state: GitInProgress) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 5) {
                Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10)))
                Text(verbatim: "\(state.title) stopped").font(.system(size: ChromeMetrics.text(11), weight: .semibold))
            }
            .foregroundStyle(theme.orangeText)
            Text("Resolve the conflicts in Changes and stage them, then continue.")
                .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text2)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                syncButton("Continue", symbol: "play.fill", count: 0, help: "git \(state.command) --continue") {
                    onCommand(.continueOperation)
                }
                .accessibilityIdentifier("overgitContinue")
                syncButton("Abort", symbol: "xmark", count: 0, help: "git \(state.command) --abort") { onCommand(.abortOperation) }
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.attnBg))
    }

    private var counts: (added: Int, removed: Int)? {
        switch badge {
        case .uncommitted(let added, let removed): (added, removed)
        case .branch(let added, let removed): (added, removed)
        default: nil
        }
    }

    private func track(_ symbol: String, _ count: Int) -> some View {
        HStack(spacing: 1) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(8), weight: .semibold))
            Text(verbatim: "\(count)").font(.system(size: ChromeMetrics.text(10), design: .monospaced))
        }
        .foregroundStyle(theme.text2)
    }
}

/// One commit: its lane in the graph, its subject, and who and when.
package struct CommitRowView<Extra: View>: View {
    package let commit: Commit
    package let row: GraphRow?
    package let lanes: Int
    package let isSelected: Bool
    @ObservedObject package var theme: ChromeTheme
    package let onOpen: () -> Void
    /// More of the menu: Compare, where the row is Overgit's.
    @ViewBuilder package var menu: Extra
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 6) {
            if let row {
                GraphGutter(row: row, lanes: lanes, height: OvergitView.commitRowHeight).accessibilityHidden(true)
            } else {
                Color.clear.frame(width: GraphGutter.width(lanes: lanes))
            }
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 4) {
                    // One pill and a count, not every ref: the sidebar can
                    // be 180 pt and the subject is what the row is for.
                    if let ref = Self.leadingRef(commit.refs) {
                        RefPill(ref: ref, theme: theme)
                        if commit.refs.count > 1 {
                            Text(verbatim: "+\(commit.refs.count - 1)")
                                .font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3).fixedSize()
                        }
                    }
                    Text(verbatim: commit.subject)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.text)
                        .lineLimit(1).truncationMode(.tail)
                }
                HStack(spacing: 5) {
                    Text(verbatim: commit.shortSHA)
                        .font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(theme.text3).fixedSize()
                    Text(verbatim: commit.relative).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).fixedSize()
                    Text(verbatim: commit.author).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                        .lineLimit(1).truncationMode(.tail)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.trailing, 8)
        .frame(height: OvergitView.commitRowHeight)
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(isSelected ? theme.rowSel : (hovering ? theme.rowHover : .clear))
                .padding(.trailing, 4)
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: onOpen)
        .help(CommitRowRefs.help(commit))
        // A11Y-G6: the row said as one element — the graph's lanes in words.
        .accessibilityElement(children: .combine)
        .accessibilityLabel(CommitRowRefs.accessibilityLabel(commit, row: row))
        // GIT-U15: a button that shows the commit.
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, onOpen)
        .contextMenu {
            Button("Show This Commit", action: onOpen)
            Button("Copy SHA") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(commit.sha, forType: .string)
            }
            Button("Copy Subject") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(commit.subject, forType: .string)
            }
            menu
        }
    }

    /// The one ref worth the room: where HEAD is, else a local branch,
    /// else a tag, else whatever there is.
    package static func leadingRef(_ refs: [CommitRef]) -> CommitRef? { CommitRowRefs.leading(refs) }
}

/// Which ref a commit row shows.
package enum CommitRowRefs {
    package static func leading(_ refs: [CommitRef]) -> CommitRef? {
        refs.first { $0.isHead } ?? refs.first { $0.kind == .branch } ?? refs.first { $0.kind == .tag } ?? refs.first
    }

    /// A commit row as VoiceOver says it (A11Y-G6): the subject, who and
    /// when, its branches and tags, and what the graph draws beside it — a
    /// merge, branches joining, a branch starting.
    package static func accessibilityLabel(_ commit: Commit, row: GraphRow?) -> String {
        var parts = [commit.subject, "\(commit.shortSHA) by \(commit.author), \(commit.relative)"]
        let branches = commit.refs.filter { $0.kind == .branch || $0.kind == .head }.map(\.name)
        let remotes = commit.refs.filter { $0.kind == .remote }.map(\.name)
        let tags = commit.refs.filter { $0.kind == .tag }.map(\.name)
        if commit.refs.contains(where: \.isHead) { parts.append("HEAD") }
        if !branches.isEmpty { parts.append((branches.count == 1 ? "branch " : "branches ") + branches.joined(separator: ", ")) }
        if !remotes.isEmpty { parts.append("on " + remotes.joined(separator: ", ")) }
        if !tags.isEmpty { parts.append((tags.count == 1 ? "tag " : "tags ") + tags.joined(separator: ", ")) }
        if commit.isMerge { parts.append("merge of \(commit.parents.count) parents") }
        if let row {
            if row.incoming.count > 1 { parts.append("\(row.incoming.count) branches join here") }
            if row.incoming.isEmpty { parts.append("a branch's newest commit") }
        }
        return parts.joined(separator: ", ")
    }

    package static func help(_ commit: Commit) -> String {
        var lines = [commit.subject, "\(commit.shortSHA) · \(commit.author) · \(commit.relative)"]
        if !commit.refs.isEmpty { lines.append(commit.refs.map(\.name).joined(separator: ", ")) }
        if !commit.body.isEmpty { lines.append(commit.body) }
        return lines.joined(separator: "\n")
    }
}

/// A branch, a tag or HEAD riding a commit row.
package struct RefPill: View {
    package let ref: CommitRef
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        Text(verbatim: ref.name)
            .font(.system(size: ChromeMetrics.text(9), weight: ref.isHead ? .semibold : .regular))
            .foregroundStyle(color)
            .lineLimit(1)
            .padding(.horizontal, 4)
            .padding(.vertical, 1)
            .background(Capsule().fill(color.opacity(0.16)))
            .fixedSize()
    }

    private var color: Color {
        switch ref.kind {
        case .head: theme.greenText
        case .branch: ref.isHead ? theme.greenText : theme.accentText
        case .remote: theme.text3
        case .tag: theme.orangeText
        }
    }
}

/// A branch, or the folder a `/` makes.
package struct BranchRowView: View {
    @ObservedObject package var model: OvergitModel
    package let node: BranchNode
    package let isCurrent: Bool
    package let isOpen: Bool
    @ObservedObject package var theme: ChromeTheme
    package let onToggle: () -> Void
    package let actions: OvergitActions
    /// The checked-out branch: what Merge goes into and Rebase moves.
    package var current: String?
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 4) {
            Image(systemName: isOpen ? "chevron.down" : "chevron.right")
                .font(.system(size: ChromeMetrics.text(8), weight: .semibold)).frame(width: 10)
                .opacity(node.isFolder ? 1 : 0)
                .foregroundStyle(theme.text3)
            Image(systemName: glyph).font(.system(size: ChromeMetrics.text(10))).frame(width: 14).foregroundStyle(theme.text3)
            Text(verbatim: node.name)
                .font(.system(size: ChromeMetrics.text(12), weight: isCurrent ? .semibold : .regular))
                .foregroundStyle(isCurrent ? theme.text : theme.text2)
                .lineLimit(1).truncationMode(.middle)
            if let branch = node.branch {
                if branch.ahead > 0 { count("arrow.up", branch.ahead) }
                if branch.behind > 0 { count("arrow.down", branch.behind) }
                if branch.isGone {
                    Image(systemName: "questionmark.circle").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.orangeText)
                        .help("Its upstream is gone")
                }
            } else {
                Text(verbatim: "\(node.count)").font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(theme.text3)
            }
            Spacer(minLength: 0)
        }
        .padding(.leading, 20 + CGFloat(node.depth) * 12)
        .padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(26))
        .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: press)
        .help(node.branch.map { "\($0.name)\n\($0.sha) · \($0.subject)" } ?? node.id)
        // GIT-U15: one element, a button — a folder opens, a branch compares
        // with the checked-out one; its verbs are named actions.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: GitRowSpeech.branch(node, isCurrent: isCurrent, isOpen: isOpen)))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default, press)
        .overgitRowActions(accessibilityVerbs)
        .accessibilityIdentifier("overgit.branch.\(node.id)")
        .contextMenu {
            if let branch = node.branch {
                if !isCurrent { Button("Check Out") { actions.checkOut(branch) } }
                Button("New Branch From Here…") { actions.git(.newBranch(from: branch.name)) }
                Button("New Worktree Here…") { actions.newWorktree(branch) }
                if let current, !isCurrent, current != branch.name {
                    Divider()
                    Button("Merge into \(current)" as String) { actions.git(.merge(branch.name)) }
                    Button("Rebase \(current) onto This" as String) { actions.git(.rebase(onto: branch.name)) }
                }
                Divider()
                if isCurrent {
                    if branch.upstream != nil { Button("Pull") { actions.git(.pull(rebase: false)) } }
                    Button(branch.upstream == nil ? "Publish" : "Push") { actions.git(.push) }
                } else if !branch.isRemote {
                    Button(branch.upstream == nil ? "Publish" : "Push") { actions.git(.pushBranch(branch)) }
                }
                if !branch.isRemote { Button("Rename…") { actions.git(.renameBranch(branch)) } }
                if !isCurrent { Button("Delete…", role: .destructive) { actions.git(.deleteBranch(branch)) } }
                Divider()
                Button("Copy Name") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(branch.name, forType: .string)
                }
                Button("Review Branch") { actions.reviewBranch(branch.name) }
                CompareMenuItems(ref: branch.name, model: model, actions: actions)
            }
        }
    }

    /// A branch's verbs for VoiceOver's Actions rotor (GIT-U15).
    private var accessibilityVerbs: [OvergitMenuEntry] {
        guard let branch = node.branch else { return [] }
        var verbs: [OvergitMenuEntry] = []
        if !isCurrent { verbs.append(.item("Check Out") { actions.checkOut(branch) }) }
        verbs += [
            .item("Review Branch") { actions.reviewBranch(branch.name) }, .item("New Worktree Here…") { actions.newWorktree(branch) },
            .item("New Branch From Here…") { actions.git(.newBranch(from: branch.name)) },
        ]
        return verbs
    }

    /// A folder opens; a branch compares with the checked-out one (GIT-U3).
    private func press() {
        switch OvergitRowTap.branch(isFolder: node.isFolder, branch: node.branch?.name, current: current) {
        case .toggle: onToggle()
        case .compare(let base, let head): actions.compare(base, head)
        case .none: break
        }
    }

    private var glyph: String {
        guard let branch = node.branch else { return isOpen ? "folder" : "folder.fill" }
        return branch.isRemote ? "cloud" : (isCurrent ? "checkmark.circle" : "arrow.triangle.branch")
    }

    private func count(_ symbol: String, _ number: Int) -> some View {
        HStack(spacing: 1) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(7), weight: .semibold))
            Text(verbatim: "\(number)").font(.system(size: ChromeMetrics.text(9), design: .monospaced))
        }
        .foregroundStyle(theme.text3)
    }
}

/// An open pull request, as the list shows it.
package struct PullRequestRowView: View {
    package let pullRequest: PullRequestSummary
    package let isCurrent: Bool
    @ObservedObject package var theme: ChromeTheme
    package let onOpen: () -> Void
    package let onOpenExternally: () -> Void
    package var onReview: () -> Void = {}
    /// New Task from This Pull Request (GIT-G12): its head in a worktree of its own.
    package var onNewTask: () -> Void = {}
    /// gh's login, for "your review is requested".
    package var me: String?
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 6) {
            Text(verbatim: "#\(pullRequest.number)")
                .font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                .foregroundStyle(StatePill.color(pullRequest.state))
                .frame(width: 38, alignment: .trailing)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: pullRequest.title)
                    .font(.system(size: ChromeMetrics.text(12), weight: isCurrent ? .semibold : .regular))
                    .foregroundStyle(isCurrent ? theme.text : theme.text2)
                    .lineLimit(1).truncationMode(.tail)
                Text(verbatim: pullRequest.branch)
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                    .lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 0)
            ForEach(Self.marks(pullRequest, me: me), id: \.symbol) { mark in
                Image(systemName: mark.symbol).font(.system(size: ChromeMetrics.text(9))).foregroundStyle(color(mark.tone)).help(mark.help)
            }
            CIGlyph(overall: pullRequest.checks.overall).font(.system(size: ChromeMetrics.text(9)))
        }
        .padding(.leading, 20)
        .padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(34))
        .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: onOpen)
        .help(([("#\(pullRequest.number) \(pullRequest.title)")] + Self.marks(pullRequest, me: me).map(\.help)).joined(separator: "\n"))
        .contextMenu {
            Button("Review Changes", action: onReview)
            Button("New Task from This Pull Request…", action: onNewTask)
            Button("Open on GitHub", action: onOpenExternally)
        }
        // GIT-U15: one element, a button that opens it; the marks and CI said.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
            Text(verbatim: GitRowSpeech.pullRequest(pullRequest, isCurrent: isCurrent, marks: Self.marks(pullRequest, me: me).map(\.help)))
        )
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default, onOpen)
        .overgitRowActions([
            .item("Review Changes") { onReview() }, .item("New Task from This Pull Request…") { onNewTask() },
            .item("Open on GitHub") { onOpenExternally() },
        ])
        .accessibilityIdentifier("overgit.pullRequest.\(pullRequest.number)")
    }
}

extension PullRequestRowView {
    package enum Tone { case good, warn, bad, accent }

    /// What the row says beside CI (GIT-G4): your review asked, the review
    /// verdict, a conflict with its base — from the list's own fields. Pure.
    package static func marks(_ pr: PullRequestSummary, me: String?) -> [(symbol: String, tone: Tone, help: String)] {
        var marks: [(symbol: String, tone: Tone, help: String)] = []
        if pr.asks(me), pr.author?.caseInsensitiveCompare(me ?? "") != .orderedSame {
            marks.append(("person.crop.circle.badge.questionmark", .accent, "Your review is requested"))
        }
        switch pr.reviewDecision {
        case .approved?: marks.append(("checkmark.seal", .good, "Approved"))
        case .changesRequested?: marks.append(("exclamationmark.bubble", .warn, "Changes requested"))
        case .reviewRequired?, nil: break
        }
        if pr.mergeable == .conflicting { marks.append(("arrow.triangle.merge", .bad, "Conflicts with its base branch")) }
        return marks
    }

    private func color(_ tone: Tone) -> Color {
        switch tone {
        case .good: theme.greenText
        case .warn: theme.orangeText
        case .bad: DiffColors.removed
        case .accent: theme.accentText
        }
    }
}

package struct StashRowView: View {
    package let stash: Stash
    @ObservedObject package var theme: ChromeTheme
    package let actions: OvergitActions
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "tray.full").font(.system(size: ChromeMetrics.text(10))).frame(width: 14).foregroundStyle(theme.text3)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: stash.subject)
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.tail)
                Text(verbatim: "\(stash.ref) · \(stash.relative)")
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            }
            Spacer(minLength: 0)
        }
        .padding(.leading, 20)
        .padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(34))
        .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { actions.showStash(stash) }
        .help("\(stash.subject)\nClick to see its changes before applying it (untracked files it holds aren't listed)" as String)
        .contextMenu {
            Button("Show Changes") { actions.showStash(stash) }
            Divider()
            Button("Pop") { actions.git(.popStash(stash)) }
            Button("Apply") { actions.applyStash(stash) }
            Button("Drop…", role: .destructive) { actions.dropStash(stash) }
        }
        // GIT-U15: one element, a button that shows its changes.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: GitRowSpeech.stash(stash)))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { actions.showStash(stash) }
        .overgitRowActions([
            .item("Pop") { actions.git(.popStash(stash)) }, .item("Apply") { actions.applyStash(stash) },
            .item("Drop…", destructive: true) { actions.dropStash(stash) },
        ])
        .accessibilityIdentifier("overgit.stash.\(stash.ref)")
    }
}

extension CommitRowView where Extra == EmptyView {
    package init(commit: Commit, row: GraphRow?, lanes: Int, isSelected: Bool, theme: ChromeTheme, onOpen: @escaping () -> Void) {
        self.init(commit: commit, row: row, lanes: lanes, isSelected: isSelected, theme: theme, onOpen: onOpen) { EmptyView() }
    }
}
