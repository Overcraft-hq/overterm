#if E2E
import AppKit
import Foundation

/// By Reason (GIT-N3), in the `why` scenario's worktree: a.txt's hunk under
/// what Claude said making it, b.txt's — no session edited it — apart; the
/// pane draws both; Commit Alone stages a.txt's alone, the message filled
/// in, and the commit leaves b.txt as it was.
extension E2ERunner {
    func reasonGroupChecks(_ worktree: URL, reason: String) async {
        let diff = app.diff
        diff.choose(.uncommitted)
        diff.groupByReason = true
        let reasons = { diff.reasonGroups.map { $0.reason?.text } }
        check(
            "By Reason: a.txt's change under Claude's words, b.txt's apart",
            await eventually(8) { reasons() == [reason, nil] }, "\(reasons())")
        check(
            "each with its file and lines",
            diff.reasonGroups.first?.items.map(\.path) == ["a.txt"] && diff.reasonGroups.last?.items.map(\.path) == ["b.txt"],
            "\(diff.reasonGroups.map { $0.items.map(\.label) })")

        Self.accessibilityTree(true)
        let drawn = await eventually(5) {
            guard let root = self.window.contentView,
                let card = Self.accessibilityElement("changes.reason.0", in: root)
            else { return false }
            return card.text.contains(reason) && card.text.contains("Commit Alone")
        }
        Self.accessibilityTree(false)
        check("the pane draws the reason's card with Commit Alone", drawn)

        // Draft (GIT-N4): nothing staged, the message for everything —
        // a.txt's reason leads; b.txt, which no session edited, says nothing.
        diff.commitDraft = ""
        let drafted = await diff.draftCommitMessage()
        check(
            "Draft writes the message from the reason Claude gave",
            drafted && diff.commitDraft == ReasonGroups.message(reason), diff.commitDraft)
        diff.commitDraft = "typed by hand"
        let kept = await diff.draftCommitMessage()
        check("and never replaces a message typed by hand", !kept && !diff.canDraftMessage && diff.commitDraft == "typed by hand", diff.commitDraft)

        guard let group = diff.reasonGroups.first, group.reason != nil else { return }
        diff.commitDraft = ""
        let alone = await diff.commitAlone(group)
        let cached = (try? await Git.run(["diff", "--cached", "--name-only"], in: worktree)) ?? ""
        check("Commit Alone stages that reason alone", alone && cached.split(separator: "\n") == ["a.txt"], "\(cached) \(diff.actionError ?? "")")
        check(
            "and opens the composer with its message",
            diff.composing && diff.commitDraft == ReasonGroups.message(reason) && !diff.commitDraft.isEmpty, diff.commitDraft)
        let committed = await diff.commitDraftNow()
        let left = (try? await Git.run(["status", "--porcelain"], in: worktree)) ?? ""
        check("committed, b.txt is left as it was", committed && left.contains(" M b.txt") && !left.contains("a.txt"), left)
        check("only b.txt's group is left", await eventually(5) { reasons() == [nil] }, "\(reasons())")
        diff.composing = false
        diff.groupByReason = false
    }
}
#endif
