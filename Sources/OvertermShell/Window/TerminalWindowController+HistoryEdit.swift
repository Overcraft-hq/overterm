import AppKit
import OvertermCore

/// An earlier commit of the current branch reworded, squashed, fixed up or
/// dropped (GIT-G13): `git rebase -i` over a todo `OvergitHistoryEdit`
/// writes, given to git as its sequence editor. Always asked first, the
/// commits made again counted and those a remote has named. A rebase that
/// stops on a conflict leaves the panel's Continue/Abort strip, as any other.
extension TerminalWindowController {
    func editHistory(_ commit: Commit, _ edit: OvergitHistoryEdit, root: URL, branch: String, answer: String?, confirmed: Bool) async -> Bool {
        let command = OvergitCommand.editHistory(commit, edit)
        let title = edit.title(commit)
        let failure = "Couldn’t " + title.prefix(1).lowercased() + title.dropFirst()
        func sure(_ button: String, _ asked: (title: String, detail: String)) async -> Bool {
            confirmed ? true : await confirmGit(asked.title, asked.detail, button: button, in: root, on: branch)
        }
        let plan: HistoryEditPlan
        switch await historyEditPlan(commit, edit, root: root, branch: branch) {
        case .success(let made): plan = made
        case .failure(let refusal):
            alert(failure, refusal.reason)
            return false
        }
        let (base, commits, oldest, asked) = (plan.base, plan.commits, plan.oldest, plan.asked)

        var message: String?
        switch edit {
        case .reword:
            let current = (try? await Git.run(OvergitHistoryEdit.messageArguments(commit.sha), in: root)) ?? commit.subject
            if let answer {
                message = answer
            } else {
                message = await promptForMessage(asked.title, asked.detail, initial: current.trimmingCharacters(in: .whitespacesAndNewlines))
            }
            guard let text = message?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return false }
            message = text + "\n"
        case .squashIntoParent:
            guard await sure("Squash", asked) else { return false }
            let parent = (try? await Git.run(OvergitHistoryEdit.messageArguments(oldest), in: root)) ?? ""
            let own = (try? await Git.run(OvergitHistoryEdit.messageArguments(commit.sha), in: root)) ?? commit.subject
            message = OvergitHistoryEdit.squashedMessage(parent: parent, commit: own)
        case .fixup:
            guard await sure("Fix Up", asked) else { return false }
        case .drop:
            guard await sure("Drop", asked) else { return false }
        }

        // The todo and the message: a folder of their own, 0700, gone after the run.
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-rebase-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            var amend: String?
            if let message {
                let file = folder.appendingPathComponent("message")
                try message.write(to: file, atomically: true, encoding: .utf8)
                amend = OvergitHistoryEdit.amendCommand(message: file)
            }
            guard let todo = edit.todo(commit: commit.sha, commits: commits, amend: amend) else {
                alert(failure, "\(commit.shortSHA) can’t be edited that way here.")
                return false
            }
            let todoFile = folder.appendingPathComponent("todo")
            try todo.write(to: todoFile, atomically: true, encoding: .utf8)
            return await runGit(
                OvergitHistoryEdit.rebaseArguments(base: base), in: root, command: command, failure: failure,
                environment: OvergitHistoryEdit.environment(todo: todoFile))
        } catch {
            alert(failure, error.localizedDescription)
            return false
        }
    }

    /// Why an edit isn't done, said in the alert.
    package struct HistoryEditRefusal: Error { package let reason: String }

    /// What an edit rewrites: from `base` (nil: the root), the commits oldest
    /// first, the oldest one changed, and what it asks.
    package struct HistoryEditPlan {
        package let base: String?
        package let commits: [String]
        package let oldest: String
        package let asked: (title: String, detail: String)
    }

    /// Everything read before asking; the scenarios read the question here.
    package func historyEditPlan(_ commit: Commit, _ edit: OvergitHistoryEdit, root: URL, branch: String) async -> Result<HistoryEditPlan, HistoryEditRefusal> {
        func refuse(_ reason: String) -> Result<HistoryEditPlan, HistoryEditRefusal> { .failure(HistoryEditRefusal(reason: reason)) }
        guard !commit.isMerge else { return refuse("\(commit.shortSHA) is a merge: only plain commits are edited here.") }
        guard overgit.inProgress == nil else { return refuse("Finish or abort what git is in the middle of first.") }
        guard let oldest = edit.oldest(commit) else { return refuse("\(commit.shortSHA) has no parent to go into.") }
        // The rebase starts at the oldest changed commit's parent; a root commit's rebase is --root.
        guard let parentLine = try? await Git.run(OvergitHistoryEdit.parentArguments(oldest), in: root) else {
            return refuse("git couldn’t read \(String(oldest.prefix(7))).")
        }
        let base = parentLine.split(whereSeparator: \.isWhitespace).dropFirst().first.map(String.init)
        guard let range = try? await Git.run(OvergitHistoryEdit.rangeArguments(base: base), in: root) else {
            return refuse("git couldn’t list \(branch)’s commits.")
        }
        guard let commits = OvergitHistoryEdit.linear(range) else {
            return refuse("A merge comes after it on \(branch): editing here would flatten it. Use git rebase --rebase-merges in a terminal.")
        }
        guard commits.contains(commit.sha), commits.contains(oldest) else { return refuse("\(commit.shortSHA) isn’t on \(branch).") }
        // Asked always: how many are made again, how many of those are pushed.
        // Unreadable: counted as all pushed — asking too loudly is the cheap mistake.
        let unpushed =
            (try? await Git.run(OvergitHistoryEdit.unpushedArguments(base: base), in: root)).flatMap {
                Int($0.trimmingCharacters(in: .whitespacesAndNewlines))
            } ?? 0
        let asked = edit.question(commit, branch: branch, rewritten: commits.count, pushed: max(0, commits.count - unpushed))
        return .success(HistoryEditPlan(base: base, commits: commits, oldest: oldest, asked: asked))
    }

    /// A commit message, several lines, in a sheet; nil when cancelled.
    func promptForMessage(_ title: String, _ detail: String, initial: String) async -> String? {
        guard let window else { return nil }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        let scroll = NSTextView.scrollableTextView()
        scroll.frame = NSRect(x: 0, y: 0, width: 360, height: 120)
        scroll.borderType = .bezelBorder
        let text = scroll.documentView as? NSTextView
        text?.string = initial
        text?.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        text?.isRichText = false
        text?.isAutomaticQuoteSubstitutionEnabled = false
        text?.isAutomaticDashSubstitutionEnabled = false
        text?.setAccessibilityLabel("Commit message")
        alert.accessoryView = scroll
        alert.addButton(withTitle: "Reword")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = text
        let response = await alert.beginSheetModal(for: window)
        return response == .alertFirstButtonReturn ? text?.string : nil
    }
}
