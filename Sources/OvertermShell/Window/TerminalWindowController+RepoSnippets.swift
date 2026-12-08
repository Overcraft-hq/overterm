import AppKit
import Combine
import SwiftUI

/// A repository's own snippets (EDIT-N6): the selected tab's checkout's
/// `.overterm/snippets.json`, listed in the Snippets panel above your own
/// and in ⌘K, labelled; written only by Save to This Repository…, Move to
/// This Repository… and Add Snippet…, each asked first. Agents have no
/// tool for it.
extension TerminalWindowController {
    package func wireRepoSnippets() {
        diff.$root
            .combineLatest(store.$selectedID)
            .sink { [weak self] root, _ in
                // @Published fires before the value lands; the root given is the new one.
                DispatchQueue.main.async { self?.followRepoSnippets(root: root) }
            }
            .store(in: &cancellables)
        sidebarPanel.$snippetsSection
            .sink { [weak self] section in DispatchQueue.main.async { self?.updateRepoSnippetsVisibility(section: section) } }
            .store(in: &cancellables)
        followRepoSnippets(root: diff.root)
    }

    /// The repository's name for a checkout: its main worktree's folder
    /// when the checkout is one of its worktrees, else its own.
    private func followRepoSnippets(root: URL?) {
        // `DiffModel.root` is the tab's folder whether or not it is a
        // repository: only a checkout — a `.git` at its root — has snippets.
        let root = root.flatMap { FileManager.default.fileExists(atPath: $0.appendingPathComponent(".git").path) ? $0 : nil }
        let label = root.map { root in
            let path = root.standardizedFileURL.path
            let isWorktree = worktrees.worktrees.contains { $0.path.standardizedFileURL.path == path }
            return (isWorktree ? worktrees.main?.path.lastPathComponent : nil) ?? root.lastPathComponent
        }
        repoSnippets.follow(root: root, label: label)
    }

    /// Read and followed only while the Snippets list is on screen.
    package func updateRepoSnippetsVisibility(panel: SidebarPanel? = nil, section: SnippetsSection? = nil) {
        let shown =
            sidebarItem?.isCollapsed == false && (panel ?? sidebarPanel.panel) == .snippets
            && (section ?? sidebarPanel.snippetsSection) == .snippets && Settings.shared.snippetsEnabled
        repoSnippets.setVisible(shown)
    }

    // MARK: Writing, asked

    /// Save to This Repository… / Move to This Repository…: asked, then
    /// added to the checkout's file; moved, it then leaves the global list.
    /// Whether it was written.
    @discardableResult
    package func saveSnippetToRepository(_ snippet: Snippet, move: Bool) async -> Bool {
        await writeRepoSnippet(RepoSnippet(name: snippet.name, command: snippet.command), moving: move) { [weak self] in
            if move { self?.snippets.delete(snippet) }
        }
    }

    /// Add Snippet… into the repository's file: the editor, then the question.
    package func addRepoSnippet() {
        guard let label = repoSnippets.label else { return NSSound.beep() }
        presentSheet { close in
            SnippetEditorView(
                snippet: Snippet(name: "", command: ""), isNew: true, title: "New Snippet in \(label)",
                onSave: { [weak self] edited in
                    close()
                    Task { @MainActor in
                        await self?.writeRepoSnippet(RepoSnippet(name: edited.name, command: edited.command), moving: false) {}
                    }
                },
                onCancel: close)
        }
    }

    @discardableResult
    private func writeRepoSnippet(_ entry: RepoSnippet, moving: Bool, written: () -> Void) async -> Bool {
        let window = window
        let (asked, failure) = await repoSnippets.add(entry, moving: moving) { question in await question.ask(on: window) != nil }
        guard asked else { return false }
        if let failure {
            let alert = NSAlert()
            alert.messageText = "The snippet wasn't written"
            alert.informativeText = failure.sentence
            alert.addButton(withTitle: "OK")
            if let window { alert.beginSheetModal(for: window, completionHandler: nil) } else { NSSound.beep() }
            return false
        }
        written()
        return true
    }

    /// The file in Overterm's editor — only when it is there: never made
    /// for opening.
    package func openRepoSnippetsFile() {
        guard let url = repoSnippets.fileURL, FileManager.default.fileExists(atPath: url.path) else { return NSSound.beep() }
        openInEditor(url)
    }

    // MARK: ⌘K

    /// The repository's snippets as ⌘K's rows, labelled with its name.
    package func repoSnippetPaletteItems() -> [PaletteItem] {
        guard Settings.shared.snippetsEnabled, let label = repoSnippets.label else { return [] }
        return repoSnippets.current().map { snippet in
            let entry = repoSnippets.entry(for: snippet)
            var item = PaletteItem(
                id: "rs.\(snippet.id)", group: .snippet, title: snippet.name, subtitle: "\(label) · \(snippet.command)",
                symbol: "folder", detail: entry?.description, failed: nil, placeholders: snippet.placeholders
            ) { [weak self] run, values in
                guard let self else { return }
                if snippet.placeholders.isEmpty || !values.isEmpty {
                    self.type(snippet.filled(with: values), run: run)
                } else {
                    self.useSnippet(snippet, run: run)
                }
            }
            item.keywords = [entry?.group, entry?.description].compactMap { $0 }.joined(separator: " ")
            return item
        }
    }

    // MARK: Keyboard

    /// The repository's snippets the panel lists, the filter applied.
    package var repoSnippetsShown: [Snippet] { repoSnippets.groups(filter: snippets.filter).flatMap(\.snippets) }
}
