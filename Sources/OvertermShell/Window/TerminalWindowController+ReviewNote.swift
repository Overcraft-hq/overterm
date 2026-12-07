import AppKit

/// NOTE-N7: a pull request's review note in the vault — its title, link and
/// changed files as a checklist, from gh — and the note posted back as a
/// comment, shown whole and asked first: a comment is a public write.
extension TerminalWindowController {
    /// View ▸ Notes ▸ Review Note for This Pull Request: the pull request
    /// the pane shows, else the selected tab's branch's.
    @objc package func openReviewNote(_ sender: Any?) {
        openReviewNote(number: pullRequest.detail?.summary.number)
    }

    /// Its note opened — written the first time, never over one that is
    /// there — `number` in the pane's checkout, nil the branch's own.
    package func openReviewNote(number: Int?) {
        guard Settings.shared.notesEnabled else { return }
        guard let root = number != nil ? pullRequest.root ?? diff.root : diff.root else {
            return sayNotes("A review note is a pull request's: open a tab in its checkout first.")
        }
        Task { @MainActor [weak self] in
            var arguments = ["pr", "view"]
            if let number { arguments.append(String(number)) }
            arguments += ["--json", PullRequestNote.viewFields]
            let facts: PullRequestNote.Facts?
            do {
                facts = PullRequestNote.facts(fromJSON: try await GitHub.run(arguments, in: root, timeout: 30))
            } catch {
                self?.sayNotes("No pull request to write a review note for — \(error.localizedDescription)")
                return
            }
            guard let self else { return }
            guard let facts else { return self.sayNotes("gh's answer about the pull request couldn't be read.") }
            let repo = BranchNotes.shared.repo(of: root) ?? root.lastPathComponent
            let notes = self.notes
            let url = notes.vault.root.appendingPathComponent(PullRequestNote.path(repo: repo, number: facts.number))
            do {
                try notes.vault.checkWritable(url)
                // Added, never written over: a note there — made since, by
                // Obsidian or iCloud — is the one opened.
                do {
                    try NoteFiles.add(PullRequestNote.text(facts, repo: repo, checkout: root.path, date: Date()), to: url)
                    notes.reload()
                } catch let error as CocoaError where error.code == .fileWriteFileExists {}
                self.openNote(url)
            } catch {
                self.reportNotesError(error)
            }
        }
    }

    /// View ▸ Notes ▸ Post Review Note as a Comment…: the note in front —
    /// its `pr` property's pull request, checked in its checkout to be the
    /// one its link names — without its properties, shown whole and asked,
    /// then `gh pr comment`.
    @objc package func postReviewNote(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        guard let editor, let buffer = editor.active, buffer.isNote else {
            return sayNotes("Open a review note in the editor first — Review Note for This Pull Request makes one.")
        }
        let text = buffer.storage.string
        guard let pr = PullRequestNote.pullRequest(of: text) else {
            return sayNotes("This note names no pull request: a review note says which in its pr property.")
        }
        // The link says which repository's pull request: a number alone
        // would go to whichever repository the checkout's gh answers for.
        guard let link = pr.url, let reference = PullRequestNote.reference(link) else {
            return sayNotes(
                "This note names pull request #\(pr.number) but not its link: a review note says which in its url property — Review Note for This Pull Request writes both.")
        }
        guard reference.hasSuffix("#\(pr.number)") else {
            return sayNotes("This note's pr property says #\(pr.number), its url \(link): nothing was posted.")
        }
        guard let body = PullRequestNote.comment(from: text) else { return sayNotes("The note says nothing to post yet.") }
        guard let root = editor.noteCheckout(of: buffer) ?? diff.root else {
            return sayNotes("Pull request #\(pr.number) is a repository's: open a tab in its checkout first.")
        }
        let number = pr.number
        Task { @MainActor [weak self] in
            // The checkout's repository has that pull request, at the link the note was written for.
            let answer = try? await GitHub.run(["pr", "view", "\(number)", "--json", "url"], in: root, timeout: 30)
            let found = answer.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }?["url"] as? String
            guard let self else { return }
            guard PullRequestNote.sameLink(found, link) else {
                return self.sayNotes(
                    "Pull request #\(number) in \((root.path as NSString).abbreviatingWithTildeInPath) isn't the one this note was written for — nothing was posted.")
            }
            let confirmation = WriteConfirmation(
                title: "Post this note as a comment on \(reference)?",
                scope: "GitHub · \(link) · a comment everyone who can read the pull request sees",
                detail: "Posted as it reads here — the note without its properties:\n\n" + body, button: "Post")
            guard await confirmation.ask(on: self.window) != nil else { return }
            do {
                _ = try await GitHub.run(["pr", "comment", "\(number)", "--body", body], in: root, timeout: 60)
                if self.pullRequest.detail?.summary.number == number { await self.pullRequest.refresh() }
            } catch {
                self.sayNotes("Not posted — \(error.localizedDescription)")
            }
        }
    }
}
