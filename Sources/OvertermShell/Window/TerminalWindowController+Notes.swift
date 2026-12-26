import AppKit
import Combine
import GhosttyKit
import UniformTypeIdentifiers

/// Notes: the sidebar's panel over the vault (NotesModel, the app's one) —
/// or, beside it, a checkout's docs (NOTE-N10, `notesVaults`) — its notes
/// opened in the editor.
extension TerminalWindowController {
    /// The app's one vault: today's note, the branch note, ⌘F's notes.
    package var notes: NotesModel { NotesModel.shared }

    /// The vault the Notes panel shows now: the app's, or a checkout's docs.
    package var panelNotes: NotesModel { notesVaults.model }

    /// The vault a file is in — the app's or a docs vault opened — else the panel's.
    package func notesModel(for url: URL?) -> NotesModel {
        url.flatMap(NotesModel.owning) ?? panelNotes
    }

    /// The panel on `checkout`'s docs/ as a second vault; false when it has none.
    @discardableResult
    package func showDocsVault(of checkout: URL) -> Bool {
        guard Settings.shared.notesEnabled, notesVaults.showDocs(of: checkout) else { return false }
        showNotes(nil)
        return true
    }

    /// The panel back on the app's vault.
    package func showAppVault() {
        notesVaults.showAppVault()
    }

    package func wireNotes() {
        // The panel's vault changed: the one it left stops reading for this window.
        notesVaults.$model
            .dropFirst()
            .sink { [weak self] model in
                DispatchQueue.main.async { self?.updateNotesVisibility(showing: model) }
            }
            .store(in: &cancellables)
        // The header offers the selected tab's checkout's docs.
        store.$selectedID
            .sink { [weak self] _ in
                DispatchQueue.main.async {
                    guard let self else { return }
                    let checkout = self.store.selected?.checkoutSource?.root
                    if self.notesVaults.checkout != checkout { self.notesVaults.checkout = checkout }
                }
            }
            .store(in: &cancellables)
        sidebarPanel.$panel
            // @Published fires before the value lands.
            .sink { [weak self] panel in
                DispatchQueue.main.async { self?.updateNotesVisibility(panel: panel) }
            }
            .store(in: &cancellables)
        // A #tag clicked in a note: the Notes panel, on that tag's notes.
        editor?.onNoteTag = { [weak self] tag in
            guard let self else { return }
            // The panel on the vault the note is in.
            let model = self.notesModel(for: self.editor?.active?.url)
            if let checkout = model.docsCheckout { self.notesVaults.showDocs(of: checkout) } else if model === self.notes { self.notesVaults.showAppVault() }
            self.showNotes(nil)
            model.tagFilter = tag
            model.detail = .tags
        }
        // A note's shell block, ▶ Run in terminal: asked, then typed into the selected tab.
        editor?.onRunNoteBlock = { [weak self] command in self?.runNoteCommand(command) }
        // A canvas's link card: the browser column or the system's, as Settings ▸ Browser says.
        editor?.onOpenWebLink = { [weak self] url in self?.openLink(url, for: self?.store.selected) }
        let changed = editor?.onActiveChanged
        editor?.onActiveChanged = { [weak self] url in
            changed?(url)
            self?.editorShows(url)
        }
        spotlight.notes = { [weak self] in
            guard let self, Settings.shared.notesEnabled else { return nil }
            // ⌘F asks for the index: read now if no panel has yet, and the
            // query run again when it is.
            if !self.notes.isLoaded {
                self.notes.whenLoaded { [weak self] in self?.spotlight.refresh() }
                return nil
            }
            self.notes.whenLoaded {}
            return VaultSearch(vault: self.notes.vault, index: self.notes.index)
        }
        updateNotesVisibility()
    }

    /// The panel reads the vault only while some window shows it (CLAUDE.md).
    /// Only the vault the panel shows reads for this window.
    package func updateNotesVisibility(panel: SidebarPanel? = nil, showing: NotesModel? = nil) {
        let shown = sidebarPanelOnScreen && window?.isVisible != false
        let visible = shown && (panel ?? sidebarPanel.panel) == .notes && Settings.shared.notesEnabled
        let showing = showing ?? panelNotes
        for model in [notes] + NotesModel.openedDocs { model.setVisible(visible && model === showing, for: self) }
    }

    /// The note in the editor, highlighted in the tree — said only when it
    /// changes: the editor reports on every edit.
    private func editorShows(_ url: URL?) {
        let notes = panelNotes
        let note = url.flatMap { notes.vault.contains($0) ? $0 : nil }
        guard notes.current?.standardizedFileURL != note?.standardizedFileURL else { return }
        notes.current = note
    }

    /// View ▸ Notes: the sidebar, on the notes.
    @objc package func showNotes(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        if hidesShownPanel(.notes, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .notes
        updateNotesVisibility(panel: .notes)
    }

    /// View ▸ Notes ▸ Previous and Next Daily Note (NOTE-G8): the daily note
    /// before or after the one open — or today, when the note in front isn't
    /// one — the nearest the vault has, from the index's paths.
    @objc package func openPreviousDailyNote(_ sender: Any?) { stepDailyNote(forward: false) }
    @objc package func openNextDailyNote(_ sender: Any?) { stepDailyNote(forward: true) }

    package func stepDailyNote(forward: Bool) {
        guard Settings.shared.notesEnabled else { return }
        let notes = self.notes
        notes.whenLoaded { [weak self] in
            guard let self else { return }
            let settings = notes.vault.settings
            let days = DailyNotes.all(in: notes.index.paths, settings: settings)
            let open = self.editor?.active?.url.flatMap { url in
                notes.vault.contains(url) ? DailyNotes.day(of: notes.vault.relativePath(of: url), settings: settings) : nil
            }
            let from = open ?? Calendar.current.startOfDay(for: Date())
            guard let path = DailyNotes.neighbour(of: from, forward: forward, in: days) else {
                return self.sayNotes(NotesSaid.noDailyNote(forward: forward))
            }
            self.openNote(notes.vault.root.appendingPathComponent(path))
        }
    }

    /// Today's note in the editor — made from the daily template the first time.
    @objc package func openDailyNote(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        do {
            openNote(try notes.dailyNote())
        } catch {
            reportNotesError(error)
        }
    }

    @objc package func newNote(_ sender: Any?) {
        newNote(in: nil)
    }

    /// New Note: its name asked first, as Obsidian has it typed at once —
    /// "Untitled" offered (numbered past the ones there), the field's text
    /// selected as it takes the keyboard, in
    /// the folder Obsidian's settings say. Cancel makes nothing.
    package func newNote(in folder: URL?, template: URL? = nil) {
        guard Settings.shared.notesEnabled else { return }
        let notes = notesModel(for: folder)
        let folder = notes.newNoteFolder(in: folder, beside: notes.current)
        let place = notes.vault.relativePath(of: folder)
        askForName(
            title: "New Note", detail: place.isEmpty ? "In \(notes.vault.name)" : "In \(place)", initial: notes.suggestedNoteName(in: folder),
            action: "Create"
        ) { [weak self] name in
            guard let self else { return nil }
            if let problem = NoteNaming.problem(name, in: folder) { return problem }
            do {
                self.openNote(try notes.newNote(named: name, in: folder, template: template))
            } catch {
                self.reportNotesError(error)
            }
            return nil
        }
    }

    package func newDrawing(in folder: URL?) {
        guard Settings.shared.notesEnabled else { return }
        do {
            openNote(try notesModel(for: folder).newDrawing(in: folder))
        } catch {
            reportNotesError(error)
        }
    }

    package func newNotesFolder(in folder: URL?) {
        do {
            let url = try notesModel(for: folder).newFolder(in: folder)
            renameNote(url)
        } catch {
            reportNotesError(error)
        }
    }

    package func openNote(_ url: URL, line: Int? = nil) {
        notesModel(for: url).expandFolders(of: url)
        openInEditor(url, line: line.map { $0 + 1 })
    }

    /// Every open tab on a note, in every window: the vault is the app's, so
    /// an edit to a note is made where it is open, whichever window that is.
    package func openNoteBuffers(_ url: URL) -> [(EditorViewController, EditorBuffer)] {
        let key = url.standardizedFileURL.resolvingSymlinksInPath()
        return NSApp.windows.compactMap { $0.windowController as? TerminalWindowController }.flatMap { controller in
            (controller.editor?.buffers ?? []).compactMap { buffer in
                buffer.url?.standardizedFileURL.resolvingSymlinksInPath() == key ? controller.editor.map { ($0, buffer) } : nil
            }
        }
    }

    /// A task ticked from the Tasks pane: in the note's buffer when it is
    /// open (an edit like any), else in the file. The line is the index's,
    /// which may be older than the text: the task is found by its words.
    package func toggleNoteTask(_ url: URL, line: Int, text task: String? = nil) {
        let moved = NotesSaid.taskMoved(task, in: url.deletingPathExtension().lastPathComponent)
        if let (editor, buffer) = openNoteBuffers(url).first {
            let text = buffer.storage.string
            guard let edit = NoteEdits.toggleTask(in: text, line: line, text: task) else { return sayNotes(moved) }
            editor.replaceText(of: buffer, with: (text as NSString).replacingCharacters(in: edit.range, with: edit.replacement))
            if buffer === editor.active, buffer.showsPreview { editor.renderNote(buffer) }
            return
        }
        do {
            let text = try NoteFiles.read(url)
            guard let edit = NoteEdits.toggleTask(in: text, line: line, text: task) else { return sayNotes(moved) }
            let changed = (text as NSString).replacingCharacters(in: edit.range, with: edit.replacement)
            try NoteFiles.write(changed, to: url)
            keepNoteChange(
                "Ticked a task in “\(url.deletingPathExtension().lastPathComponent)”", in: notesModel(for: url),
                files: [NoteChange.File(path: url.path, before: text, after: changed)])
            notesModel(for: url).reload()
        } catch {
            reportNotesError(error)
        }
    }

    /// Another folder as the vault, picked in Finder's panel.
    package func chooseNotesVault() {
        guard let window else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Open as Vault"
        panel.message = "A folder of Markdown notes — an Obsidian vault, or a folder in iCloud Drive."
        panel.directoryURL = notes.vault.root.deletingLastPathComponent()
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            self?.notesVaults.showAppVault()
            self?.notes.switchVault(to: url)
        }
    }

    package func notesSettingsChanged() {
        // Agents' notes tools come and go with the setting.
        BrowserBridge.shared.update()
        if !Settings.shared.notesEnabled, sidebarPanel.panel == .notes { sidebarPanel.panel = .files }
        // The rail lists its icons from the setting: drawn again.
        sidebarPanel.objectWillChange.send()
        notes.settingsChanged()
        // Copies kept no longer: none left outside the vault (NOTE-N8).
        if !Settings.shared.notesKeepChanges { NoteChanges.shared.forgetAll() }
        updateNotesVisibility()
    }

    package var notesActions: NotesActions {
        var actions = NotesActions(
            open: { [weak self] in self?.openNote($0) },
            newNote: { [weak self] in self?.newNote(in: $0) },
            newDrawing: { [weak self] in self?.newDrawing(in: $0) },
            newFolder: { [weak self] in self?.newNotesFolder(in: $0) },
            dailyNote: { [weak self] in self?.openDailyNote(nil) },
            rename: { [weak self] in self?.renameNote($0) },
            trash: { [weak self] in self?.trashNote($0) },
            insertPath: { [weak self] in self?.insertPath($0) },
            newTab: { [weak self] in self?.newTab(in: $0) },
            chooseVault: { [weak self] in self?.chooseNotesVault() },
            openAt: { [weak self] url, line in self?.openNote(url, line: line) },
            toggleTask: { [weak self] url, line, text in self?.toggleNoteTask(url, line: line, text: text) },
            move: { [weak self] urls, folder in self?.moveNotes(urls, into: folder) },
            searchContents: { [weak self] in self?.searchNoteContents($0) },
            keyboard: { [weak self] in _ = self?.focusColumn(.sidebar) })
        actions.newNoteFromTemplate = { [weak self] in self?.newNote(in: nil, template: $0) }
        actions.createLinked = { [weak self] target, source in
            guard let self else { return }
            do {
                self.openNote(try self.notesModel(for: source).createLinkedNote(target, from: source))
            } catch {
                self.reportNotesError(error)
            }
        }
        return actions
    }

    // MARK: The tree by keyboard (NOTE-U3)

    /// A sidebar key on the Notes tree: ↑↓ (k j) move, → (l) opens a folder
    /// or steps in, ← (h) closes it or steps out, ↩ opens, `m` (⇧F10) the
    /// row's menu — the right click's.
    package func notesKey(_ key: SidebarKey) -> Bool {
        let notes = panelNotes
        switch key {
        case .down: notes.moveKey(by: 1)
        case .up: notes.moveKey(by: -1)
        case .right: notes.expandKey()
        case .left: notes.collapseKey()
        case .open:
            guard let item = notes.keyItem else { return false }
            if item.isFolder { notes.toggleFolder(item) } else { openNote(item.url) }
        case .menu:
            return sidebarRowMenu(notes.keyItem.map { NotesRowMenu.entries($0, model: notes, actions: notesActions) }, anchor: notes.keyAnchor)
        case .escape, .toggle, .commitMessage: return false
        }
        return true
    }

    /// Files' own keys on the Notes row stood on, as its menu does them:
    /// Space is Quick Look, ⌥↩ types its path in, F2 renames, ⌘⌫ moves it to the Trash
    /// (asked). Nothing stood on is a beep.
    @discardableResult
    package func notesTreeKey(_ key: FileTreeKey) -> Bool {
        guard let item = panelNotes.keyItem else {
            NSSound.beep()
            return true
        }
        switch key {
        case .quickLook: quickLook.toggle(from: self)
        case .insertPath: insertPath(item.url)
        case .rename: renameNote(item.url)
        case .trash: trashNote(item.url)
        }
        return true
    }

    /// Move to Trash… on a note or a folder of the vault: asked as Files
    /// asks, the question saying which notes link to what goes (NOTE-U7).
    package func trashNote(_ url: URL) {
        let notes = notesModel(for: url)
        let isFolder = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
        let said = notes.isLoaded ? NoteTrash.warning(index: notes.index, path: notes.path(of: url), isFolder: isFolder) : nil
        trashItem(url, said: said)
    }

    /// ⌘K's notes (NOTE-N5): the app vault's notes whose name, alias or
    /// path holds what was typed — from the index already read, never a
    /// read a keystroke — then Create Note “…” when no note has that name.
    /// An index never read is read once, and the open palette restocked.
    package func notePaletteItems(matching query: String) -> [PaletteItem] {
        guard Settings.shared.notesEnabled, !query.trimmingCharacters(in: .whitespaces).isEmpty else { return [] }
        let notes = self.notes
        guard notes.isLoaded else {
            if !notes.isLoading { notes.whenLoaded { [weak self] in self?.restockPalette() } }
            return []
        }
        var items = NotePalette.rows(query, in: notes.index).map { row in
            PaletteItem(
                id: "note.\(row.path)", group: .note, title: row.title, subtitle: row.subtitle,
                symbol: row.path.lowercased().hasSuffix(".excalidraw.md") ? "scribble.variable" : "note.text"
            ) { [weak self] _, _ in self?.openNote(notes.url(of: row.path)) }
        }
        if let name = NotePalette.creatable(query, in: notes.index) {
            let folder = notes.newNoteFolder(in: nil, beside: notes.current)
            let place = notes.vault.relativePath(of: folder)
            items.append(
                PaletteItem(
                    id: "note.create", group: .note, title: "Create Note “\(name)”", subtitle: place.isEmpty ? "In \(notes.vault.name)" : "In \(place)",
                    symbol: "square.and.pencil"
                ) { [weak self] _, _ in
                    guard let self else { return }
                    if let problem = NoteNaming.problem(name, in: folder) { return self.sayNotes(problem) }
                    do {
                        self.openNote(try notes.newNote(named: name, in: folder))
                    } catch {
                        self.reportNotesError(error)
                    }
                })
        }
        return items
    }

    /// The panel's filter found no note by that name: ⌘F on its Notes
    /// scope, searching what the notes say.
    package func searchNoteContents(_ query: String) {
        guard Settings.shared.notesEnabled, let terminal = store.selected?.terminal else { return }
        showSpotlight(for: terminal, needle: query)
        spotlight.scope = .notes
    }

    /// The notes' graph in the right-hand pane (which takes the slot, as
    /// every pane there does).
    @objc package func showNotesGraph(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        rightPane.graphOpened = true
        rightPane.mode = .graph
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    // MARK: Agents and branches

    /// View ▸ Notes ▸ Note for This Branch (NOTE-U5).
    @objc package func showBranchNote(_ sender: Any?) { openBranchNote() }

    /// View ▸ Notes ▸ Ask an Agent About This Note… (NOTE-U5).
    @objc package func askAgentAboutNote(_ sender: Any?) { askAgentAboutNote() }

    /// View ▸ Notes ▸ Live Preview: the note in front, as it reads while
    /// edited or as written (NOTE-U5).
    @objc package func toggleNoteLivePreview(_ sender: Any?) {
        guard editor?.active?.isNote == true else { return NSSound.beep() }
        editor?.toggleLivePreview()
    }

    /// View ▸ Notes ▸ Print Note… (NOTE-G13): the note in front as its
    /// reading view draws it — nothing fetched that the page wouldn't.
    @objc package func printNote(_ sender: Any?) {
        guard Settings.shared.notesEnabled, let editor, editor.active?.isNote == true else { return NSSound.beep() }
        editor.printNote()
    }

    /// View ▸ Notes ▸ Export Note as PDF… (NOTE-G13): where, asked; then
    /// the reading view printed to that file, in pages.
    @objc package func exportNoteAsPDF(_ sender: Any?) {
        guard Settings.shared.notesEnabled, let editor, let url = editor.active?.url, editor.active?.isNote == true, let window else {
            return NSSound.beep()
        }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.pdf]
        panel.nameFieldStringValue = url.deletingPathExtension().lastPathComponent + ".pdf"
        panel.canCreateDirectories = true
        panel.beginSheetModal(for: window) { [weak editor] response in
            guard response == .OK, let target = panel.url else { return }
            MainActor.assumeIsolated { editor?.printNote(saveTo: target) }
        }
    }

    /// View ▸ Notes ▸ Copy Drawing as PNG / SVG (NOTE-G12): the drawing in
    /// front as a picture, on the clipboard — an isolated run's own.
    @objc package func copyDrawingAsPNG(_ sender: Any?) { copyDrawing(svg: false) }
    @objc package func copyDrawingAsSVG(_ sender: Any?) { copyDrawing(svg: true) }

    package func copyDrawing(svg: Bool, done: @escaping @MainActor (Bool) -> Void = { _ in }) {
        guard let drawing = editor?.active?.drawing else {
            NSSound.beep()
            return done(false)
        }
        Task { @MainActor [weak self] in
            guard let data = await drawing.view.exportImage(svg: svg) else {
                self?.sayNotes(NotesSaid.drawingNotExported)
                return done(false)
            }
            guard let board = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) else { return done(false) }
            board.clearContents()
            if svg {
                // As an image for apps that take SVG, as text for the rest.
                board.setData(data, forType: NSPasteboard.PasteboardType("public.svg-image"))
                board.setString(String(decoding: data, as: UTF8.self), forType: .string)
            } else {
                board.setData(data, forType: .png)
            }
            done(true)
        }
    }

    /// View ▸ Notes ▸ Export Drawing… (NOTE-G12): where, asked — a `.png`,
    /// or `.svg` by the name's extension — then written there.
    @objc package func exportDrawing(_ sender: Any?) {
        guard let drawing = editor?.active?.drawing, let url = editor?.active?.url, let window else { return NSSound.beep() }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png, .svg]
        panel.allowsOtherFileTypes = false
        panel.canCreateDirectories = true
        panel.nameFieldStringValue = DrawingFile.title(of: url) + ".png"
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let target = panel.url else { return }
            MainActor.assumeIsolated { self?.exportDrawing(drawing, to: target) }
        }
    }

    /// The drawing as a picture at `target` — SVG for a `.svg`, else PNG.
    package func exportDrawing(_ drawing: DrawingModel, to target: URL, done: @escaping @MainActor (Bool) -> Void = { _ in }) {
        let svg = target.pathExtension.lowercased() == "svg"
        Task { @MainActor [weak self] in
            guard let data = await drawing.view.exportImage(svg: svg) else {
                self?.sayNotes(NotesSaid.drawingNotExported)
                return done(false)
            }
            do {
                try data.write(to: target, options: .atomic)
                done(true)
            } catch {
                self?.sayNotes("The drawing couldn't be saved: \(error.localizedDescription)")
                done(false)
            }
        }
    }

    /// The notes' menu items that need a note in front, greyed without one;
    /// Live Preview ticked while the note is in it. Nil for any other item.
    package func validateNotesMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(copyDrawingAsPNG(_:)), #selector(copyDrawingAsSVG(_:)), #selector(exportDrawing(_:)):
            return Settings.shared.notesEnabled && editor?.active?.drawing != nil
        case #selector(askAgentAboutNote(_:)), #selector(printNote(_:)), #selector(exportNoteAsPDF(_:)):
            return Settings.shared.notesEnabled && editor?.active?.isNote == true
        case #selector(toggleNoteLivePreview(_:)):
            item.state = editor?.active?.isNote == true && editor?.active?.livePreview == true ? .on : .off
            return Settings.shared.notesEnabled && editor?.active?.isNote == true
        case #selector(newNote(_:)), #selector(showBranchNote(_:)), #selector(openPreviousDailyNote(_:)), #selector(openNextDailyNote(_:)):
            return Settings.shared.notesEnabled
        default:
            return nil
        }
    }

    /// ⌘L for a note: the editor's selection in it, or all of it, to an agent.
    package func askAgentAboutNote() {
        guard let editor, let buffer = editor.active, buffer.isNote, let url = buffer.url else { return }
        let selection = editor.textView.selectedRange()
        let text =
            selection.length > 0 ? (buffer.storage.string as NSString).substring(with: selection) : buffer.storage.string
        let header = "From my note “\(notes.path(of: url))”:\n\n"
        let selected = store.selected
        let agents = store.tabs.filter { $0.askableAgent != nil }
        let ordered = agents.filter { $0.id == selected?.id } + agents.filter { $0.id != selected?.id }
        presentAskAgent(text: header + text, command: nil, folder: selected?.workingDirectory, targets: ordered)
    }

    /// The note for the selected tab's branch, made the first time.
    package func openBranchNote() {
        guard let root = store.selected?.checkoutSource?.root else { return sayNotes(NotesSaid.noCheckout) }
        openBranchNote(in: root)
    }

    /// The note for a checkout's branch, made the first time.
    package func openBranchNote(in root: URL) {
        guard Settings.shared.notesEnabled else { return NSSound.beep() }
        Task { [weak self] in
            guard let self, let url = await self.branchNote(in: root) else { return }
            self.openNote(url)
        }
    }

    /// A new branch note's text: from the template `notes.branchTemplate`
    /// names, read off the main thread, else Overterm's own (NOTE-G9).
    package func branchNoteText(repo: String, branch: String, checkout: String, date: Date) async -> String {
        let vault = notes.vault
        let setting = Settings.shared.notesBranchTemplate
        var template: String?
        if !setting.isEmpty { template = await Task.detached(priority: .userInitiated) { vault.branchTemplate(setting) }.value }
        return BranchNote.text(repo: repo, branch: branch, checkout: checkout, date: date, template: template, settings: vault.settings)
    }

    /// The vault's note for `root`'s branch, written the first time it is
    /// asked for (never over one iCloud hasn't fetched); nil, said, for a
    /// checkout on no branch (NOTE-U11) — or a report when it can't be written.
    package func branchNote(in root: URL) async -> URL? {
        let branch = (try? await Git.run(["rev-parse", "--abbrev-ref", "HEAD"], in: root))?.trimmingCharacters(in: .whitespacesAndNewlines)
        let top = (try? await Git.run(["rev-parse", "--show-toplevel"], in: root))?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let branch, !branch.isEmpty, branch != "HEAD" else {
            sayNotes(NotesSaid.noBranch(root.lastPathComponent))
            return nil
        }
        // The main checkout's name, not a worktree's folder.
        let common = (try? await Git.run(["rev-parse", "--path-format=absolute", "--git-common-dir"], in: root))?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let repo = common.map { URL(fileURLWithPath: $0).deletingLastPathComponent().lastPathComponent } ?? root.lastPathComponent
        let url = notes.vault.root.appendingPathComponent(BranchNote.path(repo: repo, branch: branch))
        do {
            if !FileManager.default.fileExists(atPath: url.path), !NoteFiles.isEvicted(url) {
                let text = await branchNoteText(repo: repo, branch: branch, checkout: top ?? root.path, date: Date())
                try NoteFiles.write(text, to: url)
                notes.reload()
            }
            return url
        } catch {
            reportNotesError(error)
            return nil
        }
    }

    // MARK: From the terminal

    /// Terminal text at the end of today's note — in its buffer when the
    /// note is open in any window (an edit like any), else in the file,
    /// fetched from iCloud first if it must be. The note isn't opened: the
    /// terminal keeps the keyboard.
    package func appendToTodaysNote(_ text: String, command: String?, folder: String?) {
        guard Settings.shared.notesEnabled else { return }
        let url: URL
        do {
            url = try notes.dailyNote()
        } catch {
            return reportNotesError(error)
        }
        // A pane's text, into a file iCloud or Obsidian may sync: its token shapes masked.
        let entry = NoteAppend.entry(Secrets.maskTokens(in: text).text, command: command, folder: folder, date: Date(), settings: notes.vault.settings)
        appendToNote(url) { NoteAppend.append(entry, to: $0) }
    }

    /// A note's text changed at its end by `change` — in its buffer when
    /// the note is open in any window (an edit like any, undoable), else in
    /// the file through `NoteFiles`, fetched from iCloud first if it must
    /// be. The note isn't opened.
    package func appendToNote(_ url: URL, _ change: @escaping (String) -> String) {
        if let (editor, buffer) = openNoteBuffers(url).first {
            editor.replaceText(of: buffer, with: change(buffer.storage.string))
            return
        }
        NoteFiles.whenDownloaded(url) { [weak self] arrived in
            guard let self else { return }
            do {
                guard arrived else { throw NoteFiles.Problem.notDownloaded(url.deletingPathExtension().lastPathComponent) }
                let before = try NoteFiles.read(url)
                let after = change(before)
                try NoteFiles.write(after, to: url)
                self.keepNoteChange(
                    "Added to “\(url.deletingPathExtension().lastPathComponent)”", in: self.notesModel(for: url),
                    files: [NoteChange.File(path: url.path, before: before, after: after)])
                self.notes.reload()
            } catch {
                self.reportNotesError(error)
            }
        }
    }

    // MARK: Renaming, links and all

    /// Asks for a new name — a note's without `.md` — and renames it, the
    /// links to it written again (`moveNote`).
    package func renameNote(_ url: URL) {
        let isNote = url.pathExtension.lowercased() == "md"
        let shown = isNote ? url.deletingPathExtension().lastPathComponent : url.lastPathComponent
        askForName(title: "Rename", detail: shown, initial: shown, action: "Rename") { [weak self] name in
            guard let self, name != shown else { return nil }
            let file = isNote && !name.lowercased().hasSuffix(".md") ? name + ".md" : name
            let target = url.deletingLastPathComponent().appendingPathComponent(file)
            // A change of case only is the same file to a case-insensitive disk.
            if file.lowercased() != url.lastPathComponent.lowercased(), let problem = Self.nameProblem(file, at: target) { return problem }
            guard self.notesModel(for: url).vault.contains(target) else { return "The name can't leave the vault." }
            self.moveNote(url, to: target)
            return nil
        }
    }

    /// A drop in the Notes panel: each note, file or folder into `folder`
    /// (NoteMove), the links to it written again — not onto a name there is
    /// already, nor out of the vault.
    package func moveNotes(_ urls: [URL], into folder: URL) {
        let notes = notesModel(for: folder)
        let root = notes.vault.root
        // Every name already there said once, in one sheet (NOTE-U11).
        var taken: [String] = []
        for url in urls {
            guard let target = NoteMove.target(of: url, into: folder, vault: root) else { continue }
            if FileManager.default.fileExists(atPath: target.path) {
                taken.append(target.lastPathComponent)
                continue
            }
            moveNote(url, to: target)
        }
        if let said = NotesSaid.dropConflicts(taken, in: notes.vault.relativePath(of: folder)) { sayNotes(said) }
    }

    /// Moves a note, file or folder of the vault, and writes again every
    /// link the move would break (NoteRename). The notes to rewrite are
    /// read, fetched from iCloud if they must be, and written off the main
    /// thread; a note open with unsaved edits — in any window — gets the
    /// change in its buffer, still unsaved, and tabs everywhere follow.
    package func moveNote(_ url: URL, to target: URL) {
        let notes = notesModel(for: url)
        notes.whenLoaded { [weak self] in
            guard let self else { return }
            let index = notes.index
            let root = notes.vault.root
            let settings = notes.vault.settings
            let old = notes.path(of: url)
            let new = notes.path(of: target)
            let moves = NoteRename.moves(of: old, to: new, files: index.resolver.files)
            var buffers: [String: (EditorViewController, EditorBuffer)] = [:]
            for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
                for buffer in controller.editor?.buffers ?? [] where buffer.document.isDirty {
                    if let open = buffer.url, notes.vault.contains(open), let editor = controller.editor { buffers[notes.path(of: open)] = (editor, buffer) }
                }
            }
            let unsaved = buffers.mapValues { $0.1.storage.string }
            Task { [weak self] in
                let outcome = await Task.detached(priority: .userInitiated) {
                    Self.move(url, to: target, root: root, index: index, moves: moves, settings: settings, unsaved: unsaved)
                }.value
                guard let self else { return }
                if let error = outcome.moveError { return self.reportNotesError(error) }
                for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
                    controller.editor?.filesMoved(from: url, to: target)
                }
                for (path, text) in outcome.rewrites {
                    if let (editor, buffer) = buffers[path] { editor.replaceText(of: buffer, with: text) }
                }
                for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
                    controller.editor?.reloadIfChangedOnDisk()
                }
                // What the move wrote into closed notes, kept to undo (NOTE-N8).
                let written = outcome.rewrites.compactMap { entry -> NoteChange.File? in
                    let (path, text) = entry
                    guard unsaved[path] == nil, !outcome.failed.contains(path), let before = outcome.before[path] else { return nil }
                    return NoteChange.File(path: root.appendingPathComponent(moves[path] ?? path).path, before: before, after: text)
                }
                self.keepNoteChange(
                    "Moved “\(url.deletingPathExtension().lastPathComponent)” to \(new)", in: notes, files: written,
                    move: NoteChange.Move(from: url.path, to: target.path))
                if notes.current?.standardizedFileURL == url.standardizedFileURL { notes.current = target }
                notes.expandFolders(of: target)
                notes.reload()
                self.tree.reload()
                if let error = outcome.writeErrors.first { self.reportNotesError(error) }
            }
        }
    }

    private struct MoveOutcome: @unchecked Sendable {
        var rewrites: [String: String] = [:]
        /// Each rewritten note's text as read, before the move wrote it again.
        var before: [String: String] = [:]
        var moveError: Error?
        var writeErrors: [Error] = []
        /// The rewrites that couldn't be written: nothing of Overterm's in them to undo.
        var failed: Set<String> = []
    }

    /// The move and the files' rewrites — off the main thread: reading a
    /// note iCloud hasn't downloaded waits for it.
    private nonisolated static func move(
        _ url: URL, to target: URL, root: URL, index: NotesIndex, moves: [String: String], settings: ObsidianSettings,
        unsaved: [String: String]
    ) -> MoveOutcome {
        var outcome = MoveOutcome()
        var before: [String: String] = [:]
        outcome.rewrites = NoteRename.rewrites(index: index, moves: moves, settings: settings, unsaved: unsaved) { path in
            let text = try? NoteFiles.read(root.appendingPathComponent(path))
            if let text { before[path] = text }
            return text
        }
        outcome.before = before
        do {
            try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            try NoteFiles.move(url, to: target)
        } catch {
            outcome.moveError = error
            outcome.rewrites = [:]
            return outcome
        }
        for (path, text) in outcome.rewrites where unsaved[path] == nil {
            do {
                try NoteFiles.write(text, to: root.appendingPathComponent(moves[path] ?? path))
            } catch {
                outcome.writeErrors.append(error)
                outcome.failed.insert(path)
            }
        }
        return outcome
    }

    // MARK: Putting Overterm's own change back (NOTE-N8)

    /// A change Overterm wrote into closed notes, kept to undo — only while
    /// Settings ▸ Notes keeps them: each is a note's text outside the vault.
    package func keepNoteChange(_ label: String, in notes: NotesModel, files: [NoteChange.File], move: NoteChange.Move? = nil) {
        guard Settings.shared.notesKeepChanges else { return }
        NoteChanges.shared.record(NoteChange(label: label, vault: notes.vault.root, files: files, move: move))
    }

    /// View ▸ Notes ▸ Undo Overterm’s Last Note Change…: the last change
    /// Overterm wrote into closed notes, said and asked, then put back —
    /// only while each note still says what Overterm wrote.
    @objc package func revertLastNoteChange(_ sender: Any?) {
        guard Settings.shared.notesEnabled, let window else { return }
        guard Settings.shared.notesKeepChanges else {
            return sayNotes("Overterm keeps no copy of what it writes into notes — Settings ▸ Notes ▸ Keep a copy before Overterm changes a closed note.")
        }
        guard let change = NoteChanges.shared.last() else { return sayNotes("Overterm hasn't changed a closed note lately — there is nothing to put back.") }
        if let refusal = noteChangeRefusal(change) { return sayNotes(refusal) }
        let alert = NSAlert()
        alert.messageText = "Undo Overterm’s last change to your notes?"
        alert.informativeText = change.question()
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Put Back")
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertSecondButtonReturn, let self else { return }
            self.putBack(change)
        }
    }

    /// Why `change` can't be put back now: a note open with edits not
    /// saved, changed since, gone — or nil.
    private func noteChangeRefusal(_ change: NoteChange) -> String? {
        let paths = change.files.map(\.path) + (change.move.map { [$0.to] } ?? [])
        for path in paths where openNoteBuffers(URL(fileURLWithPath: path)).contains(where: { $0.1.document.isDirty }) {
            return "“\(URL(fileURLWithPath: path).deletingPathExtension().lastPathComponent)” is open with edits not saved — save or close it first."
        }
        return change.refusal(
            read: { try? NoteFiles.read(URL(fileURLWithPath: $0)) }, exists: { FileManager.default.fileExists(atPath: $0) },
            sameFile: Self.sameFile)
    }

    /// Whether two paths are one file, by its identity on the disk: a
    /// rename of case only on a disk that ignores case.
    private nonisolated static func sameFile(_ a: String, _ b: String) -> Bool {
        func identity(_ path: String) -> (any NSObjectProtocol & NSCopying & NSSecureCoding)? {
            (try? URL(fileURLWithPath: path).resourceValues(forKeys: [.fileResourceIdentifierKey]))?.fileResourceIdentifier
        }
        guard let first = identity(a), let second = identity(b) else { return false }
        return first.isEqual(second)
    }

    /// Read again at the button, then the move undone and each note's text put back.
    private func putBack(_ change: NoteChange) {
        if let refusal = noteChangeRefusal(change) { return sayNotes(refusal) }
        var moveUndone = false
        var restored: [NoteChange.File] = []
        do {
            if let move = change.move {
                let from = URL(fileURLWithPath: move.from)
                let to = URL(fileURLWithPath: move.to)
                try NoteFiles.move(to, to: from)
                moveUndone = true
                for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
                    controller.editor?.filesMoved(from: to, to: from)
                }
            }
            for file in change.files {
                try NoteFiles.write(file.before, to: URL(fileURLWithPath: change.restoredPath(of: file)))
                restored.append(file)
            }
        } catch {
            // Stopped partway: what was done is forgotten, what is left kept
            // where it is now — never a change that can't be put back.
            if moveUndone || !restored.isEmpty {
                NoteChanges.shared.forget(change)
                if let left = change.remainder(restored: restored, moveUndone: moveUndone) { NoteChanges.shared.record(left) }
            }
            reportNotesError(error)
            for model in [notes] + NotesModel.openedDocs { model.reload() }
            tree.reload()
            return
        }
        NoteChanges.shared.forget(change)
        for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
            controller.editor?.reloadIfChangedOnDisk()
        }
        for model in [notes] + NotesModel.openedDocs { model.reload() }
        tree.reload()
    }

    /// View ▸ Notes ▸ This Note’s Git History: a vault kept in git (the
    /// Obsidian Git plugin's) shows the note's last five commits' changes
    /// to it as a review tab — the review's own diff, of this file alone.
    @objc package func showNoteGitHistory(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        guard let buffer = editor?.active, buffer.isNote, let url = buffer.url else { return sayNotes("Open a note in the editor first.") }
        let name = url.deletingPathExtension().lastPathComponent
        Task { @MainActor [weak self] in
            let top = (try? await Git.run(["rev-parse", "--show-toplevel"], in: url.deletingLastPathComponent()))?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard let self else { return }
            guard let top, !top.isEmpty else {
                return self.sayNotes(
                    "“\(name)” isn't in a git repository, so it has no history here — Undo Overterm’s Last Note Change… puts back what Overterm wrote.")
            }
            let root = URL(fileURLWithPath: top, isDirectory: true)
            guard let relative = Self.pathInRepository(url, root: root) else { return NSSound.beep() }
            let log = (try? await Git.run(["log", "-n", "5", "--format=%H", "--", relative], in: root)) ?? ""
            let commits = log.split(separator: "\n").map(String.init).filter { !$0.isEmpty }
            guard let newest = commits.first, let oldest = commits.last else { return self.sayNotes("“\(name)” isn't committed yet: it has no history in git.") }
            let parent = (try? await Git.run(["rev-parse", "--verify", "--quiet", oldest + "^1"], in: root))?.trimmingCharacters(in: .whitespacesAndNewlines)
            let base = parent.flatMap { $0.isEmpty ? nil : $0 } ?? DiffModel.emptyTree
            self.openReview(.paths(base: base, head: newest, paths: [relative]), in: root)
        }
    }

    package func reportNotesError(_ error: Error) {
        guard let window else { return }
        NSAlert(error: error).beginSheetModal(for: window)
    }

    /// What couldn't be done, said in a sentence (NOTE-U11) — where a beep
    /// said it before.
    package func sayNotes(_ text: String) {
        guard let window else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = text
        alert.beginSheetModal(for: window)
    }
}

// MARK: Runnable blocks

extension TerminalWindowController {
    /// A note's shell block, run: shown whole and asked about — naming the
    /// tab it goes to — then typed into that tab and Return pressed. Never
    /// without the question: a note may come from anywhere (a shared vault,
    /// an agent), and Return on the sheet is Cancel.
    package func runNoteCommand(_ command: String) {
        guard let window, let tab = store.selected else { return NSSound.beep() }
        let pane = tab.terminal
        if let refusal = NoteRunbook.refusal(kind: tab.kind, terraformAsking: terraformAsking(tab)) {
            let alert = NSAlert()
            alert.messageText = "Not run in “\(tab.title)”"
            alert.informativeText = refusal
            alert.beginSheetModal(for: window)
            return
        }
        let alert = NSAlert()
        // The tab named with what it is (a remote shell, a pod's, a context's) — where the command lands.
        alert.messageText = tab.kind == .shell ? "Run this in “\(tab.title)”?" : "Run this in “\(tab.title)” — \(tab.kind.name)?"
        alert.informativeText = VisibleText.displayed(command)
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Run")
        alert.beginSheetModal(for: window) { [weak self] response in
            // The pane the question named, still there and still not at an ask.
            guard response == .alertSecondButtonReturn, let self, tab.terminals.contains(where: { $0 === pane }), !self.terraformAsking(tab) else { return }
            pane.insertText(command)
            pane.pressReturn()
            self.focusSelectedTerminal()
        }
    }
}
