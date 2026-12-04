import AppKit
import SwiftUI

/// Overgit's Changes by keyboard (GIT-U1): the rows in the order they are
/// drawn, where the keyboard goes when Space moves one to the other group,
/// and each row's menu as one list — the right-click menu and `m`'s.
package enum OvergitChangeList {
    /// A conflicted path is listed under Conflicts alone: status gives it
    /// both a staged and an unstaged letter.
    package static func staged(_ files: [ChangedFile]) -> [ChangedFile] {
        files.filter { $0.isStaged && $0.kind != .conflicted }
    }

    package static func unstaged(_ files: [ChangedFile]) -> [ChangedFile] {
        files.filter { (!$0.isStaged || $0.hasUnstaged) && $0.kind != .conflicted }
    }

    /// Conflicts, then Staged, then Changes — as `OvergitChanges` draws them.
    package static func keyItems(files: [ChangedFile], conflicts: ConflictProgress?) -> [OvergitModel.KeyItem] {
        (conflicts?.unresolved.map { .conflict($0.path) } ?? [])
            + staged(files).map { .change($0.path, staged: true) }
            + unstaged(files).map { .change($0.path, staged: false) }
    }

    /// Where the keyboard stands once Space has staged, unstaged or resolved
    /// `item`: the next row of its group, else the one before — so Space
    /// down a list stages it file by file — else the file in its new group.
    package static func after(toggling item: OvergitModel.KeyItem, in items: [OvergitModel.KeyItem]) -> OvergitModel.KeyItem? {
        func group(_ other: OvergitModel.KeyItem) -> Bool {
            switch (item, other) {
            case (.conflict, .conflict): true
            case (.change(_, let a), .change(_, let b)): a == b
            default: false
            }
        }
        let peers = items.filter(group)
        if let at = peers.firstIndex(of: item) {
            if at + 1 < peers.count { return peers[at + 1] }
            if at > 0 { return peers[at - 1] }
        }
        switch item {
        case .conflict(let path): return .change(path, staged: true)
        case .change(let path, let staged): return .change(path, staged: !staged)
        default: return nil
        }
    }
}

/// One entry of a row's menu, drawn by SwiftUI for the right click and by
/// AppKit for the keyboard's `m` — the same list, never two.
package indirect enum OvergitMenuEntry {
    case item(String, destructive: Bool = false, action: @MainActor () -> Void)
    case divider
    case submenu(String, [OvergitMenuEntry])

    package var title: String? {
        switch self {
        case .item(let title, _, _), .submenu(let title, _): title
        case .divider: nil
        }
    }

    /// The titles, depth first — what the tests read.
    package static func titles(_ entries: [OvergitMenuEntry]) -> [String] {
        entries.flatMap { entry -> [String] in
            switch entry {
            case .item(let title, _, _): [title]
            case .divider: ["—"]
            case .submenu(let title, let children): [title] + titles(children).map { "\(title) ▸ \($0)" }
            }
        }
    }

    @MainActor package static func menu(_ entries: [OvergitMenuEntry]) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        for entry in entries {
            switch entry {
            case .item(let title, _, let action): menu.addItem(ClosureMenuItem(title) { MainActor.assumeIsolated { action() } })
            case .divider: menu.addItem(.separator())
            case .submenu(let title, let children):
                let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
                item.submenu = Self.menu(children)
                menu.addItem(item)
            }
        }
        return menu
    }
}

extension OvergitMenuEntry {
    /// Every item, depth first, a submenu's named "Submenu ▸ Item" — a
    /// row's menu as VoiceOver's Actions rotor offers it (GIT-U15).
    package static func actions(_ entries: [OvergitMenuEntry]) -> [(title: String, action: @MainActor () -> Void)] {
        entries.flatMap { entry -> [(title: String, action: @MainActor () -> Void)] in
            switch entry {
            case .item(let title, _, let action): [(title, action)]
            case .divider: []
            case .submenu(let title, let children): actions(children).map { ("\(title) ▸ \($0.title)", $0.action) }
            }
        }
    }
}

extension View {
    /// A row's menu entries as its named accessibility actions.
    package func overgitRowActions(_ entries: [OvergitMenuEntry]) -> some View {
        // SwiftUI hands the actions to AppKit last first: built backwards,
        // the Actions rotor lists them in the menu's order.
        let items = Array(OvergitMenuEntry.actions(entries).reversed())
        return accessibilityActions {
            ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                Button(item.title as String, action: item.action)
            }
        }
    }
}

/// The entries as SwiftUI menu content.
package struct OvergitMenuEntries: View {
    package let entries: [OvergitMenuEntry]

    package init(_ entries: [OvergitMenuEntry]) { self.entries = entries }

    package var body: some View {
        ForEach(Array(entries.enumerated()), id: \.offset) { _, entry in
            switch entry {
            case .item(let title, let destructive, let action):
                Button(title, role: destructive ? .destructive : nil, action: action)
            case .divider:
                Divider()
            case .submenu(let title, let children):
                Menu(title) { OvergitMenuEntries(children) }
            }
        }
    }
}

/// What each row's menu holds.
@MainActor package enum OvergitMenus {
    package static func change(_ file: ChangedFile, staged: Bool, diff: DiffModel, model: OvergitModel, onOpen: @escaping @MainActor () -> Void) -> [OvergitMenuEntry] {
        [
            .item(staged ? "Unstage" : "Stage") { Task { staged ? await diff.unstage(file) : await diff.stage(file) } },
            .item("Open Diff", action: onOpen),
            .divider,
            .item("Discard Changes…", destructive: true) { model.discarding = file },
        ]
    }

    package static func conflict(
        _ file: ChangedFile, diff: DiffModel, model: OvergitModel, onOpen: @escaping @MainActor () -> Void, onOpenDiff: @escaping @MainActor () -> Void
    ) -> [OvergitMenuEntry] {
        let sides = (diff.conflicts?.operation ?? .merge).sideTitles(branch: diff.branch)
        let conflict = MergeConflict(file)
        return [
            .item("Open at First Conflict", action: onOpen),
            .item("Open Diff", action: onOpenDiff),
            .item("Mark Resolved") { resolve(file, diff: diff, model: model) },
            .divider,
            .item(MergeConflict.takeTitle(.ours, conflict, sides)) { model.taking = (file, .ours) },
            .item(MergeConflict.takeTitle(.theirs, conflict, sides)) { model.taking = (file, .theirs) },
        ]
    }

    /// The box, or Space: staged as it is — unless markers are left, asked first.
    package static func resolve(_ file: ChangedFile, diff: DiffModel, model: OvergitModel) {
        if let count = diff.conflicts?.markers[file.path], count.conflicts > 0 {
            model.markingAnyway = file
        } else {
            Task { await diff.markResolved(file) }
        }
    }

    package static func commit(_ commit: Commit, current: String?, model: OvergitModel, actions: OvergitActions) -> [OvergitMenuEntry] {
        review(commit, model: model, actions: actions) + compare(commit.shortSHA, model: model, actions: actions) + git(commit, current: current, actions: actions)
            + history(commit, current: current, line: OvergitHistoryEdit.branchLine(model.commits), actions: actions)
    }

    /// An earlier commit of the current branch edited (GIT-G13): only a
    /// plain commit on the branch's own line, each asked before it runs.
    /// Fix Up offers the older commits of the line, the parent first.
    package static func history(_ commit: Commit, current: String?, line: [Commit], actions: OvergitActions) -> [OvergitMenuEntry] {
        guard current != nil, !commit.isMerge, let index = line.firstIndex(where: { $0.sha == commit.sha }) else { return [] }
        let older = line[(index + 1)...].prefix(10).filter { !$0.isMerge }
        var entries: [OvergitMenuEntry] = [.divider, .item("Reword…") { actions.git(.editHistory(commit, .reword)) }]
        if let parent = older.first, parent.sha == commit.parents.first {
            entries.append(.item("Squash into Parent…") { actions.git(.editHistory(commit, .squashIntoParent)) })
        }
        if !older.isEmpty {
            entries.append(
                .submenu(
                    "Fix Up into",
                    older.enumerated().map { offset, target in
                        let name = offset == 0 ? "Parent — \(target.shortSHA) \(target.subject)" : "\(target.shortSHA) \(target.subject)"
                        return .item(String(name.prefix(70))) { actions.git(.editHistory(commit, .fixup(into: target.sha))) }
                    }))
        }
        entries.append(.item("Drop…", destructive: true) { actions.git(.editHistory(commit, .drop)) })
        return entries
    }

    package static func review(_ commit: Commit, model: OvergitModel, actions: OvergitActions) -> [OvergitMenuEntry] {
        var entries: [OvergitMenuEntry] = [.divider, .item("Review Commit") { actions.reviewCommits(commit.sha, commit.sha) }]
        if let start = model.reviewStart, start.sha != commit.sha {
            entries.append(
                .item("Review Commits \(start.shortSHA)…\(commit.shortSHA)") {
                    actions.reviewCommits(start.sha, commit.sha)
                    model.reviewStart = nil
                })
        }
        entries.append(.item("Select as Start of Review") { model.reviewStart = commit })
        return entries
    }

    package static func compare(_ ref: String, model: OvergitModel, actions: OvergitActions) -> [OvergitMenuEntry] {
        var entries: [OvergitMenuEntry] = [.divider, .item("Compare with Current Branch") { actions.compare("HEAD", ref) }]
        if let picked = model.compareBase, picked != ref {
            entries.append(
                .item("Compare with “\(picked)”") {
                    actions.compare(picked, ref)
                    model.compareBase = nil
                })
        }
        entries.append(.item("Select for Compare") { model.compareBase = ref })
        return entries
    }

    package static func git(_ commit: Commit, current: String?, actions: OvergitActions) -> [OvergitMenuEntry] {
        [
            .divider,
            .item("New Branch Here…") { actions.git(.newBranch(from: commit.sha)) },
            .item("New Tag Here…") { actions.git(.tag(at: commit.sha)) },
            .item("Check Out (Detached)") { actions.git(.checkOutCommit(commit.sha)) },
            .divider,
            .item("Cherry-Pick onto \(current ?? "HEAD")") { actions.git(.cherryPick(commit)) },
            .item("Revert") { actions.git(.revert(commit)) },
            .submenu(
                "Reset \(current ?? "HEAD") to Here",
                [
                    .item("Soft — keep changes staged") { actions.git(.reset(commit, .soft)) },
                    .item("Mixed — keep changes unstaged") { actions.git(.reset(commit, .mixed)) },
                    .item("Hard — discard changes…", destructive: true) { actions.git(.reset(commit, .hard)) },
                ]),
        ]
    }
}

/// Behind the row the keyboard stands on: the view `m`'s menu opens at.
package struct OvergitKeyAnchor: NSViewRepresentable {
    package let model: OvergitModel

    package init(model: OvergitModel) { self.model = model }

    package func makeNSView(context: Context) -> NSView { NSView() }

    package func updateNSView(_ view: NSView, context: Context) { model.keyAnchor = view }
}
