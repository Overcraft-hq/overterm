import AppKit

/// The keyboard between the window's columns (P14, A11Y-U3): a command for
/// each — the sidebar, the terminal, the editor, the right slot, the Inbox
/// — and the next and previous open one. Only these commands move it; a
/// column that appears, or whose content changes, never takes it.
extension TerminalWindowController {
    package enum WindowColumn: String, CaseIterable {
        case sidebar, terminal, editor, right, inbox

        package var title: String {
            switch self {
            case .sidebar: "Sidebar"
            case .terminal: "Terminal"
            case .editor: "Editor"
            case .right: "Right Pane"
            case .inbox: "Inbox"
            }
        }
    }

    /// The split items the columns are, left to right as the window lays them.
    private func item(of column: WindowColumn) -> NSSplitViewItem? {
        switch column {
        case .sidebar: sidebarItem
        case .terminal: terminalColumn
        case .editor: editorItem
        case .right: browserItem?.isCollapsed == false ? browserItem : diffItem
        case .inbox: inboxItem
        }
    }

    /// Open, and so reachable: the terminal always is.
    package func isOpen(_ column: WindowColumn) -> Bool {
        column == .terminal || item(of: column)?.isCollapsed == false
    }

    /// The open columns, left to right.
    package var openColumns: [WindowColumn] { WindowColumn.allCases.filter(isOpen) }

    /// The column the keyboard is in: the one whose view holds the first
    /// responder; the terminal when nothing of a column's has it.
    package var focusedColumn: WindowColumn {
        guard let responder = window?.firstResponder as? NSView else { return .terminal }
        for column in WindowColumn.allCases where column != .terminal {
            if let view = item(of: column)?.viewController.view, isOpen(column), responder.isDescendant(of: view) { return column }
        }
        return .terminal
    }

    /// The keyboard to `column`; a closed one is a beep, never opened for it.
    @discardableResult
    package func focusColumn(_ column: WindowColumn) -> Bool {
        guard isOpen(column), let window else {
            NSSound.beep()
            return false
        }
        switch column {
        case .terminal:
            focusSelectedTerminal()
            return true
        case .editor:
            guard let text = editor?.textView else { return false }
            return window.makeFirstResponder(text)
        case .sidebar:
            if let target = sidebarKeyTarget?() { return window.makeFirstResponder(target) }
            return focusFirstKeyView(in: item(of: column)?.viewController.view)
        case .right, .inbox:
            return focusFirstKeyView(in: item(of: column)?.viewController.view)
        }
    }

    /// The next open column after the focused one (or before it), wrapping.
    package func focusColumn(by step: Int) {
        let open = openColumns
        guard open.count > 1, let at = open.firstIndex(of: focusedColumn) ?? open.firstIndex(of: .terminal) else { return NSSound.beep() }
        focusColumn(open[((at + step) % open.count + open.count) % open.count])
    }

    /// The first view inside `root` that takes the keyboard — a hosting
    /// view that does (the Inbox's), a list, a field — depth first.
    private func focusFirstKeyView(in root: NSView?) -> Bool {
        guard let root, let window else { return false }
        func first(_ view: NSView) -> NSView? {
            if !view.isHidden, view.acceptsFirstResponder, view.canBecomeKeyView || view is NSTableView || view is NSOutlineView { return view }
            for sub in view.subviews where !sub.isHidden {
                if let found = first(sub) { return found }
            }
            return nil
        }
        // The Inbox's own host takes J and K: it, before anything inside it.
        if let host = Self.find(in: root, where: { $0.acceptsFirstResponder && String(describing: Swift.type(of: $0)).hasPrefix("InboxHostingView") }) {
            return window.makeFirstResponder(host)
        }
        guard let target = first(root) else {
            NSSound.beep()
            return false
        }
        return window.makeFirstResponder(target)
    }

    private static func find(in view: NSView, where test: (NSView) -> Bool) -> NSView? {
        if test(view) { return view }
        for sub in view.subviews {
            if let found = find(in: sub, where: test) { return found }
        }
        return nil
    }

    // MARK: The commands

    @objc package func focusSidebarColumn(_ sender: Any?) { focusColumn(.sidebar) }
    /// The Files panel shown if it isn't — the sidebar opened for it — and the keyboard to its tree.
    @objc package func focusFileTree(_ sender: Any?) {
        showSidebarPanel(.files)
        guard focusColumn(.sidebar) else { return }
        // A row to stand on, so Space and ⌥↩ have one from the start.
        if tree.selectedRow == nil { tree.moveSelection(by: 1) }
    }
    @objc package func focusTerminalColumn(_ sender: Any?) { focusColumn(.terminal) }
    @objc package func focusEditorColumn(_ sender: Any?) { focusColumn(.editor) }
    @objc package func focusRightColumn(_ sender: Any?) { focusColumn(.right) }
    @objc package func focusInboxColumn(_ sender: Any?) { focusColumn(.inbox) }
    @objc package func focusNextColumn(_ sender: Any?) { focusColumn(by: 1) }
    @objc package func focusPreviousColumn(_ sender: Any?) { focusColumn(by: -1) }

    // MARK: The sidebar's keys (A11Y-U2, GIT-U1)

    /// A key while the sidebar has the keyboard: ↑↓ (k j) move, → (l)
    /// opens, ← (h) closes, ↩ opens what is picked, Esc gives the keyboard
    /// back to the terminal. Files (`FileTreeKey`: Space is Quick Look, ⌥↩
    /// types the path in, F2 renames, ⌘⌫ moves to the Trash after asking), Overgit (its
    /// worktrees too), Sessions (⇧↩ a new tab), Snippets (↩ types it in,
    /// `r` runs, `e` edits, ⌫ deletes after asking), Notes (Files' keys,
    /// NOTE-U3), the API client's tree
    /// (`APITreeKey`: ⌘↩ sends, ⌫ moves to the Trash after asking) and
    /// Terraform (`TerraformPanelKey`), Database (`databasePanelKey`); the
    /// other panels Esc alone. Overgit's
    /// Changes: Space stages, unstages or marks resolved, `c` goes to the
    /// commit message. `m` (⇧F10) opens the row's menu in every panel
    /// with keyboard rows (docs/vocabulary.md, rule 16). Only ever the
    /// sidebar's key view's: the terminal's keys never come here.
    package func sidebarKey(_ event: NSEvent) -> Bool {
        if sidebarPanel.panel == .files, let key = FileTreeKey(keyCode: event.keyCode, modifiers: event.modifierFlags) {
            return fileTreeKey(key)
        }
        if sidebarPanel.panel == .api, let key = APITreeKey(keyCode: event.keyCode, modifiers: event.modifierFlags) {
            return apiTreeKey(key)
        }
        // The Notes tree takes Files' own keys (NOTE-U3): Space, ⌥↩, F2, ⌘⌫.
        if sidebarPanel.panel == .notes, let key = FileTreeKey(keyCode: event.keyCode, modifiers: event.modifierFlags) {
            return notesTreeKey(key)
        }
        let modifiers = event.modifierFlags.intersection([.command, .control, .option])
        guard modifiers.isEmpty else { return false }
        // Docker's rows read the page's letters, shift kept (⇧E is the debug shell).
        if sidebarPanel.panel == .docker, let key = DockerPanelKey(keyCode: event.keyCode, characters: event.characters) {
            return dockerPanelKey(key)
        }
        // Terraform's roots read their own letters, shift kept (⇧T is Test).
        if sidebarPanel.panel == .terraform, let key = TerraformPanelKey(keyCode: event.keyCode, characters: event.characters) {
            return terraformPanelKey(key)
        }
        // History's own (EDIT-N7): r runs the one stood on again, s saves
        // it as a snippet, ⌫ forgets it; the arrows, ↩ and m below.
        if sidebarPanel.panel == .snippets, sidebarPanel.snippetsSection == .history {
            return historyKey(event)
        }
        // Snippets' own letters: r runs the one stood on, e edits it.
        if sidebarPanel.panel == .snippets, let letter = event.characters, ["r", "e"].contains(letter) {
            guard let snippet = keySnippet else {
                NSSound.beep()
                return true
            }
            if letter == "r" {
                useSnippet(snippet, run: true)
            } else if repoSnippets.contains(snippet) {
                // The repository's: edited in its file.
                openRepoSnippetsFile()
            } else {
                editSnippet(snippet)
            }
            return true
        }
        // ⌫: Delete…, asked as the row's menu asks (EDIT-U10).
        if sidebarPanel.panel == .snippets, event.keyCode == 51 {
            // The repository's are deleted in its file, by hand.
            guard let snippet = keySnippet, !repoSnippets.contains(snippet) else {
                NSSound.beep()
                return true
            }
            Task { _ = await deleteSnippet(snippet) }
            return true
        }
        // The Browser panel's vertical tabs: ↑↓ move, ↩ selects, ⌫ closes, m its menu.
        if sidebarPanel.panel == .browser, browserPanelKey(event) { return true }
        guard let key = SidebarKey(event) else { return false }
        if key == .escape {
            focusSelectedTerminal()
            return true
        }
        switch sidebarPanel.panel {
        case .files:
            switch key {
            case .down: tree.moveSelection(by: 1)
            case .up: tree.moveSelection(by: -1)
            case .right: tree.expandSelection()
            case .left: tree.collapseSelection()
            case .open:
                guard let row = tree.selectedRow else { return false }
                if row.entry.isDirectory { tree.toggle(row) } else { openInEditor(row.entry.url) }
            case .menu:
                guard let row = tree.selectedRow else { return sidebarRowMenu(nil) }
                return sidebarRowMenu(SidebarRowMenus.file(row.entry.url, isDirectory: row.entry.isDirectory, actions: fileTreeActions, opener: opener))
            case .escape, .toggle, .commitMessage: return false
            }
        case .git:
            return overgitKey(key)
        case .notes:
            return notesKey(key)
        case .database:
            return databasePanelKey(key)
        case .api:
            let api = apiWorkspace
            switch key {
            case .down: api.moveTreeSelection(by: 1)
            case .up: api.moveTreeSelection(by: -1)
            case .right: api.expandTreeSelection()
            case .left: api.collapseTreeSelection()
            case .open:
                guard let row = api.selectedTreeRow else { return false }
                if row.item.isFolder { api.toggleFolder(row.id) } else { openInEditor(row.item.url) }
            default: return false
            }
        case .sessions:
            switch key {
            case .down: sidebarPanel.sessionKey = SidebarKeyList.move(from: keySession?.id, by: 1, in: sessions.shown.map(\.id))
            case .up: sidebarPanel.sessionKey = SidebarKeyList.move(from: keySession?.id, by: -1, in: sessions.shown.map(\.id))
            case .open:
                guard let session = keySession else { return false }
                // ⇧↩ always a new tab, as the row's menu offers.
                resume(session, inNewTab: event.modifierFlags.contains(.shift))
            case .toggle:
                // Space: its transcript in the right slot (AGT-N5).
                guard let session = keySession else { return false }
                showSessionTranscript(session)
            case .menu:
                return sidebarRowMenu(keySession.map { SidebarRowMenus.session($0, running: sessions.running[$0.id] != nil, actions: sessionActions) })
            default: return false
            }
        case .snippets:
            switch key {
            case .down: sidebarPanel.snippetKey = SidebarKeyList.move(from: keySnippet?.id, by: 1, in: keySnippetList.map(\.id))
            case .up: sidebarPanel.snippetKey = SidebarKeyList.move(from: keySnippet?.id, by: -1, in: keySnippetList.map(\.id))
            case .open:
                // As a click: typed in, not run — Return stays yours.
                guard let snippet = keySnippet else { return false }
                useSnippet(snippet, run: false)
            case .menu:
                return sidebarRowMenu(keySnippet.map(snippetMenu))
            default: return false
            }
        default:
            return false
        }
        return true
    }

    /// Files' own keys (EDIT-U1) on the row picked, as its menu does them:
    /// Quick Look, the path typed into the terminal, Rename…, Move to
    /// Trash… (asked).
    /// Nothing picked is a beep.
    @discardableResult
    package func fileTreeKey(_ key: FileTreeKey) -> Bool {
        guard let row = tree.selectedRow else {
            NSSound.beep()
            return true
        }
        let url = row.entry.url
        switch key {
        case .quickLook: quickLook.toggle(from: self)
        case .insertPath: insertPath(url)
        case .rename: renameItem(url)
        case .trash: trashItem(url)
        }
        return true
    }

    /// The API tree's own keys (API-U1) on the row picked: ⌘↩ sends a
    /// request — its open tab's text, unsaved edits and all —, ⌫ moves it
    /// to the Trash through the row menu's question. Nothing picked, or a
    /// folder sent, is a beep.
    @discardableResult
    package func apiTreeKey(_ key: APITreeKey) -> Bool {
        guard let row = apiWorkspace.selectedTreeRow else {
            NSSound.beep()
            return true
        }
        switch key {
        case .send:
            guard !row.item.isFolder else {
                NSSound.beep()
                return true
            }
            sendAPIRequest(row.item.url)
        case .trash: trashItem(row.item.url)
        }
        return true
    }

    /// Sends the request at `url` as its editor tab holds it, else as saved.
    package func sendAPIRequest(_ url: URL) {
        let resolved = url.resolvingSymlinksInPath().path
        let open = editor?.buffers.first { $0.url?.resolvingSymlinksInPath().path == resolved }
        guard let text = open?.storage.string ?? (try? String(contentsOf: url, encoding: .utf8)) else { return NSSound.beep() }
        let file = BruFile(parsing: text)
        if file.isGRPC {
            apiWorkspace.sendGRPC(file, at: url)
        } else if file.isWebSocket {
            if !apiWorkspace.webSocket(for: url).isActive { apiWorkspace.connectWebSocket(file, at: url) }
        } else if !apiWorkspace.isSending(url) {
            apiWorkspace.send(file, at: url)
        }
    }

    /// `m` (⇧F10) on a row of Files, Sessions or Snippets: its menu — the
    /// right click's, from the same list (docs/vocabulary.md, rule 16) —
    /// at the row; nothing picked, a beep. `sidebarMenuRecorder` takes the
    /// titles instead in a scenario.
    package func sidebarRowMenu(_ entries: [RowMenuEntry]?, anchor holder: RowMenuAnchor.Holder? = nil) -> Bool {
        guard let entries else {
            NSSound.beep()
            return true
        }
        if let recorder = sidebarMenuRecorder { return recorder(RowMenuEntry.titles(entries)) }
        let menu = RowMenuEntry.menu(entries)
        if let anchor = (holder ?? sidebarPanel.keyAnchor).view, anchor.window != nil {
            menu.popUp(positioning: nil, at: NSPoint(x: 24, y: anchor.bounds.maxY), in: anchor)
        } else if let view = sidebarKeyTarget?() {
            menu.popUp(positioning: nil, at: NSPoint(x: 24, y: view.bounds.maxY - 24), in: view)
        }
        return true
    }

    /// What the Files panel asks the window to do: its rows' clicks and menus.
    package var fileTreeActions: FileTreeActions {
        FileTreeActions(
            quickLook: { [weak self] in self?.showQuickLook($0) },
            insertPath: { [weak self] in self?.insertPath($0) },
            openInEditor: { [weak self] in self?.openInEditor($0) },
            openExternally: { [weak self] in self?.openExternally($0) },
            newTab: { [weak self] in self?.newTab(in: $0) },
            relativePath: { [weak self] in self?.relativePath($0) ?? $0.path },
            newFile: { [weak self] in self?.createItem(in: $0, folder: false) },
            newFolder: { [weak self] in self?.createItem(in: $0, folder: true) },
            rename: { [weak self] in self?.renameItem($0) },
            trash: { [weak self] in self?.trashItem($0) },
            fileHistory: { [weak self] in self?.showFileHistory($0) },
            transfer: { [weak self] source, folder, copy in self?.transferItem(source, into: folder, copy: copy) },
            duplicate: { [weak self] in self?.duplicateItem($0) },
            run: { [weak self] in self?.runOnFile($0) }
        )
    }

    package var snippetActions: SnippetActions {
        SnippetActions(
            use: { [weak self] snippet, run in self?.useSnippet(snippet, run: run) },
            edit: { [weak self] in self?.editSnippet($0) },
            delete: { [weak self] snippet in Task { _ = await self?.deleteSnippet(snippet) } }
        ).with { actions in
            actions.toRepository = { [weak self] snippet, move in Task { await self?.saveSnippetToRepository(snippet, move: move) } }
            actions.addToRepository = { [weak self] in self?.addRepoSnippet() }
            actions.openRepositoryFile = { [weak self] in self?.openRepoSnippetsFile() }
        }
    }

    /// A Snippets row's menu, the repository's or your own.
    package func snippetMenu(_ snippet: Snippet) -> [RowMenuEntry] {
        repoSnippets.contains(snippet)
            ? SidebarRowMenus.repoSnippet(snippet, actions: snippetActions)
            : SidebarRowMenus.snippet(snippet, actions: snippetActions, repository: repoSnippets.label)
    }

    package var historyActions: HistoryActions {
        HistoryActions(
            use: { [weak self] entry, run in self?.type(entry.command, run: run) },
            saveAsSnippet: { [weak self] in self?.saveHistoryAsSnippet($0) },
            forget: { [weak self] in self?.forgetHistory($0.command) }
        )
    }

    /// What History's "This Checkout" means: the selected tab's checkout,
    /// else the folder its terminal is in — as the panel's own list says.
    package var historyCheckout: String? {
        guard let tab = store.selected else { return nil }
        return tab.checkoutSource?.root.path ?? tab.terminal.workingDirectory ?? tab.workingDirectory
    }

    /// History's rows as the panel lists them now (EDIT-N7), for the keyboard.
    package var shownHistory: [HistoryEntry] {
        CommandHistory.browse(history.entries, filter: sidebarPanel.historyFilter, checkout: historyCheckout)
    }

    /// The History row the keyboard stands on, while it is listed.
    package var keyHistory: HistoryEntry? {
        guard let key = sidebarPanel.historyKey else { return nil }
        return shownHistory.first { $0.id == key }
    }

    /// History's keys while the sidebar has the keyboard (A11Y-U2).
    private func historyKey(_ event: NSEvent) -> Bool {
        let actions = historyActions
        if let letter = event.characters, ["r", "s"].contains(letter) || event.keyCode == 51 {
            guard let entry = keyHistory else {
                NSSound.beep()
                return true
            }
            if event.keyCode == 51 {
                actions.forget(entry)
            } else if letter == "r" {
                actions.use(entry, true)
            } else {
                actions.saveAsSnippet(entry)
            }
            return true
        }
        guard let key = SidebarKey(event) else { return false }
        switch key {
        case .escape: focusSelectedTerminal()
        case .down, .up:
            sidebarPanel.historyKey = SidebarKeyList.move(from: keyHistory?.id, by: key == .down ? 1 : -1, in: shownHistory.map(\.id))
        case .open:
            // As a click: typed in, not run — Return stays yours.
            guard let entry = keyHistory else { return false }
            actions.use(entry, false)
        case .menu:
            return sidebarRowMenu(keyHistory.map { SidebarRowMenus.history($0, actions: actions) })
        default: return false
        }
        return true
    }

    package var sessionActions: SessionActions {
        SessionActions(
            resume: { [weak self] in self?.resume($0) },
            resumeInNewTab: { [weak self] in self?.resume($0, inNewTab: true) },
            refresh: { [weak self] in self?.refreshSessions() },
            show: { [weak self] in self?.showSessionTranscript($0) }
        )
    }

    /// The session the keyboard stands on in Sessions, while it is listed.
    package var keySession: AgentSession? { sessions.shown.first { $0.id == sidebarPanel.sessionKey } }
    /// The snippet the keyboard stands on in Snippets, while it is there.
    package var keySnippet: Snippet? { keySnippetList.first { $0.id == sidebarPanel.snippetKey } }
    /// The Snippets rows in the order drawn: the repository's, then yours.
    package var keySnippetList: [Snippet] { repoSnippetsShown + snippets.shown }
    /// Worktrees' rows as Overgit draws them, for the keyboard.
    package var overgitWorktreeItems: [OvergitModel.KeyItem] { worktrees.worktrees.map { .worktree($0.path.path) } }

    /// Changes' rows as Overgit draws them.
    package var overgitChangeItems: [OvergitModel.KeyItem] { OvergitChangeList.keyItems(files: diff.files, conflicts: diff.conflicts) }

    private func overgitKey(_ key: SidebarKey) -> Bool {
        let changes = overgitChangeItems
        let file = overgit.keyFile(in: diff.files, conflicts: diff.conflicts)
        switch key {
        case .down: overgit.moveKeyFocus(by: 1, changes: changes, worktrees: overgitWorktreeItems)
        case .up: overgit.moveKeyFocus(by: -1, changes: changes, worktrees: overgitWorktreeItems)
        case .right: overgit.setKeySectionOpen(true)
        case .left: overgit.setKeySectionOpen(false)
        case .open:
            if let commit = overgit.keyCommit {
                showCommit(commit)
            } else if let file, case .conflict = overgit.keyFocus {
                openConflict(file)
            } else if let file {
                showChangedFile(file)
            } else if case .worktree(let path) = overgit.keyFocus, let worktree = worktrees.worktrees.first(where: { $0.path.path == path }) {
                // As a click: its tab, or a new one there.
                openWorktree(worktree)
            } else if overgit.keyFocus == .olderCommits {
                Task { await overgit.readOlderCommits() }
            } else if case .section(let section) = overgit.keyFocus {
                overgit.toggle(section)
            } else {
                return false
            }
        case .toggle:
            guard let file, let focus = overgit.keyFocus else { return false }
            switch focus {
            case .conflict:
                // Markers left: the same question the box asks — the keyboard stays.
                if diff.conflicts?.markers[file.path].map({ $0.conflicts > 0 }) == true {
                    overgit.markingAnyway = file
                    return true
                }
                Task { await diff.markResolved(file) }
            case .change(_, let staged):
                Task { staged ? await diff.unstage(file) : await diff.stage(file) }
            default: return false
            }
            overgit.keyFocus = OvergitChangeList.after(toggling: focus, in: changes)
        case .commitMessage:
            guard !diff.files.isEmpty || diff.commitAmend || diff.conflicts != nil else {
                NSSound.beep()
                return true
            }
            if !overgit.isExpanded(.changes) { overgit.toggle(.changes) }
            overgit.wantsCommitFocus = true
        case .menu:
            guard let entries = overgitKeyMenu(file: file), let anchor = overgit.keyAnchor, anchor.window != nil else {
                NSSound.beep()
                return true
            }
            if let recorder = sidebarMenuRecorder { return recorder(OvergitMenuEntry.titles(entries)) }
            OvergitMenuEntry.menu(entries).popUp(positioning: nil, at: NSPoint(x: 24, y: anchor.bounds.maxY), in: anchor)
        case .escape: break
        }
        return true
    }

    /// The menu of the row the keyboard stands on — its right click's.
    package func overgitKeyMenu(file: ChangedFile?) -> [OvergitMenuEntry]? {
        let actions = overgitActions
        switch overgit.keyFocus {
        case .commit:
            guard let commit = overgit.keyCommit else { return nil }
            return [.item("Show Commit") { [weak self] in self?.showCommit(commit) }]
                + OvergitMenus.commit(commit, current: diff.branch, model: overgit, actions: actions)
        case .conflict:
            guard let file else { return nil }
            return OvergitMenus.conflict(
                file, diff: diff, model: overgit, onOpen: { [weak self] in self?.openConflict(file) },
                onOpenDiff: { [weak self] in self?.showChangedFile(file) })
        case .change(_, let staged):
            guard let file else { return nil }
            return OvergitMenus.change(file, staged: staged, diff: diff, model: overgit, onOpen: { [weak self] in self?.showChangedFile(file) })
        default: return nil
        }
    }
}

/// The Files panel's keys beyond `SidebarKey`'s arrows and Return
/// (EDIT-U1), read before the other panels' — ⌘⌫ carries a modifier.
package enum FileTreeKey: Equatable {
    /// Space: the row in Quick Look, as Finder's; again puts it away.
    case quickLook
    /// ⌥↩: the path typed into the terminal, as ⌘F's file rows take it.
    case insertPath
    /// F2: Rename….
    case rename
    /// ⌘⌫ (⌘⌦ too): Move to Trash…, asked.
    case trash

    /// Pure over the key code and the modifiers held (fn ignored: F2 is one).
    package init?(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) {
        let held = modifiers.intersection([.command, .control, .option, .shift])
        if held.isEmpty, keyCode == 49 {
            self = .quickLook
        } else if held == .option, keyCode == 36 || keyCode == 76 {
            self = .insertPath
        } else if held.isEmpty, keyCode == 120 {
            self = .rename
        } else if held == .command, keyCode == 51 || keyCode == 117 {
            self = .trash
        } else {
            return nil
        }
    }
}

/// A sidebar key, as the panels read it. Pure over the event's key code
/// and characters.
package enum SidebarKey: Equatable {
    case up, down, left, right, open, escape
    /// Space: stage, unstage, mark resolved; a session's transcript.
    case toggle
    /// `c`: the commit message.
    case commitMessage
    /// `m`, or ⇧F10: the row's menu.
    case menu

    package init?(_ event: NSEvent) {
        switch event.keyCode {
        case 126: self = .up
        case 125: self = .down
        case 123: self = .left
        case 124: self = .right
        case 36, 76: self = .open
        case 53: self = .escape
        case 49: self = .toggle
        case 109 where event.modifierFlags.contains(.shift): self = .menu
        default:
            switch event.charactersIgnoringModifiers {
            case "k": self = .up
            case "j": self = .down
            case "h": self = .left
            case "l": self = .right
            case "c": self = .commitMessage
            case "m": self = .menu
            default: return nil
            }
        }
    }
}
