import Foundation

/// By Reason (GIT-N3): the hunks not staged yet, under the reason the agent
/// gave for the edit that made them (`ReasonGroups`); one reason staged —
/// into the index alone, the files never touched — and committed with its
/// message filled in.
extension DiffModel {
    /// Edits of one file kept for matching: a long session edits a file
    /// many times, and only the newest few still cover lines that changed.
    package nonisolated static let maxEditsPerFile = 200

    /// What is not staged, read again — one `git diff` of the checkout,
    /// index to files — while By Reason shows on Uncommitted.
    package func loadReasonGroups() async {
        guard groupByReason, panelVisible, let root else {
            reasonChanges = []
            return
        }
        let shown = files
        let tracked = shown.filter { $0.kind != .untracked }.map(\.path)
        let untracked = shown.filter { $0.kind == .untracked }.map(\.path)
        var text = ""
        if !tracked.isEmpty {
            // Paths as they are: a quoted one would match none of `files`.
            let arguments = ["-c", "core.quotePath=false"] + Self.uncommittedDiffArguments(staged: false, paths: [])
            text = (try? await Git.run(arguments, in: root, success: [0, 1])) ?? ""
        }
        guard root == self.root else { return }
        let read = await Task.detached(priority: .userInitiated) {
            ReasonGroups.files(diff: text, paths: tracked) + untracked.map { ReasonGroups.FileChanges(path: $0, untracked: true) }
        }.value
        guard root == self.root, groupByReason else { return }
        if read != reasonChanges { reasonChanges = read }
    }

    /// Overgit's By Reason: the changes pane's uncommitted list, grouped.
    package func showByReason() {
        if scope != .uncommitted { choose(.uncommitted) }
        groupByReason = true
    }

    /// The groups again, from what was read and the edits known now.
    func regroup() {
        let groups = groupByReason ? ReasonGroups.groups(reasonChanges, edits: edits) : []
        if groups != reasonGroups { reasonGroups = groups }
    }

    /// One reason's hunks into the index — one patch, applied whole or not
    /// at all — and its untracked files added. The files stay as they are.
    @discardableResult
    package func stage(_ group: ReasonGroups.Group) async -> Bool {
        let (patch, untracked) = ReasonGroups.patch(for: group, in: reasonChanges)
        guard !patch.isEmpty || !untracked.isEmpty else {
            actionError = "Nothing of this reason is left to stage."
            return false
        }
        if !patch.isEmpty {
            let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-reason-\(UUID().uuidString).patch")
            do {
                try Data(patch.utf8).write(to: file)
            } catch {
                actionError = error.localizedDescription
                return false
            }
            defer { try? FileManager.default.removeItem(at: file) }
            guard await perform(Self.applyArguments(.stage, patch: file.path)) else { return false }
        }
        if !untracked.isEmpty {
            guard await perform(["add", "--"] + untracked) else { return false }
        }
        return true
    }

    /// Commit Alone: this reason, and nothing else, staged — what was
    /// staged before goes back to the files' unstaged changes, kept — the
    /// composer opened with its message filled in (a message typed by hand
    /// is kept). Committing is still the person's press.
    @discardableResult
    package func commitAlone(_ group: ReasonGroups.Group) async -> Bool {
        var target = group
        if stagedCount > 0 {
            await unstageAll()
            await refresh()
            // The hunks are counted against the index, which just changed.
            guard let again = reasonGroups.first(where: { $0.id == group.id }) else {
                actionError = "This reason's changes moved while the rest was unstaged; nothing was staged."
                return false
            }
            target = again
        }
        guard await stage(target) else { return false }
        // Counted again before the composer shows: with the old count (none
        // staged) its Commit would commit everything.
        await refresh()
        let draft = commitDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        if draft.isEmpty || draft == prefilledDraft, !target.message.isEmpty {
            commitDraft = target.message
            prefilledDraft = target.message
        }
        composing = true
        return true
    }
}
