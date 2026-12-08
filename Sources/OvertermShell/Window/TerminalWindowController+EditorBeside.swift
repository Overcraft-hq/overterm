import AppKit
import Combine

/// The editor beside an agent (issue #31, patch 3): a file the agent
/// rewrites reloads while the window stays key (EDIT-G3), the tree says
/// what git says and follows the file showing (EDIT-G6, EDIT-U2), Go to
/// File (EDIT-G1) and ⌘L from the editor (EDIT-N1).
extension TerminalWindowController {
    package func wireEditorBeside() {
        guard let editor else { return }
        // The changes pane's watcher on the checkout — no second one: what
        // it saw change is reloaded if open and unedited, else the bar asks.
        diff.changes
            .sink { [weak self] _ in
                guard let self, let root = self.diff.root else { return }
                self.editor?.reloadIfChangedOnDisk(under: root)
            }
            .store(in: &cancellables)
        // The tree's marks from the changes already read. @Published emits
        // before the value lands: the emitted ones are used.
        diff.$files
            .combineLatest(diff.$root)
            .sink { [weak self] files, root in self?.tree.setChanges(files, root: root) }
            .store(in: &cancellables)
        // Another tab's checkout: the editor's files outside it say so
        // (EDIT-G13). Read once the new root has landed — @Published emits
        // before it does, and `workspaceRoot` reads it back.
        diff.$root
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] _ in DispatchQueue.main.async { self?.editor?.checkoutChanged() } }
            .store(in: &cancellables)
        // The tree follows the file showing — only while it is on screen.
        let changed = editor.onActiveChanged
        editor.onActiveChanged = { [weak self] url in
            changed?(url)
            self?.editorFileShown(url)
        }
        editor.onRevealInFiles = { [weak self] url in self?.revealInFiles(url) }
        editor.onShowInChanges = { [weak self] url in self?.showEditorFileInChanges(url) }
        editor.onAskAgent = { [weak self] asked in self?.askAboutEditor(asked) }
    }

    /// The Files panel is the one showing.
    package var filesPanelShowing: Bool {
        sidebarItem?.isCollapsed == false && sidebarPanel.panel == .files && store.showingOverlay == nil
    }

    private func editorFileShown(_ url: URL?) {
        guard url != lastRevealedInTree else { return }
        lastRevealedInTree = url
        guard let url, filesPanelShowing else { return }
        tree.reveal(url)
    }

    /// The editor header's Reveal in Files: the sidebar on Files, the
    /// file's folders open and its row picked.
    package func revealInFiles(_ url: URL) {
        if sidebarItem?.isCollapsed == true { toggleFileTree(nil) }
        if sidebarPanel.panel != .files { sidebarPanel.panel = .files }
        if !tree.reveal(url) { NSSound.beep() }
    }

    /// The gutter's Show in Changes (EDIT-G10): the changes pane open on
    /// the uncommitted changes, the file's card unfolded and scrolled to.
    /// A file outside the window's checkout has no card there: a beep.
    package func showEditorFileInChanges(_ url: URL) {
        guard let root = diff.root, let path = FileTreeMarks.relative(url.standardizedFileURL.path, to: root.standardizedFileURL.path)
        else { return NSSound.beep() }
        showChanges(nil)
        // A turn later: the pane lays its cards out as it opens.
        DispatchQueue.main.async { [weak self] in self?.diff.reveal(path) }
    }

    /// File ▸ Save All (EDIT-G8): every edited file in the editor, from any
    /// focus — the terminal's too.
    @objc package func saveAllEditorFiles(_ sender: Any?) {
        guard let editor, !editor.editedFiles.isEmpty else { return NSSound.beep() }
        editor.saveAll()
    }

    /// File ▸ Save As…: the file showing in the editor, under another name.
    @objc package func saveEditorFileAs(_ sender: Any?) {
        guard let editor, editor.active != nil else { return NSSound.beep() }
        editor.saveDocumentAs(sender)
    }

    /// Go to File from ⌘K: the editor's column opened for its picker.
    package func goToFile() {
        guard let editor, let editorItem else { return }
        if editorItem.isCollapsed { editorItem.isCollapsed = false }
        editor.goToFile()
    }

    /// ⌘K's rows for the editor's own commands while a file is open
    /// (EDIT-U8): each names its command, so its key is the one bound now
    /// (`PaletteCommands.withLiveKeys`).
    package func editorPaletteItems() -> [PaletteItem] {
        guard let editor else { return [] }
        return editor.paletteCommands.map { command in
            PaletteItem(
                id: "a.editor.\(command.id)", group: .action, title: command.title, subtitle: "Editor", symbol: "character.cursor.ibeam",
                command: command.id
            ) { [weak self] _, _ in self?.performEditorCommand(command.id) }
        }
    }

    /// An editor command chosen in ⌘K: the keyboard back to the editor
    /// first — the palette had it, and closing gave it to the terminal —
    /// then the command, as its key would run it.
    package func performEditorCommand(_ id: String) {
        guard let editor, let editorItem, editor.active != nil else { return NSSound.beep() }
        if editorItem.isCollapsed { editorItem.isCollapsed = false }
        editor.focus()
        if !editor.perform(id) { NSSound.beep() }
    }

    /// ⌘L over the editor's selection: the Ask Agent sheet with the file's
    /// path and lines, to the checkout's agents first.
    package func askAboutEditor(_ asked: EditorAsk) {
        let agents = asked.folder.map { checkoutAgents(in: $0) } ?? []
        let targets = agents.isEmpty ? store.tabs.filter { $0.askableAgent != nil && !terraformAsking($0) } : agents
        presentAskAgent(
            text: asked.text, command: nil, folder: asked.folder?.path, targets: targets, message: asked.message, subject: asked.subject,
            diff: asked.showsBrief ? false : nil, showsBrief: asked.showsBrief)
    }
}
