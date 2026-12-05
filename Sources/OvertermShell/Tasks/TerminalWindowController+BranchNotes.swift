import AppKit
import Combine
import Foundation

/// NOTE-N1: the branch note as the task's context. What `BranchNotes`
/// knows comes from the index the vault already loaded — no read of its
/// own — and from this window's worktree list; a note is opened and read
/// here, through `NoteFiles`.
extension TerminalWindowController {
    /// The index's branch notes, once for the app; and this window's
    /// worktrees named by their repository.
    func installBranchNotes() {
        Self.installBranchNoteIndex()
        worktrees.$worktrees
            .sink { BranchNotes.shared.noteRepository($0) }
            .store(in: &cancellables)
    }

    private static var branchNoteIndex: AnyCancellable?

    private static func installBranchNoteIndex() {
        guard branchNoteIndex == nil else { return }
        let notes = NotesModel.shared
        branchNoteIndex = notes.$index.sink { index in BranchNotes.shared.update(branchNotes(in: index)) }
        BranchNotes.shared.open = { path in
            // The front window's editor; the first one's when none is key.
            let window =
                (NSApp.keyWindow?.windowController as? TerminalWindowController)
                ?? (NSApp.orderedWindows.first { $0.windowController is TerminalWindowController }?.windowController as? TerminalWindowController)
            window?.openNote(NotesModel.shared.vault.root.appendingPathComponent(path))
        }
        BranchNotes.shared.read = { path in await readBranchNote(path) }
    }

    /// Every note under `Branches/`, with its open tasks. Pure.
    package nonisolated static func branchNotes(in index: NotesIndex) -> [String: [String]] {
        var notes: [String: [String]] = [:]
        for (path, entry) in index.notes where path.hasPrefix("Branches/") && path.lowercased().hasSuffix(".md") {
            notes[path] = entry.document.tasks.filter { !$0.isDone }.map(\.text)
        }
        return notes
    }

    /// A branch note's text, read off the main thread through `NoteFiles`
    /// (an iCloud placeholder waited for); nil when it isn't in the index.
    package static func readBranchNote(_ path: String) async -> String? {
        guard BranchNotes.shared.notes[path] != nil else { return nil }
        let url = NotesModel.shared.vault.root.appendingPathComponent(path)
        return await Task.detached(priority: .userInitiated) { try? NoteFiles.read(url) }.value
    }

    /// New Task's offer: the branch's note, as the agent's first prompt —
    /// its Brief section, else its text.
    package func branchNoteBrief(repo: URL, branch: String) async -> String? {
        let name = BranchNotes.shared.repo(of: repo) ?? BranchNotes.repoName(main: repo)
        guard let path = BranchNotes.shared.note(repo: name, branch: branch.trimmingCharacters(in: .whitespaces)),
            let text = await Self.readBranchNote(path)
        else { return nil }
        let brief = BranchNoteBrief.brief(from: text)
        return brief.isEmpty ? nil : brief
    }

    /// The note of a worktree's branch, opened; made the first time, as
    /// the palette's Open Branch Note does.
    package func openBranchNote(of worktree: Worktree) {
        if let path = BranchNotes.shared.note(checkout: worktree.path, branch: worktree.branch) {
            return openNote(notes.vault.root.appendingPathComponent(path))
        }
        openBranchNote(in: worktree.path)
    }
}
