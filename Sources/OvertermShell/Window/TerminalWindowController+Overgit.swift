import AppKit
import Combine

/// Overgit: the git panel in the sidebar, and the few things its rows ask
/// the window to do.
extension TerminalWindowController {
    /// The panel reads git only while it is the one on screen and the
    /// sidebar is open — both can change without the view hearing about it,
    /// so the window is what tells it.
    package func wireOvergit() {
        sidebarPanel.$panel
            // @Published fires before the value lands.
            .sink { [weak self] panel in
                DispatchQueue.main.async { self?.updateOvergitVisibility(panel: panel) }
            }
            .store(in: &cancellables)
        // The panel put away by its icon, or back: the column follows at
        // once (the value emitted, not yet landed), the panels once it has.
        sidebarPanel.$panelHidden
            .dropFirst()
            .removeDuplicates()
            .sink { [weak self] hidden in
                self?.applySidebarPanelHidden(hidden)
                DispatchQueue.main.async { self?.updateSidebarPanelsVisibility() }
            }
            .store(in: &cancellables)
        // The checkout changed under an agent (or anybody): the history did
        // too. Debounced, because a build writes a thousand files.
        diff.$files
            .dropFirst()
            .debounce(for: .milliseconds(800), scheduler: DispatchQueue.main)
            .sink { [weak self] _ in Task { await self?.overgit.refresh() } }
            .store(in: &cancellables)
        updateOvergitVisibility()
    }

    package func updateOvergitVisibility(panel: SidebarPanel? = nil) {
        let shown = sidebarPanelOnScreen
        overgit.visible = shown && (panel ?? sidebarPanel.panel) == .git
        updateRepoSnippetsVisibility(panel: panel)
        if sidebarPanel.columnOpen != shown { sidebarPanel.columnOpen = shown }
    }

    /// View ▸ Overgit (⌥⌘G): the sidebar, on the git panel.
    @objc package func showOvergit(_ sender: Any?) {
        if hidesShownPanel(.git, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .git
        updateOvergitVisibility()
    }

    /// View ▸ Files, Sessions, Snippets (DISC-U8): the sidebar, on that panel.
    @objc package func showFiles(_ sender: Any?) { showSidebarPanel(.files, sender: sender) }
    @objc package func showSessions(_ sender: Any?) { showSidebarPanel(.sessions, sender: sender) }
    @objc package func showSnippets(_ sender: Any?) { showSidebarPanel(.snippets, sender: sender) }
    /// ⌘K's Command History (EDIT-N7): the Snippets panel, on its History.
    package func showCommandHistory() {
        guard SidebarPanel.snippets.isEnabled else { return NSSound.beep() }
        sidebarPanel.snippetsSection = .history
        showSidebarPanel(.snippets)
    }
    /// View ▸ Tab List: the vertical tab list (`TabList`), while Settings has it on.
    @objc package func showTabList(_ sender: Any?) { showSidebarPanel(.tabs, sender: sender) }

    /// `sender` the menu item when it is the panel's own key: then a second
    /// press puts the panel away (`hidesShownPanel`).
    package func showSidebarPanel(_ panel: SidebarPanel, sender: Any? = nil) {
        guard panel.isEnabled else { return NSSound.beep() }
        if hidesShownPanel(panel, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = panel
        updateOvergitVisibility()
    }

    /// The right pane, on the working tree's changes — the overview's
    /// `+x −y`.
    @objc package func showChanges(_ sender: Any?) {
        rightPane.mode = .changes
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
    }

    /// Overgit ▸ Compare: what `head` has that `base` doesn't, in the
    /// right-hand pane. "HEAD" is the checkout's branch, by its name.
    package func showCompare(base: String, head: String) {
        let name: (String) -> String = { [diff] ref in ref == "HEAD" ? diff.branch ?? "HEAD" : ref }
        compare.show(root: overgit.root ?? diff.root, base: name(base), head: name(head))
        rightPane.compareOpened = true
        rightPane.mode = .compare
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// A file clicked in Overgit's Changes: its diff in the changes pane.
    package func showChangedFile(_ file: ChangedFile) {
        showChanges(nil)
        // A turn later: the pane lays its cards out as it opens.
        DispatchQueue.main.async { [weak self] in self?.diff.reveal(file.path) }
    }

    /// A commit was picked in the panel: the right-hand pane shows it.
    /// That pane is the slot the browser shares, so the browser steps
    /// aside as it does for the changes pane.
    package func showCommit(_ commit: Commit) {
        overgit.selected = commit.sha
        commitDetail.show(root: overgit.root, sha: commit.sha)
        rightPane.mode = .commit
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// A stash, opened before it is applied (GIT-G9): it is a commit, so
    /// the commit pane shows it — what it holds against the commit it was
    /// made on (its first parent), tracked files staged or not.
    package func showStash(_ stash: Stash) {
        overgit.selected = nil
        commitDetail.show(root: overgit.root ?? diff.root, sha: stash.sha)
        rightPane.mode = .commit
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// A ref's commit in the commit pane — a tag's (GIT-U3): `log -1`
    /// reads it, an annotated tag peeled to its commit.
    /// A commit of the repository `folder` is in, in the commit pane — the
    /// editor's blame (GIT-G7).
    package func showCommit(sha: String, in folder: URL) {
        overgit.selected = nil
        commitDetail.show(root: folder, sha: sha)
        rightPane.mode = .commit
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// File History (GIT-G7): Overgit on its commits, searched by the
    /// file's path from the repository's top — `path:`, quoted with a space.
    package func showFileHistory(_ url: URL) {
        guard let root = overgit.root ?? diff.root,
            let relative = Self.pathInRepository(url, root: root)
        else { return NSSound.beep() }
        showOvergit(nil)
        if !overgit.expanded.contains(.commits) { overgit.toggle(.commits) }
        overgit.commitQuery = LineBlame.historyQuery(relative)
    }

    /// `url`'s path from `root`, symlinks resolved on both sides; nil outside it. Pure.
    package nonisolated static func pathInRepository(_ url: URL, root: URL) -> String? {
        let file = url.resolvingSymlinksInPath().standardizedFileURL.pathComponents
        let top = root.resolvingSymlinksInPath().standardizedFileURL.pathComponents
        guard file.count > top.count, Array(file.prefix(top.count)) == top else { return nil }
        return file.dropFirst(top.count).joined(separator: "/")
    }

    package func showRef(_ ref: String) {
        overgit.selected = nil
        commitDetail.show(root: overgit.root ?? diff.root, sha: ref)
        rightPane.mode = .commit
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// Checks `branch` out in the checkout the panel is about. A remote
    /// branch is tracked, which is what clicking one means.
    package func checkOut(_ branch: BranchRef) {
        guard let root = diff.root else { return }
        Task { [weak self] in
            guard let self else { return }
            do {
                let arguments = branch.isRemote ? ["checkout", "--track", branch.name] : ["checkout", branch.name]
                _ = try await Git.run(arguments, in: root)
                await self.diff.refresh()
                await self.overgit.refresh()
                await self.worktrees.refresh()
            } catch let error as GitError {
                self.alert("Couldn’t check out \(branch.name)" as String, error.stderr)
            } catch {}
        }
    }

    package func applyStash(_ stash: Stash) {
        run(["stash", "apply", stash.ref], failing: "Couldn’t apply \(stash.ref)")
    }

    /// Dropping one asks; the overview's Undo stores it again (GIT-N8).
    /// `confirmed` stands in for the sheet (the scenarios).
    package func dropStash(_ stash: Stash, confirmed: Bool = false) {
        let drop: () -> Void = { [weak self] in
            // Its commit kept for Undo (GIT-N8): `git stash store` brings it back.
            self?.run(["stash", "drop", stash.ref], failing: "Couldn’t drop \(stash.ref)") {
                self?.overgit.undo = OvergitUndo(.droppedStash(sha: stash.sha, message: stash.subject), what: "Drop of \(stash.ref)")
            }
        }
        if confirmed {
            drop()
            return
        }
        guard let window else { return }
        // The shared sheet: Return on Cancel, Drop takes a click (CON-U2).
        WriteConfirmation(
            title: "Drop \(stash.ref)?", scope: diff.root.map { Self.gitScope(root: $0, branch: nil) },
            detail: "\(stash.subject)\n\nUndo in the overview brings it back until something else is done.", button: "Drop", destroys: true
        ).present(on: window) { _ in drop() }
    }

    /// One git command in the current checkout, with everything that reads
    /// it refreshed after.
    private func run(_ arguments: [String], failing title: String, then done: (@MainActor () -> Void)? = nil) {
        guard let root = diff.root else { return }
        Task { [weak self] in
            guard let self else { return }
            do {
                _ = try await Git.run(arguments, in: root)
                done?()
                await self.diff.refresh()
                await self.overgit.refresh()
            } catch let error as GitError {
                self.alert(title, error.stderr)
            } catch {}
        }
    }

    package func alert(_ title: String, _ message: String) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message.isEmpty ? "git said nothing more." : message
        alert.beginSheetModal(for: window)
    }
}
