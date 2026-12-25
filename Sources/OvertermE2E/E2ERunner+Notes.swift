#if E2E
import AppKit

/// Notes: the vault in the sidebar, its notes in the editor.
extension E2ERunner {
    package func notesScenario() async {
        let notes = app.notes
        let root = notes.vault.root
        check("an isolated run has a vault of its own", root.path.contains(AppEnvironment.supportDirectory.path), root.path)
        try? FileManager.default.removeItem(at: root)
        func write(_ path: String, _ text: String) {
            let url = root.appendingPathComponent(path)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? text.write(to: url, atomically: true, encoding: .utf8)
        }
        write("Welcome.md", "# Welcome\n\nSee [[Plan]].\n")
        write("Projects/Plan.md", "---\ntags: [work]\n---\n# Plan\n\nBack to [[Welcome]].\n- [ ] ship it\n")
        write(".obsidian/daily-notes.json", #"{"folder": "Daily", "format": "YYYY-MM-DD"}"#)
        notes.settingsChanged()

        app.sidebarPanel.panel = .files
        await pause(0.2)
        check("the vault isn't read while the panel isn't showing", !notes.visible && notes.tree == nil)
        app.showNotes(nil)
        check("Notes shows the vault", await eventually(5) { notes.visible && notes.tree?.allNotes.count == 2 })
        check("in Obsidian's order", notes.tree?.children?.map(\.name) == ["Projects", "Welcome"], "\(notes.tree?.children?.map(\.name) ?? [])")
        check("its links are indexed", notes.index.backlinks(of: "Welcome.md").map(\.source) == ["Projects/Plan.md"])
        check("its tags too", notes.index.tags["work"] == 1)

        if let sidebar = app.sidebarItem?.viewController.view,
            let panel = Self.find(NSView.self, in: sidebar, where: { $0.className.contains("Hosting") })
        {
            let frame = panel.convert(panel.bounds, to: nil)
            let column = sidebar.convert(sidebar.bounds, to: nil)
            check("the panel stays inside its column", frame.minX >= column.minX - 1 && frame.maxX <= column.maxX + 1, "\(frame) \(column)")
        }

        let plan = root.appendingPathComponent("Projects/Plan.md")
        await notesKeyboardChecks(notes: notes, plan: plan)
        app.openNote(plan)
        guard let editor = app.editor else { return check("editor exists", false) }
        check("a note opens in the editor", await eventually(3) { editor.active?.url?.standardizedFileURL == plan.standardizedFileURL })
        check("and is the one the tree marks", await eventually(2) { notes.current?.standardizedFileURL == plan.standardizedFileURL })
        check("its folder is open in the tree", notes.expanded.contains(plan.deletingLastPathComponent().standardizedFileURL.path))

        // A file that isn't a note in the editor: the tree marks nothing, but
        // the lower panes stay on the last note, named — they went blank.
        let outside = scratch.appendingPathComponent("not-a-note.txt")
        try? "plain text\n".write(to: outside, atomically: true, encoding: .utf8)
        app.openInEditor(outside)
        check("a file outside the vault marks no note", await eventually(3) { editor.active?.url?.lastPathComponent == "not-a-note.txt" && notes.current == nil })
        check(
            "the panes stay on the last note",
            notes.subject?.standardizedFileURL == plan.standardizedFileURL, notes.subject?.lastPathComponent ?? "none")
        notes.detail = .outline
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "and say which note they are for",
                await eventually(3) { Self.accessibilityElement("notesDetailSubject", in: sidebar)?.text.contains("Plan") == true },
                Self.accessibilityElement("notesDetailSubject", in: sidebar)?.text ?? "not shown")
            Self.accessibilityTree(false)
        }
        app.openNote(plan)
        check("the note again is the panes' own", await eventually(3) { notes.current?.standardizedFileURL == plan.standardizedFileURL })

        // New Note asks the name first: "Untitled" offered, selected, and
        // nothing made until it is answered.
        let untitled = root.appendingPathComponent("Untitled.md")
        func nameField() -> NSTextField? {
            Self.find(NSTextField.self, in: window.attachedSheet?.contentView, where: { $0.identifier?.rawValue == "fileNameField" })
        }
        app.newNote(in: nil)
        check("New Note asks for the note's name", await eventually(2) { nameField() != nil })
        check("offering Untitled", nameField()?.stringValue == "Untitled", nameField()?.stringValue ?? "no field")
        check(
            "selected, to be typed over",
            await eventually(2) { nameField()?.currentEditor()?.selectedRange == NSRange(location: 0, length: 8) },
            "\(nameField()?.currentEditor()?.selectedRange ?? NSRange(location: NSNotFound, length: 0))")
        _ = clickSheetButton("Cancel")
        _ = await eventually(2) { self.window.attachedSheet == nil }
        check("Cancel makes no note", !FileManager.default.fileExists(atPath: untitled.path))
        app.newNote(in: nil)
        _ = await eventually(2) { nameField() != nil }
        nameField()?.stringValue = "Ideas: one"
        _ = clickSheetButton("Create")
        check(
            "a name Obsidian can't take is refused, saying why",
            await eventually(2) { self.sheetTexts().contains { $0.contains("can't have “:”") } }, "\(sheetTexts())")
        nameField()?.stringValue = "Untitled"
        _ = clickSheetButton("Create")
        check("New Note makes the note named and opens it", await eventually(3) { editor.active?.url?.lastPathComponent == "Untitled.md" })
        check("in the vault", FileManager.default.fileExists(atPath: untitled.path))
        app.newNote(in: nil)
        _ = await eventually(2) { nameField() != nil }
        check("the next one offers a name not taken", nameField()?.stringValue == "Untitled 1", nameField()?.stringValue ?? "no field")
        nameField()?.stringValue = "Untitled"
        _ = clickSheetButton("Create")
        check(
            "and a taken one is refused",
            await eventually(2) { self.sheetTexts().contains { $0.contains("already") } }, "\(sheetTexts())")
        _ = clickSheetButton("Cancel")
        _ = await eventually(2) { self.window.attachedSheet == nil }

        app.openDailyNote(nil)
        let daily = notes.vault.dailyNote(for: Date())
        check("Today's Note goes where Obsidian's settings say", daily.path.contains("/Daily/") && FileManager.default.fileExists(atPath: daily.path), daily.path)
        check("and opens", await eventually(3) { editor.active?.url?.standardizedFileURL == daily.standardizedFileURL })
        check("the tree picks up what was written", await eventually(5) { notes.tree?.allNotes.count == 4 }, "\(notes.tree?.allNotes.map(\.name) ?? [])")

        // NOTE-G8: Previous and Next Daily Note step from the one open, to the nearest the vault has.
        let earlier = notes.vault.dailyNote(for: Date().addingTimeInterval(-3 * 86400))
        try? FileManager.default.createDirectory(at: earlier.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? "earlier\n".write(to: earlier, atomically: true, encoding: .utf8)
        notes.reload()
        _ = await eventually(5) { notes.index.paths.contains(notes.vault.relativePath(of: earlier)) }
        app.openPreviousDailyNote(nil)
        check(
            "Previous Daily Note opens the nearest earlier one",
            await eventually(3) { editor.active?.url?.standardizedFileURL == earlier.standardizedFileURL }, editor.active?.url?.path ?? "none")
        app.openNextDailyNote(nil)
        check("and Next Daily Note today's again", await eventually(3) { editor.active?.url?.standardizedFileURL == daily.standardizedFileURL })
        editor.closeBuffers(editor.buffers.filter { $0.url?.standardizedFileURL == earlier.standardizedFileURL }, showing: editor.active)
        try? FileManager.default.removeItem(at: earlier)
        notes.reload()
        _ = await eventually(5) { notes.tree?.allNotes.count == 4 }

        await outgoingLinkChecks(notes: notes, root: root)
        await taskFilterChecks(notes: notes)
        await readingView(notes: notes, root: root)
        await notesCanvasChecks(notes: notes, root: root)
        await notesBasesChecks(notes: notes, root: root)

        // Renamed: every link to it written again, the open tab following.
        let welcome = root.appendingPathComponent("Welcome.md")
        app.openNote(welcome)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Welcome.md" }
        app.moveNote(welcome, to: root.appendingPathComponent("Start.md"))
        let planText = { (try? String(contentsOf: plan, encoding: .utf8)) ?? "" }
        check("a rename writes the links to it again", await eventually(3) { planText().contains("Back to [[Start]].") }, planText())
        // The links are written off the main thread and the tab follows when
        // that is done: seeing the file rewritten doesn't mean the tab has.
        check("its tab follows it", await eventually(3) { editor.active?.url?.lastPathComponent == "Start.md" }, editor.active?.url?.lastPathComponent ?? "no tab")
        check("and the index knows it", await eventually(3) { notes.index.backlinks(of: "Start.md").contains { $0.source == "Projects/Plan.md" } })
        // Move to Trash… says which notes link to it (NOTE-U7); Cancel keeps it.
        app.trashNote(root.appendingPathComponent("Start.md"))
        check(
            "the trash question names the notes that link to it",
            await eventually(2) { self.sheetTexts().contains { $0.contains("to it") && $0.contains("“Plan”") } }, "\(sheetTexts())")
        _ = clickSheetButton("Cancel")
        _ = await eventually(2) { self.window.attachedSheet == nil }
        check("Cancel keeps the note", FileManager.default.fileExists(atPath: root.appendingPathComponent("Start.md").path))

        // The lower half: backlinks with their lines, tags, tasks.
        notes.detail = .backlinks
        let lines = notes.backlinkLines(of: "Start.md")
        check("backlinks carry the line they're on", lines.contains { $0.source == "Projects/Plan.md" && $0.text == "Back to [[Start]]." }, "\(lines)")
        notes.tagFilter = "work"
        let tree = notes.tree ?? NoteItem(url: root, kind: .folder)
        let tagged = Set(notes.index.notes(tagged: "work").map { notes.url(of: $0).standardizedFileURL.path })
        let rows = NotesPanelView.rows(tree, query: "", expanded: [], tagged: tagged).map(\.item.name)
        check("a tag picked lists its notes", rows == ["Plan"], "\(rows)")
        let folders = NotesPanelView.rows(tree, query: "", expanded: [], tagged: tagged).map(\.folder)
        check("each with its folder beside it", folders == ["Projects"], "\(folders)")
        notes.tagFilter = nil
        editor.filesRemoved(at: plan)
        let taskLine = planText().components(separatedBy: "\n").firstIndex { $0.hasPrefix("- [ ] ship it") } ?? -1
        app.toggleNoteTask(plan, line: taskLine)
        check("a task ticked in the pane is ticked in its file", planText().contains("- [x] ship it"), planText())
        // NOTE-U11: what can't be done is said, not beeped.
        app.toggleNoteTask(plan, line: 999, text: "a task nobody wrote")
        check(
            "a task that moved says so", await eventually(2) { self.sheetTexts().contains { $0.contains("is no longer in “Plan”") } },
            "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }
        // A drop onto names already there: one sheet naming them all.
        try? FileManager.default.createDirectory(at: root.appendingPathComponent("Elsewhere"), withIntermediateDirectories: true)
        try? "a\n".write(to: root.appendingPathComponent("Elsewhere/Start.md"), atomically: true, encoding: .utf8)
        try? "b\n".write(to: root.appendingPathComponent("Elsewhere/Untitled.md"), atomically: true, encoding: .utf8)
        app.moveNotes([root.appendingPathComponent("Elsewhere/Start.md"), root.appendingPathComponent("Elsewhere/Untitled.md")], into: root)
        check(
            "a drop's names already there are said once, together",
            await eventually(2) { self.sheetTexts().contains { $0.contains("“Start.md”") && $0.contains("“Untitled.md”") } }, "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }
        try? FileManager.default.removeItem(at: root.appendingPathComponent("Elsewhere"))
        notes.reload()
        _ = await eventually(3) { !notes.index.paths.contains { $0.hasPrefix("Elsewhere/") } }

        // `[[` completes the vault's notes; the link is closed on accepting.
        app.openNote(untitled)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Untitled.md" }
        if editor.active?.showsPreview == true { editor.toggleMarkdownPreview() }
        editor.textView.setSelectedRange(NSRange(location: (editor.textView.string as NSString).length, length: 0))
        editor.textView.insertText("See [[Sta", replacementRange: editor.textView.selectedRange())
        _ = editor.updateNoteCompletion()
        let offered = editor.completion.map { state in state.shown.map { state.candidates[$0].label } } ?? []
        check("[[ offers the vault's notes", editor.completion?.isNote == true && offered.first == "Start", "\(offered)")
        editor.acceptCompletion(at: 0)
        check("accepting writes the link, closed", editor.textView.string.hasSuffix("See [[Start]]"), editor.textView.string)
        editor.textView.insertText(" #wo", replacementRange: editor.textView.selectedRange())
        _ = editor.updateNoteCompletion()
        let tags = editor.completion.map { state in state.shown.map { state.candidates[$0].label } } ?? []
        check("# offers the vault's tags", tags == ["work"], "\(tags)")
        editor.dismissCompletion()

        // An image pasted lands where the vault keeps attachments, embedded.
        let board = NSPasteboard(name: NSPasteboard.Name("overterm-e2e-\(UUID().uuidString)"))
        board.clearContents()
        let image = NSImage(size: NSSize(width: 4, height: 4))
        image.lockFocus()
        NSColor.red.setFill()
        NSRect(x: 0, y: 0, width: 4, height: 4).fill()
        image.unlockFocus()
        board.setData(image.tiffRepresentation, forType: .tiff)
        check("an image pastes into a note", editor.pasteIntoNote(from: board))
        let pasted = (try? FileManager.default.contentsOfDirectory(atPath: root.path))?.filter { $0.hasPrefix("Pasted image ") } ?? []
        check("saved as Obsidian names it", pasted.count == 1 && pasted[0].hasSuffix(".png"), "\(pasted)")
        check("and embedded at the caret", editor.textView.string.contains("![[\(pasted.first ?? "?")]]"), editor.textView.string)
        board.releaseGlobally()

        // Writing: lists go on, a URL links a selection, / commands, folds, a runnable block.
        await notesWritingChecks(editor)

        // Insert template: the vault's templates folder, its fields filled.
        write(".obsidian/templates.json", #"{"folder": "Templates"}"#)
        write("Templates/Meeting.md", "## {{title}} — {{date:YYYY}}\n")
        notes.reload()
        _ = await eventually(3) { notes.vault.settings.templatesFolder == "Templates" }
        check("the vault's templates are listed", notes.vault.templates.map(\.lastPathComponent) == ["Meeting.md"])
        if let template = notes.vault.templates.first {
            editor.insertTemplate(template)
            let year = String(Calendar.current.component(.year, from: Date()))
            check("a template inserts filled", editor.textView.string.contains("## Untitled — \(year)"), editor.textView.string)
        }

        // ⌘F finds notes by name and by what they say.
        if let terminal = app.store.selected?.terminal {
            app.spotlight.open(root: nil, terminal: terminal, needle: "ship it")
            let found = await eventually(5) {
                app.spotlight.rows.contains {
                    if case .note(let m) = $0 { return m.path == "Projects/Plan.md" && m.line > 0 }; return false
                }
            }
            check("⌘F finds a note by a line in it", found, "\(app.spotlight.rows.map(\.id))")
            app.spotlight.query = "Start"
            check(
                "and by its name",
                await eventually(3) {
                    app.spotlight.rows.contains {
                        if case .note(let m) = $0 { return m.path == "Start.md" && m.line == 0 }; return false
                    }
                })
            app.spotlight.close(keepTerminalSearch: false)
        }

        // The panel's filter is names only, and says so; a name nothing has
        // offers ⌘F's Notes scope, which reads what notes say.
        notes.query = "ship it"
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "a filter naming no note says so and offers searching contents",
                await eventually(3) {
                    let said = Self.accessibilityElement("notesNoMatch", in: sidebar)?.text ?? ""
                    return said.contains("No note is named") && said.contains("Search Contents")
                }, Self.accessibilityElement("notesNoMatch", in: sidebar)?.text ?? "not shown")
            Self.accessibilityTree(false)
        }
        app.notesActions.searchContents(notes.query)
        check("which opens ⌘F on its Notes scope", app.spotlight.scope == .notes && app.spotlight.query == "ship it", "\(app.spotlight.scope) \(app.spotlight.query)")
        check(
            "finding the note that says it",
            await eventually(5) {
                app.spotlight.rows.contains {
                    if case .note(let m) = $0 { return m.path == "Projects/Plan.md" && m.line > 0 }; return false
                }
            }, "\(app.spotlight.rows.map(\.id))")
        app.hideSpotlight(keepTerminalSearch: false)
        app.spotlight.scope = .all
        notes.query = ""

        // ⌘L for a note: Ask Agent's sheet, with the note in it.
        app.openNote(plan)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Plan.md" }
        // View ▸ Notes' items (NOTE-U5), sent as the menu sends them.
        let liveItem = NSMenuItem(title: "Live Preview", action: #selector(TerminalWindowController.toggleNoteLivePreview(_:)), keyEquivalent: "")
        let wasLive = editor.active?.livePreview == true
        check("Live Preview is offered for a note, ticked as it is", app.validateMenuItem(liveItem) && (liveItem.state == .on) == wasLive)
        app.toggleNoteLivePreview(nil)
        check("View ▸ Notes ▸ Live Preview switches the note's mode", editor.active?.livePreview == !wasLive)
        app.toggleNoteLivePreview(nil)
        // The header says the note's mode and the eye says a note's words (NOTE-U6).
        let eye = Self.find(NSButton.self, in: editor.view) { $0.identifier?.rawValue == "markdownPreviewButton" }
        check("the eye's tip says a note's reading view", eye?.toolTip?.hasPrefix("Reading View") == true, eye?.toolTip ?? "no eye")
        check(
            "the header shows the note's mode",
            editor.header.shownNoteMode == NoteMode.of(showsPreview: false, livePreview: wasLive), "\(String(describing: editor.header.shownNoteMode))")
        editor.setNoteMode(.source)
        check("Source shows the Markdown as written", editor.active?.livePreview == false && editor.header.shownNoteMode == .source)
        editor.setNoteMode(.reading)
        check("Reading opens the reading view", editor.active?.showsPreview == true && editor.header.shownNoteMode == .reading)
        check("and the eye then says the way back", eye?.toolTip?.hasPrefix("Back to Editing the Note") == true, eye?.toolTip ?? "no eye")
        editor.setNoteMode(.live)
        check("Live goes back to Live Preview", editor.active?.showsPreview == false && editor.active?.livePreview == true)
        if !wasLive { editor.setNoteMode(.source) }
        app.openInEditor(scratch.appendingPathComponent("not-a-note.txt"))
        check("a file that isn't a note shows no mode", await eventually(3) { editor.header.shownNoteMode == nil })
        app.openNote(plan)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Plan.md" }
        app.askAgentAboutNote(nil)
        check("Ask an Agent About This Note opens its sheet", await eventually(2) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }

        // Terminal output into today's note, under its command.
        editor.filesRemoved(at: daily)
        app.appendToTodaysNote("BUILD OK", command: "make app", folder: nil)
        let todays = (try? String(contentsOf: daily, encoding: .utf8)) ?? ""
        check("terminal text goes to today's note, fenced under its command", todays.contains("`make app`\n```\nBUILD OK\n```"), todays)
        await quickNoteChecks(daily: daily)

        // The graph, in the right-hand pane.
        app.openNote(plan)
        app.showNotesGraph(nil)
        check("Graph View takes the right-hand pane", app.rightPane.mode == .graph && app.diffItem?.isCollapsed == false)
        await notesGraphFilterChecks()
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(1.5)
            app.captureWindow(to: (png as NSString).deletingPathExtension + "-graph.png")
        }

        // A folder's New Tab Here: a terminal whose shell starts in it.
        let tabs = app.store.tabs.count
        let projects = root.appendingPathComponent("Projects")
        app.notesActions.newTab(projects)
        check(
            "New Tab Here opens a terminal in the folder",
            await eventually(5) {
                self.app.store.tabs.count == tabs + 1
                    && self.app.store.selected?.workingDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path }
                        == projects.resolvingSymlinksInPath().path
            }, app.store.selected?.workingDirectory ?? "-")

        await docsVaultChecks()

        app.sidebarPanel.panel = .files
        check("another panel stops the reading", await eventually(2) { !notes.visible })
    }

    /// A note read as Obsidian draws it: links, embeds, callouts, math,
    /// mermaid; a link followed, a task ticked in the text.
    /// NOTE-G1: the backlinks pane's Links to — the notes a note reaches,
    /// then what isn't written yet, its Create writing and opening it.
    private func outgoingLinkChecks(notes: NotesModel, root: URL) async {
        guard let editor = app.editor else { return }
        let linker = root.appendingPathComponent("Linker.md")
        try? "See [[Welcome]], [[Welcome]] again, [[E2E Unwritten]] and ![[missing.png]].\n".write(to: linker, atomically: true, encoding: .utf8)
        let unwritten = notes.vault.folderForNewNote(beside: linker).appendingPathComponent("E2E Unwritten.md")
        defer {
            let made = [linker, unwritten].map(\.standardizedFileURL)
            editor.closeBuffers(editor.buffers.filter { $0.url.map { made.contains($0.standardizedFileURL) } ?? false }, showing: nil)
            try? FileManager.default.removeItem(at: linker)
            try? FileManager.default.removeItem(at: unwritten)
            notes.reload()
        }
        notes.reload()
        _ = await eventually(5) { notes.index.notes["Linker.md"] != nil }
        let outgoing = notes.index.outgoing(of: "Linker.md")
        check(
            "Links to lists the notes a note reaches and the ones not written yet",
            outgoing.written == ["Welcome.md"] && outgoing.unwritten == ["E2E Unwritten"], "\(outgoing)")
        app.notesActions.createLinked("E2E Unwritten", linker)
        check(
            "Create writes a note not written yet, and opens it",
            await eventually(3) { editor.active?.url?.standardizedFileURL == unwritten.standardizedFileURL }, editor.active?.url?.path ?? "none")
    }

    /// NOTE-G10: the vault's tasks have a filter field over them.
    private func taskFilterChecks(notes: NotesModel) async {
        let detail = notes.detail
        let inVault = notes.tasksInVault
        defer {
            notes.detail = detail
            notes.tasksInVault = inVault
        }
        app.showNotes(nil)
        notes.detail = .tasks
        notes.tasksInVault = true
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        guard let sidebar = app.sidebarItem?.viewController.view else { return check("the sidebar", false) }
        check(
            "the vault's tasks have a filter field",
            await eventually(5) { Self.accessibilityElement("notesTasksFilter", in: sidebar) != nil })
    }

    private func readingView(notes: NotesModel, root: URL) async {
        guard let editor = app.editor else { return }
        let rich = root.appendingPathComponent("Rich.md")
        try? """
        ---
        status: draft
        tags: [demo, notes]
        ---
        # Rich

        Links to [[Welcome]], [[Projects/Plan#Plan|the plan]] and [[Nowhere]]. A ==highlight== and #inline-tag.%%hidden%%

        > [!warning] Careful
        > Inside the callout.

        Euler: $e^{i\\pi} + 1 = 0$

        ```mermaid
        graph TD
          A --> B
        ```

        ```swift
        let answer = 42
        ```

        Said once.[^why]

        <img src="nowhere.png" onerror="window.pwned = 1"><script>window.pwned = 2</script>

        [^why]: The footnote itself.

        - [ ] first task
        - [x] second task

        ![[Plan]]

        ![[dot.png]]

        ![[clip.m4a]]

        ![logo](https://images.example.test/logo.png)
        """.write(to: rich, atomically: true, encoding: .utf8)
        let dot = NSImage(size: NSSize(width: 6, height: 6))
        dot.lockFocus()
        NSColor.blue.setFill()
        NSRect(x: 0, y: 0, width: 6, height: 6).fill()
        dot.unlockFocus()
        if let tiff = dot.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
            try? png.write(to: root.appendingPathComponent("dot.png"))
        }
        try? Data(repeating: 0, count: 64).write(to: root.appendingPathComponent("clip.m4a"))
        notes.reload()
        _ = await eventually(3) { notes.index.notes["Rich.md"] != nil }
        app.openNote(rich)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Rich.md" }
        check("a note is a note in the editor", editor.active?.isNote == true)
        editor.toggleMarkdownPreview()
        guard let reader = editor.noteReader else { return check("the reading view is made", false) }
        check("⇧⌘V reads it", await eventually(5) { reader.renderCount > 0 && !reader.isHidden && editor.scrollView.isHidden })
        var text = ""
        reader.renderedText { text = $0 }
        _ = await eventually(3) { !text.isEmpty }
        check("its links read as their names", text.contains("Links to Welcome, the plan and Nowhere."), text)
        check("its properties are shown", text.contains("status") && text.contains("draft"), text)
        check("comments are hidden", !text.contains("hidden"), text)
        check("a callout has its title", text.contains("Careful") && !text.contains("[!warning]"), text)
        check("the embed is drawn in place", text.contains("Back to Welcome."), text)
        check("mermaid draws its diagram", await eventually(8) { reader.mermaidDrawn == 1 }, "\(reader.mermaidDrawn)")
        // Its SVG went through the page's own DOMPurify too: labels and the
        // theme's style — mermaid 13's, variables on the <svg> itself, no
        // <style> any more — kept, nothing to run.
        let diagram =
            (try? await reader.webView.evaluateJavaScript(
                "(() => { const s = document.querySelector('.mermaid svg'); return s ? [s.textContent.includes('A') && s.textContent.includes('B'), (s.getAttribute('style') || '').includes('--'), s.querySelectorAll('script, iframe, [onload], [onerror], [onclick]').length].join(' ') : '' })()"
            )) as? String ?? ""
        check("the diagram keeps its labels and style, and nothing runs", diagram == "true true 0", diagram)
        await readerFindChecks(reader)
        await remoteImageChecks(reader)
        // NOTE-G4: the vault's audio embedded is a player, from the vault.
        var player = ""
        reader.webView.evaluateJavaScript("[...document.querySelectorAll('audio[controls]')].map(a => a.getAttribute('src')).join(' ')") { value, _ in
            player = value as? String ?? ""
        }
        check("an embedded audio file is a player", await eventually(3) { player.hasPrefix("overterm-note://vault/") && player.hasSuffix("clip.m4a") }, player)
        // NOTE-G13: Export Note as PDF… — the reading view printed to a file, in pages.
        let pdf = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-note-\(UUID().uuidString).pdf")
        defer { try? FileManager.default.removeItem(at: pdf) }
        var printed: Bool?
        editor.printNote(saveTo: pdf) { printed = $0 }
        check("Export Note as PDF… prints the reading view", await eventually(15) { printed != nil } && printed == true, "\(String(describing: printed))")
        let head = (try? Data(contentsOf: pdf))?.prefix(5)
        check("to a PDF file", await eventually(5) { (try? Data(contentsOf: pdf))?.starts(with: Data("%PDF-".utf8)) == true }, "\(head.map { Array($0) } ?? [])")
        var hasMath = false
        reader.webView.evaluateJavaScript("document.querySelectorAll('.katex').length") { value, _ in
            hasMath = (value as? Int ?? 0) > 0
        }
        check("math is typeset", await eventually(2) { hasMath })
        // What the bundled libraries do, each: highlight.js colours code,
        // the footnote plugin numbers its note, and DOMPurify takes out a
        // note's script and handlers — the reading view's safety is its.
        var drawn: [String: Int] = [:]
        reader.webView.evaluateJavaScript(
            """
            ({ code: document.querySelectorAll('pre code .hljs-keyword').length,
               footnotes: document.querySelectorAll('.footnotes li').length,
               scripts: document.querySelectorAll('main script').length,
               handlers: [...document.querySelectorAll('main *')].filter(e => [...e.attributes].some(a => a.name.startsWith('on'))).length,
               pwned: window.pwned ? 1 : 0 })
            """
        ) { value, _ in
            drawn = (value as? [String: Any] ?? [:]).compactMapValues { $0 as? Int }
        }
        _ = await eventually(2) { !drawn.isEmpty }
        check("code is highlighted", (drawn["code"] ?? 0) > 0, "\(drawn)")
        check("a footnote is numbered and listed", drawn["footnotes"] == 1, "\(drawn)")
        check(
            "a note's script and handlers are taken out", drawn["scripts"] == 0 && drawn["handlers"] == 0 && drawn["pwned"] == 0, "\(drawn)")
        // An embedded image loads, through the app's scheme and DOMPurify.
        var loaded = -1
        for _ in 0..<20 where loaded <= 0 {
            reader.webView.evaluateJavaScript("[...document.images].filter(i => i.complete && i.naturalWidth > 0).length") { value, _ in
                loaded = value as? Int ?? 0
            }
            await pause(0.15)
        }
        check("an embedded image loads", loaded >= 1, "\(loaded)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(0.5)
            app.captureWindow(to: png)
        }

        // A task ticked in the view is ticked in the text.
        let line = (editor.active?.storage.string ?? "").components(separatedBy: "\n").firstIndex { $0.hasPrefix("- [ ] first") } ?? -1
        editor.toggleNoteTask(line: line)
        check("a task ticked there is ticked in the text", editor.active?.storage.string.contains("- [x] first task") == true)
        check("as an unsaved edit", editor.document.isDirty)
        editor.saveDocument(nil)

        // Live Preview: the same note as text, its markup hidden off the
        // caret's line.
        editor.toggleMarkdownPreview()
        check("the eye again gives the text back", await eventually(2) { !editor.scrollView.isHidden })
        check("a note opens in Live Preview", editor.active?.livePreview == true && editor.lineHeight.variable)
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        let source = editor.textView.string as NSString
        let link = source.range(of: "[[Welcome]]").location
        check(
            "a link's brackets are hidden off the caret's line",
            await eventually(3) { editor.textView.textStorage?.attribute(.noteHidden, at: link, effectiveRange: nil) != nil })
        editor.textView.setSelectedRange(NSRange(location: link + 4, length: 0))
        check(
            "and shown on it", await eventually(2) { editor.textView.textStorage?.attribute(.noteHidden, at: link, effectiveRange: nil) == nil })
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(0.5)
            app.captureWindow(to: (png as NSString).deletingPathExtension + "-live.png")
        }
        // Ticked in the reading view above: a box drawn ticked, unticked on a click.
        let box = source.range(of: "- [x] first").location
        guard box != NSNotFound else { return check("the ticked task is in the text", false, source as String) }
        // Painted with what is on screen, a moment after.
        editor.textView.scrollRangeToVisible(NSRange(location: box, length: 0))
        check(
            "a task's box is drawn",
            await eventually(3) {
                editor.textView.textStorage?.attribute(.noteDecoration, at: box + 2, effectiveRange: nil) as? NoteDecoration == .checkbox(done: true)
            })
        check("a click on it unticks it", editor.liveClick(at: box + 2) && editor.textView.string.contains("- [ ] first task"))
        // The caret on the task: its `- [ ]` as written, no box over it —
        // the two drawn on top of each other was the bug.
        editor.textView.setSelectedRange(NSRange(location: box + 8, length: 0))
        check(
            "editing a task shows its markup with no box over it",
            await eventually(2) { editor.textView.textStorage?.attribute(.noteDecoration, at: box + 2, effectiveRange: nil) == nil })
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        check(
            "and the box is back when the caret leaves",
            await eventually(2) { editor.textView.textStorage?.attribute(.noteDecoration, at: box + 2, effectiveRange: nil) != nil })
        editor.toggleMarkdownPreview()
        _ = await eventually(3) { !(editor.noteReader?.isHidden ?? true) }

        // A note opening on a heading: its size stays a heading's however
        // often the caret moves — it grew each restyle, from the first
        // character's font, and a note in a real vault became one word a screen.
        let headed = root.appendingPathComponent("Headed.md")
        try? "# Knowledge Graph\n\nSome text, [[Rich]].\n\nMore.\n".write(to: headed, atomically: true, encoding: .utf8)
        app.openNote(headed)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Headed.md" }
        if editor.active?.showsPreview == true { editor.toggleMarkdownPreview() }
        var sizes: [CGFloat] = []
        for location in [0, 25, 0, 30, 0, 25] {
            editor.textView.setSelectedRange(NSRange(location: location, length: 0))
            await pause(0.15)
            sizes.append((editor.textView.textStorage?.attribute(.font, at: 3, effectiveRange: nil) as? NSFont)?.pointSize ?? 0)
        }
        let body = (editor.textView.textStorage?.attribute(.font, at: 22, effectiveRange: nil) as? NSFont)?.pointSize ?? 0
        check("a heading keeps its size as the caret moves", Set(sizes).count == 1 && (sizes.first ?? 0) < 40, "\(sizes)")
        check("and the text under it is the body's", body > 0 && body < 20, "\(body)")

        // A link clicked in Live Preview opens its note in Live Preview —
        // the reading view it used to switch to changed the mode mid-sentence.
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        let toRich = (editor.textView.string as NSString).range(of: "[[Rich]]").location + 3
        check(
            "Live Preview draws a link as a link",
            await eventually(3) { editor.textView.textStorage?.attribute(.noteLink, at: toRich, effectiveRange: nil) != nil })
        check("a click on it follows it", editor.liveClick(at: toRich))
        check("its note opens", await eventually(3) { editor.active?.url?.lastPathComponent == "Rich.md" })
        check(
            "in Live Preview, as the link was clicked — not the reading view",
            editor.active?.showsPreview == false && editor.active?.livePreview == true && !editor.scrollView.isHidden,
            "showsPreview \(editor.active?.showsPreview == true), livePreview \(editor.active?.livePreview == true)")
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        let toPlan = (editor.textView.string as NSString).range(of: "the plan]]").location + 2
        _ = await eventually(3) { editor.textView.textStorage?.attribute(.noteLink, at: toPlan, effectiveRange: nil) != nil }
        check("a link to a heading follows it in Live Preview", editor.liveClick(at: toPlan))
        check(
            "to the heading's line in the text",
            await eventually(3) { editor.active?.url?.lastPathComponent == "Plan.md" && editor.active?.showsPreview == false && editor.selectedLine == 4 },
            "\(editor.active?.url?.lastPathComponent ?? "-") line \(editor.selectedLine)")

        // Dragged in the panel: a note into a folder, a folder into another
        // — the links to them written again, as a rename writes them.
        do {
            let inbox = root.appendingPathComponent("Inbox", isDirectory: true)
            let archive = root.appendingPathComponent("Archive", isDirectory: true)
            try? FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
            try? FileManager.default.createDirectory(at: archive, withIntermediateDirectories: true)
            let loose = root.appendingPathComponent("Loose.md")
            try? "A loose note.\n".write(to: loose, atomically: true, encoding: .utf8)
            let linking = root.appendingPathComponent("Linking.md")
            try? "See [[Loose]] and [the deep one](Inbox/Deep.md).\n".write(to: linking, atomically: true, encoding: .utf8)
            try? "Deep.\n".write(to: inbox.appendingPathComponent("Deep.md"), atomically: true, encoding: .utf8)
            notes.reload()
            _ = await eventually(3) { notes.index.resolver.files.contains("Loose.md") }
            app.moveNotes([loose], into: inbox)
            check(
                "a note dropped on a folder moves into it",
                await eventually(4) {
                    FileManager.default.fileExists(atPath: inbox.appendingPathComponent("Loose.md").path) && !FileManager.default.fileExists(atPath: loose.path)
                })
            app.moveNotes([inbox], into: archive)
            check(
                "a folder dropped on a folder moves, what is in it with it",
                await eventually(4) { FileManager.default.fileExists(atPath: archive.appendingPathComponent("Inbox/Deep.md").path) })
            // Obsidian matches a path's end: the link still finds it, unwritten.
            notes.reload()
            check(
                "and a link to it still finds it",
                await eventually(4) { notes.index.resolver.resolve("Inbox/Deep.md", from: "Linking.md") == "Archive/Inbox/Deep.md" })
            app.moveNotes([archive], into: archive.appendingPathComponent("Inbox"))
            check("a folder into its own: nothing moves", FileManager.default.fileExists(atPath: archive.appendingPathComponent("Inbox").path))
        }

        // A character typed in Live Preview is drawn as itself: it arrives in
        // the code font and is restyled to the note's, and a glyph made for
        // the one font drawn in the other was another letter ("." showed as
        // "e" until the next keystroke). Typed as keys, into this window,
        // and looked at every frame for half a second after each.
        do {
            let glyphNote = root.appendingPathComponent("Glyphs.md")
            try? "# A heading\n\nSome **bold** prose with a [[Start]] link\n\n- a point\n".write(to: glyphNote, atomically: true, encoding: .utf8)
            app.openNote(glyphNote)
            _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Glyphs.md" }
            if editor.active?.showsPreview == true { editor.toggleMarkdownPreview() }
            window.makeKeyAndOrderFront(nil)
            window.makeFirstResponder(editor.textView)
            await pause(0.5)
            func misdrawn(at position: Int) -> String? {
                guard let layout = editor.textView.layoutManager, let storage = editor.textView.textStorage, position >= 0, position < storage.length,
                    let font = storage.attribute(.font, at: position, effectiveRange: nil) as? NSFont
                else { return nil }
                var unit = (storage.string as NSString).character(at: position)
                var expected = CGGlyph(0)
                CTFontGetGlyphsForCharacters(font as CTFont, &unit, &expected, 1)
                let index = layout.glyphIndexForCharacter(at: position)
                let shown = layout.cgGlyph(at: index)
                // Drawn with the font the layout manager holds for it.
                let drawnFont = layout.textStorage?.attribute(.font, at: position, effectiveRange: nil) as? NSFont
                return shown == expected ? nil : "\(Character(UnicodeScalar(unit)!)) at \(position): glyph \(shown), \(drawnFont?.fontName ?? "?") has \(expected)"
            }
            var wrong: [String] = []
            let places = [
                ("Some **bold** prose with a [[Start]] link" as NSString).length + ("# A heading\n\n" as NSString).length,
                ("# A heading" as NSString).length, ("# A heading\n\nSome" as NSString).length,
            ]
            for place in places {
                editor.textView.setSelectedRange(NSRange(location: place, length: 0))
                await pause(0.2)
                for character in ".,e!:x" {
                    let key = String(character)
                    for type in [NSEvent.EventType.keyDown, .keyUp] {
                        if let event = NSEvent.keyEvent(
                            with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                            windowNumber: window.windowNumber, context: nil, characters: key, charactersIgnoringModifiers: key, isARepeat: false,
                            keyCode: 0)
                        {
                            window.sendEvent(event)
                        }
                    }
                    let position = editor.textView.selectedRange().location - 1
                    for _ in 0..<30 {
                        if let problem = misdrawn(at: position), !wrong.contains(problem) { wrong.append(problem) }
                        await pause(0.016)
                    }
                }
            }
            check("characters typed in Live Preview are drawn as themselves", wrong.isEmpty, wrong.prefix(6).joined(separator: "; "))
        }

        // Typing at the end of a long note: the page stays where it is. Every
        // keystroke restyled a screen above the caret, the lines there were
        // estimated again, and the page jumped up as the last line was typed.
        let long = root.appendingPathComponent("Long.md")
        let sections = (1...60).map { "## Part \($0)\n\nSome **bold** text with a [[Rich]] link, a #tag and `code`.\n\n- [ ] a task\n- a point\n" }
        try? (sections.joined(separator: "\n") + "\nThe end").write(to: long, atomically: true, encoding: .utf8)
        app.openNote(long)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Long.md" }
        if editor.active?.showsPreview == true { editor.toggleMarkdownPreview() }
        let end = (editor.textView.string as NSString).length
        editor.textView.setSelectedRange(NSRange(location: end, length: 0))
        editor.textView.scrollRangeToVisible(NSRange(location: end, length: 0))
        await pause(0.4)
        var tops: [CGFloat] = []
        for character in " and more Som" {
            editor.textView.insertText(String(character), replacementRange: editor.textView.selectedRange())
            await pause(0.08)
            tops.append(editor.scrollView.contentView.bounds.origin.y.rounded())
        }
        check("typing at a long note's end keeps the page still", Set(tops).count == 1, "\(tops)")
        let caret =
            editor.textView.layoutManager.map { layout in
                layout.boundingRect(forGlyphRange: layout.glyphRange(forCharacterRange: NSRange(location: end, length: 1), actualCharacterRange: nil), in: editor.textView.textContainer!)
            } ?? .zero
        check("with the caret on screen", editor.textView.visibleRect.intersects(caret), "\(caret) in \(editor.textView.visibleRect)")
        check("and prose isn't offered the file's words", editor.completion == nil, "\(editor.completion.map { $0.shown.count } ?? 0) offered")
        editor.saveDocument(nil)
        app.openNote(rich)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Rich.md" }
        if editor.active?.showsPreview == false { editor.toggleMarkdownPreview() }

        // A link to a note not written yet writes it.
        editor.followNoteLink("Nowhere", anchor: nil, markdown: false, from: .reader)
        check("following a link opens its note", await eventually(3) { editor.active?.url?.lastPathComponent == "Nowhere.md" })
        check("a note not written yet is written", FileManager.default.fileExists(atPath: root.appendingPathComponent("Nowhere.md").path))
        check("and read, as the link was", editor.active?.showsPreview == true)
    }
}
#endif
