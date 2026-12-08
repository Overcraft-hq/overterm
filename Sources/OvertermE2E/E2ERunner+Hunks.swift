#if E2E
import AppKit
import Foundation

/// One hunk staged, unstaged and discarded from the open changes pane, in a
/// real repository (P13, GIT-G1): two edits far apart in one file are two
/// hunks, each its own patch.
extension E2ERunner {
    func hunkStagingChecks(_ repo: URL) async {
        let diff = app.diff
        let twenty = (1...20).map { "line \($0)" }.joined(separator: "\n") + "\n"
        let file = repo.appendingPathComponent("h.txt")
        try? twenty.write(to: file, atomically: true, encoding: .utf8)
        _ = try? await git(["add", "h.txt"], in: repo)
        _ = try? await git(["-c", "user.email=e2e@example.test", "-c", "user.name=e2e", "commit", "-q", "-m", "twenty lines"], in: repo)
        try? twenty.replacingOccurrences(of: "line 2\n", with: "line two\n").replacingOccurrences(of: "line 18\n", with: "line eighteen\n")
            .write(to: file, atomically: true, encoding: .utf8)
        func hunks() -> [DiffModel.DiffHunk] {
            guard let card = diff.diffs["h.txt"] else { return [] }
            return card.lines.compactMap { card.hunks[$0.id] }
        }
        check("two edits far apart are two hunks, each with its buttons", await eventually(8) { hunks().count == 2 }, "\(hunks().count)")
        guard let first = hunks().first else { return }
        let staged = await diff.apply(first, .stage)
        let partial = await eventually(5) { diff.files.first { $0.path == "h.txt" }?.stageState == .partial }
        check("Stage takes that hunk alone", staged && partial, diff.actionError ?? "")
        let cached = (try? await Git.run(["diff", "--cached"], in: repo)) ?? ""
        check("the index has it, not the other", cached.contains("+line two") && !cached.contains("eighteen"), cached)
        check("the card says what is staged and what isn't", await eventually(5) { diff.diffs["h.txt"]?.unstagedFrom != nil })
        if let back = hunks().first(where: { $0.side == .staged }) {
            let unstaged = await diff.apply(back, .unstage)
            let none = await eventually(5) { diff.files.first { $0.path == "h.txt" }?.stageState == ChangedFile.StageState.none }
            check("Unstage takes it back out", unstaged && none)
        }
        _ = await eventually(5) { hunks().count == 2 && hunks().allSatisfy { $0.side == .unstaged } }
        if let second = hunks().last {
            _ = await diff.apply(second, .discard)
            let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            check("Discard takes only that part of the file back", text.contains("line two\n") && text.contains("line 18\n") && !text.contains("eighteen"), text)
            // Its patch again, the part already gone: git refuses, and the
            // pane says so with the commit composer closed.
            let again = await diff.apply(second, .discard)
            check("a hunk that no longer applies fails", !again && diff.actionError != nil)
            // SwiftUI's accessibility tree, built only while asked for.
            Self.accessibilityTree(true)
            let said = await eventually(5) {
                guard let root = self.window.contentView, let error = diff.actionError else { return false }
                return Self.accessibilityElement("diff.actionError", in: root)?.text.contains(error) == true
            }
            Self.accessibilityTree(false)
            check("and the pane shows why, the composer closed", said, diff.actionError ?? "no error")
        }
        // Back as it was, for the scenario's next checks.
        _ = try? await git(["checkout", "--", "h.txt"], in: repo)
        _ = await eventually(5) { diff.files.isEmpty }
        await lineStagingChecks(repo)
    }

    /// Lines of one hunk picked, then staged, unstaged and discarded alone
    /// (issue-tracker#62): three edits next to each other are one hunk.
    func lineStagingChecks(_ repo: URL) async {
        let diff = app.diff
        let file = repo.appendingPathComponent("h.txt")
        let twenty = (1...20).map { "line \($0)" }.joined(separator: "\n") + "\n"
        try? twenty.replacingOccurrences(of: "line 3\n", with: "line three\n").replacingOccurrences(of: "line 5\n", with: "line five\n")
            .write(to: file, atomically: true, encoding: .utf8)
        func changed(_ text: String, _ kind: DiffLine.Kind) -> Int? {
            diff.diffs["h.txt"]?.lines.first { $0.kind == kind && $0.text == text }?.id
        }
        check("the edits are one hunk, its lines pickable", await eventually(8) { diff.diffs["h.txt"].map { $0.hunks.count == 1 && !$0.hunkOf.isEmpty } == true })
        // Stage two lines: line 3 → line three, by a click and a ⇧-click.
        guard let removed = changed("line 3", .removed), let added = changed("line three", .added) else { return check("the hunk's lines", false) }
        diff.pick(removed, in: "h.txt", extend: false)
        diff.pick(added, in: "h.txt", extend: true)
        check("a click and a ⇧-click pick two lines", diff.pickedLines["h.txt"]?.count == 2)
        let staged = await diff.applyLines(.stage, in: "h.txt")
        let cached = (try? await Git.run(["diff", "--cached"], in: repo)) ?? ""
        check("Stage Lines puts only those two in the index", staged && cached.contains("-line 3\n+line three\n") && !cached.contains("five"), diff.actionError ?? cached)
        let index = (try? await Git.run(["show", ":h.txt"], in: repo)) ?? ""
        check("the index's file has that change alone", index == twenty.replacingOccurrences(of: "line 3\n", with: "line three\n"), index)
        // Unstage one: the added line out of the index, the removed one stays out.
        check("the staged part shows", await eventually(5) { diff.diffs["h.txt"]?.unstagedFrom != nil })
        let stagedAdded = diff.diffs["h.txt"].flatMap { d in d.lines.first { $0.kind == .added && $0.text == "line three" && d.hunks[d.hunkOf[$0.id] ?? -1]?.side == .staged }?.id }
        if let stagedAdded {
            diff.pick(stagedAdded, in: "h.txt", extend: false)
            let unstaged = await diff.applyLines(.unstage, in: "h.txt")
            let after = (try? await Git.run(["show", ":h.txt"], in: repo)) ?? ""
            check("Unstage Lines takes that one line out of the index", unstaged && !after.contains("line three") && !after.contains("line 3\n"), diff.actionError ?? after)
        } else {
            check("the staged added line", false)
        }
        // Discard one: line 5's edit out of the file, the rest kept.
        func unstagedLine(_ text: String, _ kind: DiffLine.Kind) -> Int? {
            guard let card = diff.diffs["h.txt"], let id = changed(text, kind), let hunk = card.hunkOf[id] else { return nil }
            return card.hunks[hunk]?.side == .unstaged ? id : nil
        }
        _ = await eventually(5) { unstagedLine("line five", .added) != nil }
        if let five = unstagedLine("line five", .added), let old = unstagedLine("line 5", .removed) {
            diff.pick(five, in: "h.txt", extend: false)
            diff.pick(old, in: "h.txt", extend: false)
            // As the pane does: cut when asked, applied once confirmed.
            var discarded = false
            if let hunk = diff.linesHunk(.discard, in: "h.txt") { discarded = await diff.apply(hunk, .discard, in: diff.root) }
            let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            check("Discard Lines takes only those lines back", discarded && text.contains("line 5\n") && text.contains("line three\n"), diff.actionError ?? text)
        } else {
            check("line five not staged", false)
        }
        _ = try? await git(["reset", "-q"], in: repo)
        _ = try? await git(["checkout", "--", "h.txt"], in: repo)
        _ = await eventually(5) { diff.files.isEmpty }
    }
}
#endif
