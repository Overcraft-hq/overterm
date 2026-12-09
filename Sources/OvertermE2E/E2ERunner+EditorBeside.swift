#if E2E
import AppKit
import GhosttyKit
import SwiftUI

/// Issue #31's third patch, the editor beside an agent: Undo/Redo/Cut by
/// the Edit menu's actions (EDIT-U3), a file rewritten on disk while the
/// window stays as it is (EDIT-G3), the tree's git marks and Changed only
/// (EDIT-G6), the tree following the editor (EDIT-U2), Go to File (EDIT-G1)
/// and ⌘L from the editor (EDIT-N1) — every step through the app's own
/// methods and the menu's actions, never a synthetic key.
extension E2ERunner {
    package func editorBesideScenario() async {
        let repo = scratch.appendingPathComponent("editor-beside")
        try? FileManager.default.removeItem(at: repo)
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("Sources/App"), withIntermediateDirectories: true)
        let main = repo.appendingPathComponent("Sources/App/main.swift")
        try? "let one = 1\nlet two = 2\nlet three = 3\nprint(one + two + three)\n".write(to: main, atomically: true, encoding: .utf8)
        try? "# beside\n".write(to: repo.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "First"], in: repo)
        app.newTab(in: repo)
        _ = await eventually(8) { self.app.tree.root?.standardizedFileURL.path == repo.standardizedFileURL.path }
        _ = await eventually(8) { self.app.diff.root?.standardizedFileURL.path == repo.standardizedFileURL.path }
        if app.sidebarItem?.isCollapsed == true { app.toggleFileTree(nil) }
        app.sidebarPanel.panel = .files

        // EDIT-U2: the tree follows the file the editor shows.
        app.openInEditor(main)
        guard let editor = app.editor else { return check("the editor exists", false) }
        check("the file opens in the editor", await eventually(3) { editor.active?.url == main })
        check(
            "the tree opens the file's folders and picks its row",
            await eventually(3) { self.app.tree.selectedRow?.entry.name == "main.swift" },
            "\(app.tree.rows.map(\.entry.name)) selected \(app.tree.selection?.path ?? "none")")
        app.tree.collapseAll()
        app.tree.selection = nil
        app.revealInFiles(main)
        check("Reveal in Files opens them again", app.tree.selectedRow?.entry.name == "main.swift")
        app.sidebarPanel.panel = .git
        app.tree.collapseAll()
        let readme = repo.appendingPathComponent("README.md")
        app.openInEditor(readme)
        _ = await eventually(3) { editor.active?.url == readme }
        check("while Files isn't showing, the tree is left alone", app.tree.rows.map(\.entry.name) == ["Sources", "README.md"])
        app.sidebarPanel.panel = .files
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }

        // EDIT-U3: Undo, Redo and Cut, as the Edit menu sends them.
        let textView = editor.textView!
        editor.focus()
        let before = textView.string
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        textView.insertText("// added\n", replacementRange: textView.selectedRange())
        editor.textView.breakUndoCoalescing()
        // The typing's undo group closes at the end of the run loop's turn.
        await pause(0.1)
        let menu = NSApp.mainMenu?.items.first { $0.submenu?.title == "Edit" }?.submenu
        func item(_ id: String) -> NSMenuItem? { menu?.items.first { $0.identifier?.rawValue == id } }
        check("the Edit menu has Undo, Redo and Cut", item("edit.undo") != nil && item("edit.redo") != nil && item("edit.cut") != nil)
        // What the menu does for a key window: its item's action, no target,
        // down the window's responder chain from its first responder. The
        // run's app is in the background — no key window — so NSApp's own
        // nil-target search would find nobody; this is the same chain.
        func press(_ id: String) -> Bool {
            guard let item = item(id), let action = item.action, let first = window.firstResponder else { return false }
            var responder: NSResponder? = first
            while let current = responder, !current.responds(to: action) { responder = current.nextResponder }
            guard let answering = responder else { return false }
            if let validating = answering as? NSUserInterfaceValidations, !validating.validateUserInterfaceItem(item) { return false }
            return answering.tryToPerform(action, with: item)
        }
        check("the editor's text has the keyboard", window.firstResponder === textView, String(describing: window.firstResponder))
        check("the edit is undoable", textView.undoManager?.canUndo == true && textView.undoManager === editor.active?.undo)
        check("Undo reaches the editor's text and is enabled there", press("edit.undo"))
        check("Undo takes the edit back", textView.string == before, textView.string.prefix(40).debugDescription)
        await pause(0.1)
        check("Redo reaches it too", press("edit.redo"))
        check("Redo puts it back", textView.string.hasPrefix("// added\n"), textView.string.prefix(40).debugDescription)
        textView.setSelectedRange(NSRange(location: 0, length: 9))
        check("Cut reaches it", press("edit.cut"))
        check(
            "Cut takes the selection to the clipboard", textView.string == before && NSPasteboard.general.string(forType: .string) == "// added\n",
            textView.string.prefix(40).debugDescription)
        editor.saveDocument(nil)

        // EDIT-G3: an agent rewrites the file; nobody makes the window key.
        try? "let one = 10\nlet two = 2\nlet three = 3\nprint(one + two + three)\n".write(to: main, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: main.path)
        check(
            "a file an agent rewrites reloads from the checkout's watcher", await eventually(5) { textView.string.hasPrefix("let one = 10\n") },
            textView.string.prefix(20).debugDescription)
        // With edits of yours: the bar, not a reload.
        textView.setSelectedRange(NSRange(location: (textView.string as NSString).length, length: 0))
        textView.insertText("// mine\n", replacementRange: textView.selectedRange())
        try? "let one = 100\nlet two = 2\nlet three = 3\nprint(one + two + three)\n".write(to: main, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(10)], ofItemAtPath: main.path)
        check("with edits of yours, the bar asks instead", await eventually(5) { editor.diskBar.isHidden == false })
        check("…and your edits stay", textView.string.hasSuffix("// mine\n") && textView.string.hasPrefix("let one = 10\n"))
        check("the bar names the file", editor.diskBar.message == EditorDiskBar.message("main.swift"), editor.diskBar.message)
        editor.diskBar.onKeep?()
        check("Keep Mine puts the bar away and keeps your text", editor.diskBar.isHidden && textView.string.hasSuffix("// mine\n"))
        try? "let one = 1000\nlet two = 2\nlet three = 3\nprint(one + two + three)\n".write(to: main, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(15)], ofItemAtPath: main.path)
        check("a later rewrite asks again", await eventually(5) { editor.diskBar.isHidden == false })
        // Compare: the disk's against yours, a diff in a tab of its own; the file and its bar left as they are.
        let compare = editor.diskBar.button(accessibility: "editor.diskBar.compare")
        check(
            "the bar offers Compare, Reload and Keep Mine",
            compare != nil
                && editor.diskBar.button(accessibility: "editor.diskBar.reload") != nil
                && editor.diskBar.button(accessibility: "editor.diskBar.keep") != nil)
        compare?.performClick(nil)
        let comparison = await eventually(3) { editor.active?.name == "main.swift (disk vs yours).diff" }
        let compared = editor.active.map { $0.storage.string } ?? ""
        check(
            "Compare opens the disk's version against yours as a diff",
            comparison && editor.active?.isReadOnly == true && compared.contains("-let one = 1000\n") && compared.contains("+let one = 10\n")
                && compared.contains("+// mine\n"), compared.debugDescription)
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
        check(
            "…leaving your edits and the bar", textView.string.hasSuffix("// mine\n") && editor.document.isDirty && !editor.diskBar.isHidden)
        editor.diskBar.onReload?()
        check(
            "Reload takes the disk's version", textView.string.hasPrefix("let one = 1000\n") && !editor.document.isDirty && editor.diskBar.isHidden,
            textView.string.prefix(20).debugDescription)

        // EDIT-G6: the tree's marks, from the changes pane's own read.
        try? "new\n".write(to: repo.appendingPathComponent("Sources/App/New.swift"), atomically: true, encoding: .utf8)
        let marked = await eventually(8) {
            let marks = self.app.tree.marks
            return marks.mark(for: main, isDirectory: false) == .modified
                && marks.mark(for: repo.appendingPathComponent("Sources/App/New.swift"), isDirectory: false) == .untracked
                && marks.mark(for: repo.appendingPathComponent("Sources"), isDirectory: true) == .modified
        }
        check("the tree marks a modified and an untracked file, and dots their folder", marked, "\(app.tree.marks.files)")
        check(
            "an unchanged file is left plain", app.tree.marks.mark(for: readme, isDirectory: false) == nil)
        app.tree.collapseAll()
        app.tree.changedOnly = true
        check(
            "Changed only lists the changed files under their folders, open",
            app.tree.visibleRows.map(\.entry.name) == ["Sources", "App", "main.swift", "New.swift"],
            "\(app.tree.visibleRows.map(\.entry.name))")
        app.tree.changedOnly = false

        // EDIT-G1: Go to File, by name and name:line.
        editor.perform("editor.goToFile")
        check("⌘P opens Go to File", editor.picker?.identifier?.rawValue == "goToFile")
        if let picker = editor.picker {
            picker.setQuery("readme")
            check(
                "its list is the checkout's files",
                await eventually(5) {
                    picker.setQuery("readme")
                    return picker.itemTitles.first == "README.md"
                }, "\(picker.itemTitles)")
            picker.setQuery("main.swift:3")
            check("name:line ranks by the name", picker.itemTitles.first == "main.swift", "\(picker.itemTitles)")
            picker.chooseSelected()
            check(
                "and opens the file at the line", await eventually(3) { editor.active?.url == main && editor.selectedLine == 3 },
                "\(editor.active?.url?.lastPathComponent ?? "none") line \(editor.selectedLine)")
        }
        editor.textView.window?.makeFirstResponder(nil)
        app.goToFile()
        check("⌘K's Go to File opens the same picker", editor.picker?.identifier?.rawValue == "goToFile")
        editor.picker?.dismiss()

        // EDIT-N1: ⌘L with the editor's keyboard and a selection.
        editor.focus()
        let lines = textView.string as NSString
        let second = lines.lineRange(for: NSRange(location: lines.range(of: "let two").location, length: 0))
        let third = lines.lineRange(for: NSRange(location: lines.range(of: "let three").location, length: 0))
        textView.setSelectedRange(NSRange(location: second.location, length: NSMaxRange(third) - second.location - 1))
        app.askAboutSelection(nil)
        let shown = await eventually(3) { self.window.attachedSheet != nil && self.app.askAgent.isOpen }
        let asked = app.askAgent.selection
        check(
            "⌘L in the editor hands on the file's path, its lines and the text",
            shown && asked.hasPrefix("Sources/App/main.swift, lines 2–3:")
                && asked.contains("let two = 2\nlet three = 3"), asked.debugDescription)
        check("the chip names the place", app.askAgent.subject == "Sources/App/main.swift:2–3", app.askAgent.subject ?? "none")
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(5) { self.window.attachedSheet == nil }

        // A problem's hover: Ask an Agent hands on its line and the problem.
        let problemAt = (textView.string as NSString).range(of: "+ three").location
        editor.active?.serverDiagnostics = [
            EditorDiagnostic(range: NSRange(location: problemAt, length: 0), severity: .error, message: "an e2e problem", source: "e2e")
        ]
        editor.showHover(at: problemAt, fromKeyboard: true, inKeyWindowOnly: false)
        let askButton = await eventually(3) { editor.hover?.contentViewController?.view.button(accessibility: "editor.hover.ask") != nil }
        check("a problem's hover offers Ask an Agent", askButton)
        editor.hover?.contentViewController?.view.button(accessibility: "editor.hover.ask")?.performClick(nil)
        _ = await eventually(3) { self.window.attachedSheet != nil && self.app.askAgent.isOpen }
        check(
            "…which hands on the problem's line and the problem",
            app.askAgent.isOpen && app.askAgent.selection.hasPrefix("Sources/App/main.swift, line 4:")
                && app.askAgent.selection.contains("print(one + two + three)")
                && app.askAgent.selection.contains("Problem marked there (error, e2e): an e2e problem"), app.askAgent.selection.debugDescription)
        check("the hover is put away", editor.hover == nil)
        editor.active?.serverDiagnostics = []
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(5) { self.window.attachedSheet == nil }

        // A .tfvars' values through Secrets first.
        let vars = repo.appendingPathComponent("prod.tfvars")
        try? "db_password = \"hunter2-very-secret\"\n".write(to: vars, atomically: true, encoding: .utf8)
        app.openInEditor(vars)
        _ = await eventually(3) { editor.active?.url == vars }
        editor.focus()
        textView.setSelectedRange(NSRange(location: 0, length: (textView.string as NSString).length))
        app.askAboutSelection(nil)
        _ = await eventually(3) { self.window.attachedSheet != nil && self.app.askAgent.isOpen }
        check(
            "a .tfvars' secret never reaches the sheet",
            app.askAgent.isOpen && !app.askAgent.selection.contains("hunter2-very-secret")
                && app.askAgent.selection.contains("db_password"), app.askAgent.selection.debugDescription)
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(5) { self.window.attachedSheet == nil }

        // No selection in the editor: ⌘L says so (AGT-U8), no Ask Agent sheet.
        editor.focus()
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        var said: String?
        app.askAgentHintRecorder = { said = $0 }
        app.askAboutSelection(nil)
        app.askAgentHintRecorder = nil
        await pause(0.3)
        check("with nothing selected, ⌘L opens no Ask Agent sheet", window.attachedSheet == nil && !app.askAgent.isOpen)
        check("and says to select something", said == "Select some text first", said ?? "nothing said")
        editor.saveDocument(nil)

        await editorTabMenuChecks(editor, main: main, readme: readme)
        await editorPaletteChecks(editor, main: main)
        await editorRecentFilesChecks(editor, repo: repo)
        await editorProblemsChecks(editor, main: main)
        await editorOpenFilesProblemsChecks(editor, main: main, repo: repo)
        await editorUnshownChecks(editor, repo: repo)
        await editorEncodingChecks(editor, repo: repo)
        await editorSavingChecks(editor, repo: repo)
        await editorOtherCheckoutChecks(editor, repo: repo)
        await editorStickyChecks(editor, repo: repo)
        await editorFoldingChecks(editor, repo: repo)
    }

    /// EDIT-G13: a file of another checkout than the selected tab's says
    /// whose it is on its tab and in the path bar; one of the tab's own
    /// says nothing.
    private func editorOtherCheckoutChecks(_ editor: EditorViewController, repo: URL) async {
        let other = scratch.appendingPathComponent("editor-other-checkout")
        try? FileManager.default.removeItem(at: other)
        try? FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: other)
        let file = other.appendingPathComponent("main.swift")
        try? "let other = 1\n".write(to: file, atomically: true, encoding: .utf8)
        app.openInEditor(file)
        _ = await eventually(3) { editor.active?.url == file }
        let marks = editor.header.items.filter { $0.name == "main.swift" }.map(\.elsewhere)
        check(
            "another checkout's file names it on its tab and in the path bar; the tab's own says nothing",
            marks.count == 2 && marks.contains("editor-other-checkout") && marks.contains(nil)
                && editor.breadcrumb.elsewhereShown == "editor-other-checkout",
            "\(marks) \(editor.breadcrumb.elsewhereShown ?? "none")")
        let main = repo.appendingPathComponent("Sources/App/main.swift")
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
        check("the path bar says nothing for the tab's own file", editor.breadcrumb.elsewhereShown == nil)
        if let index = editor.buffers.firstIndex(where: { $0.url == file }) { editor.closeBuffer(at: index) }
        try? FileManager.default.removeItem(at: other)
    }

    /// EDIT-G8: File ▸ Save All writes every edited file, from the
    /// terminal's focus too; Save As… writes the file showing under a new
    /// name and its tab follows it. The panel's answer is the scenario's.
    private func editorSavingChecks(_ editor: EditorViewController, repo: URL) async {
        let menu = NSApp.mainMenu?.items.first { $0.submenu?.title == "File" }?.submenu
        check(
            "the File menu has Save As… and Save All",
            menu?.items.contains { $0.identifier?.rawValue == "file.saveAs" } == true
                && menu?.items.contains { $0.identifier?.rawValue == "file.saveAll" } == true)
        let first = repo.appendingPathComponent("first.txt")
        let second = repo.appendingPathComponent("second.txt")
        try? "one\n".write(to: first, atomically: true, encoding: .utf8)
        try? "two\n".write(to: second, atomically: true, encoding: .utf8)
        for url in [first, second] {
            app.openInEditor(url)
            _ = await eventually(3) { editor.active?.url == url }
            editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
            editor.textView.insertText("edited ", replacementRange: editor.textView.selectedRange())
        }
        check("both files have edits", editor.editedFiles.count == 2, "\(editor.editedFiles.map(\.name))")
        app.store.selected?.terminal.window?.makeFirstResponder(app.store.selected?.terminal)
        app.saveAllEditorFiles(nil)
        check(
            "Save All writes both, from the terminal's focus",
            await eventually(3) {
                (try? String(contentsOf: first, encoding: .utf8)) == "edited one\n"
                    && (try? String(contentsOf: second, encoding: .utf8)) == "edited two\n"
            } && editor.editedFiles.isEmpty)

        let renamed = repo.appendingPathComponent("renamed.swift")
        let picker = EditorViewController.saveAsPicker
        EditorViewController.saveAsPicker = { _ in renamed }
        app.saveEditorFileAs(nil)
        EditorViewController.saveAsPicker = picker
        check(
            "Save As… writes the file under its new name and the tab follows it, coloured as Swift",
            editor.active?.url?.standardizedFileURL == renamed.standardizedFileURL
                && (try? String(contentsOf: renamed, encoding: .utf8)) == "edited two\n" && editor.active?.language?.name == "Swift",
            "\(editor.active?.url?.lastPathComponent ?? "none") \(editor.active?.language?.name ?? "plain")")
        for url in [first, second, renamed] {
            if let index = editor.buffers.firstIndex(where: { $0.url?.standardizedFileURL == url.standardizedFileURL }) {
                editor.closeBuffer(at: index)
            }
            try? FileManager.default.removeItem(at: url)
        }
    }

    /// EDIT-G9: the status bar says LF or CRLF; UTF-16 with its mark opens
    /// and is saved back so; a file that isn't UTF-8 opens as Latin-1, read
    /// only, and the bar says so.
    private func editorEncodingChecks(_ editor: EditorViewController, repo: URL) async {
        let windows = repo.appendingPathComponent("windows.txt")
        try? (Data([0xFF, 0xFE]) + ("one\r\ntwo\r\n".data(using: .utf16LittleEndian) ?? Data())).write(to: windows)
        app.openInEditor(windows)
        _ = await eventually(3) { editor.active?.url == windows }
        check(
            "a UTF-16 file with its mark opens, and the bar says CRLF and UTF-16 LE",
            editor.document.unavailable == nil && editor.statusBar.endingShown == "CRLF" && editor.statusBar.encodingShown == "UTF-16 LE"
                && editor.textView.isEditable,
            "\(editor.document.unavailable ?? "shown") \(editor.statusBar.endingShown ?? "-") \(editor.statusBar.encodingShown ?? "-")")
        let latin = repo.appendingPathComponent("latin.txt")
        let bytes = Data([0x63, 0x61, 0x66, 0xE9, 0x0A])
        try? bytes.write(to: latin)
        app.openInEditor(latin)
        _ = await eventually(3) { editor.active?.url == latin }
        check(
            "a file that isn't UTF-8 opens as Latin-1, read only, said in the bar",
            editor.textView.string == "café\n" && !editor.textView.isEditable && editor.statusBar.endingShown == "LF"
                && editor.statusBar.encodingShown?.hasPrefix("Latin-1") == true,
            "\(editor.textView.string.debugDescription) editable \(editor.textView.isEditable) \(editor.statusBar.encodingShown ?? "-")")
        editor.saveDocument(nil)
        check("saving it leaves its bytes alone", (try? Data(contentsOf: latin)) == bytes)
        for url in [windows, latin] {
            if let index = editor.buffers.firstIndex(where: { $0.url == url }) { editor.closeBuffer(at: index) }
            try? FileManager.default.removeItem(at: url)
        }
    }

    /// EDIT-U7: a file tab's right-click menu — its closes through the
    /// tab's own unsaved-changes question, its path, Finder.
    private func editorTabMenuChecks(_ editor: EditorViewController, main: URL, readme: URL) async {
        app.openInEditor(readme)
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
        func tabs(in view: NSView) -> [NSView] {
            (view.identifier?.rawValue == "editorTab" ? [view] : []) + view.subviews.flatMap { tabs(in: $0) }
        }
        let shown = tabs(in: editor.view)
        let rightClick = NSEvent.mouseEvent(
            with: .rightMouseDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
        let menu = shown.indices.contains(editor.activeIndex) ? rightClick.flatMap { shown[editor.activeIndex].menu(for: $0) } : nil
        check(
            "a file tab's right-click is its menu",
            shown.count == editor.buffers.count
                && menu?.items.map(\.title) == [
                    "Close", "Close Others", "Close to the Right", "Close Saved", "", "Copy Path", "Copy Relative Path", "", "Reveal in Finder", "Open With",
                ], "\(shown.count) tabs, \(menu?.items.map(\.title) ?? [])")
        func choose(_ title: String, in menu: NSMenu?) {
            guard let item = menu?.items.first(where: { $0.title == title }), let action = item.action else { return }
            _ = (item.target as? NSObject)?.perform(action, with: item)
        }
        choose("Copy Relative Path", in: menu)
        let board = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD)
        check(
            "Copy Relative Path is the file's path in the checkout", board?.string(forType: .string) == "Sources/App/main.swift",
            board?.string(forType: .string) ?? "nothing")
        var revealed: [URL] = []
        let reveal = EditorViewController.revealInFinder
        EditorViewController.revealInFinder = { revealed.append($0) }
        choose("Reveal in Finder", in: menu)
        EditorViewController.revealInFinder = reveal
        check("Reveal in Finder shows the file", revealed == [main], "\(revealed)")

        // Close Others from another tab: the file with edits is asked about, and Cancel stops there.
        let textView = editor.textView!
        textView.setSelectedRange(NSRange(location: (textView.string as NSString).length, length: 0))
        textView.insertText("// unsaved\n", replacementRange: textView.selectedRange())
        guard let readmeIndex = editor.buffers.firstIndex(where: { $0.url == readme }) else { return check("README.md has a tab", false) }
        choose("Close Others", in: editor.tabMenu(at: readmeIndex))
        let asked = await eventually(3) { self.window.attachedSheet != nil }
        check(
            "Close Others asks about the file with edits, as its tab's close does",
            asked && sheetTexts().contains("Save changes to “main.swift”?"), sheetTexts().joined(separator: " | "))
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        check(
            "Cancel keeps it, its edits and the tabs not closed yet",
            editor.buffers.contains { $0.url == main } && editor.buffers.contains { $0.url == readme } && editor.document.isDirty,
            "\(editor.buffers.map(\.name))")
        if let buffer = editor.active, buffer.url == main { editor.reloadFromDisk(buffer) }
    }

    /// EDIT-U13: a file the editor can't show says why, with Open in its
    /// app and Reveal in Finder under it. Nothing is launched: an isolated
    /// run's apps are stand-ins that only record. Not an image: those are
    /// previewed (EDIT-N4).
    private func editorUnshownChecks(_ editor: EditorViewController, repo: URL) async {
        guard let apps = app.opener.apps as? IsolatedApps else { return check("an isolated run has stand-in apps", false) }
        let (installed, defaultID) = (apps.installed, apps.defaultBundleID)
        defer { (apps.installed, apps.defaultBundleID) = (installed, defaultID) }
        let viewer = ExternalApp(bundleID: "e2e.overterm.viewer", name: "Viewer", url: scratch.appendingPathComponent("Viewer.app"))
        apps.installed = installed + [viewer]
        apps.defaultBundleID = viewer.bundleID
        let image = repo.appendingPathComponent("logo.bin")
        try? Data([0x89, 0x50, 0x4E, 0x47, 0x00, 0x00, 0x01]).write(to: image)
        app.openInEditor(image)
        _ = await eventually(3) { editor.active?.url == image }
        let open = editor.view.button(accessibility: "editor.unshown.open")
        let reveal = editor.view.button(accessibility: "editor.unshown.reveal")
        check(
            "a binary file says so, with Open in its app and Reveal in Finder under it",
            editor.document.unavailable == "Binary file." && editor.unshownView.isHidden == false && open?.title == "Open in Viewer"
                && reveal?.title == "Reveal in Finder", "\(editor.document.unavailable ?? "shown") \(open?.title ?? "no button")")
        let remembered = AppEnvironment.defaults.string(forKey: OpenWith.rememberedKey)
        let before = apps.opened.count
        open?.performClick(nil)
        check(
            "Open in Viewer opens it there",
            await eventually(3) { apps.opened.count == before + 1 } && apps.opened.last == .init(file: image, bundleID: viewer.bundleID),
            "\(apps.opened)")
        check("without changing Open With's pick", AppEnvironment.defaults.string(forKey: OpenWith.rememberedKey) == remembered)
        var revealed: [URL] = []
        let finder = EditorViewController.revealInFinder
        EditorViewController.revealInFinder = { revealed.append($0) }
        reveal?.performClick(nil)
        EditorViewController.revealInFinder = finder
        check("Reveal in Finder shows it", revealed == [image], "\(revealed)")
        if let index = editor.buffers.firstIndex(where: { $0.url == image }) { editor.closeBuffer(at: index) }
        try? FileManager.default.removeItem(at: image)
    }

    /// EDIT-U9: the status bar's counts open the file's problems as a list,
    /// filtered as typed; the one chosen is gone to.
    private func editorProblemsChecks(_ editor: EditorViewController, main: URL) async {
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
        let text = editor.textView.string as NSString
        let first = text.range(of: "two").location
        let last = text.range(of: "print").location
        editor.active?.serverDiagnostics = [
            EditorDiagnostic(range: NSRange(location: last, length: 5), severity: .warning, message: "an e2e warning", source: "e2e"),
            EditorDiagnostic(range: NSRange(location: first, length: 3), severity: .error, message: "an e2e error", source: "e2e"),
        ]
        editor.refreshChrome()
        let counts = Self.find(NSButton.self, in: editor.statusBar) { $0.identifier?.rawValue == "editorProblems" }
        check("the status bar counts the problems", counts?.accessibilityLabel() == "1 errors, 1 warnings", counts?.accessibilityLabel() ?? "no button")
        counts?.performClick(nil)
        let picker = editor.picker
        check("pressing them opens the file's problems", picker?.identifier?.rawValue == "problems", picker?.identifier?.rawValue ?? "nothing")
        check("by line, each its message", picker?.itemTitles == ["an e2e error", "an e2e warning"], "\(picker?.itemTitles ?? [])")
        picker?.setQuery("warning")
        check("typing filters them", picker?.itemTitles == ["an e2e warning"], "\(picker?.itemTitles ?? [])")
        picker?.chooseSelected()
        check("the one chosen is gone to", editor.picker == nil && editor.selectedLine == 4, "line \(editor.selectedLine)")
        editor.active?.serverDiagnostics = []
        editor.closeHover()
    }

    /// EDIT-U8: the editor's commands in ⌘K while a file is open, their
    /// keys beside them; chosen, the keyboard goes back to the editor first.
    private func editorPaletteChecks(_ editor: EditorViewController, main: URL) async {
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
        // The caret on the first line: the comment is checked there.
        editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
        app.focusColumn(.terminal)
        app.showPalette(nil)
        app.palette.query = "Toggle Line Comment"
        let id = "a.editor.editor.toggleComment"
        let listed = await eventually(3) { self.app.palette.results.contains { $0.id == id } }
        let row = app.palette.results.first { $0.id == id }
        let key = KeyCommands.byID["editor.toggleComment"].flatMap { Keybindings.shared.key(for: $0)?.display } ?? "none"
        check("⌘K lists the editor's commands while a file is open", listed, "\(app.palette.results.prefix(5).map(\.id))")
        check("each with its key as bound now", row?.subtitle == "Editor  \(key)", row?.subtitle ?? "no row")
        let before = editor.textView.string
        // What the palette does with a chosen row: closed, then the row's own action.
        app.hidePalette()
        row?.perform(true, [:])
        check("choosing one gives the keyboard back to the editor", window.firstResponder === editor.textView, String(describing: window.firstResponder))
        check(
            "and runs the command there", editor.textView.string.hasPrefix("// ") && editor.textView.string != before,
            editor.textView.string.prefix(30).debugDescription)
        if let buffer = editor.active, buffer.url == main { editor.reloadFromDisk(buffer) }
        check(
            "Go to File keeps its own row, never a second", !app.editorPaletteItems().contains { $0.id == "a.editor.editor.goToFile" })
    }
}
extension E2ERunner {
    /// EDIT-N3: Go to File with nothing typed lists the checkout's files
    /// used last, and ⌃` goes to the open file used before this one —
    /// not the tab beside it.
    fileprivate func editorRecentFilesChecks(_ editor: EditorViewController, repo: URL) async {
        let folder = repo.appendingPathComponent("Sources/Recent")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let names = ["first.swift", "second.swift", "third.swift", "fourth.swift"]
        let urls = names.map { folder.appendingPathComponent($0) }
        for url in urls { try? "// \(url.lastPathComponent)\n".write(to: url, atomically: true, encoding: .utf8) }
        for url in urls.prefix(3) {
            app.openInEditor(url)
            _ = await eventually(3) { editor.active?.url == url }
        }
        editor.perform("editor.goToFile")
        let picker = editor.picker
        check("Go to File opens", picker?.identifier?.rawValue == "goToFile")
        let listed = picker?.itemTitles.prefix(2).map { $0 } ?? []
        check(
            "with nothing typed, it lists the files used last first — the one showing left out", listed == ["second.swift", "first.swift"],
            "\(picker?.itemTitles.prefix(5).map { $0 } ?? [])")
        picker?.chooseSelected()
        check("↩ goes back to the file before", await eventually(3) { editor.active?.url == urls[1] }, editor.active?.url?.lastPathComponent ?? "none")
        editor.perform("editor.goToFile")
        check(
            "and the list follows", editor.picker?.itemTitles.prefix(2).map { $0 } == ["third.swift", "first.swift"],
            "\(editor.picker?.itemTitles.prefix(5).map { $0 } ?? [])")
        editor.picker?.dismiss()

        // Four open, in tab order first…fourth; used last: third, first, fourth, second.
        app.openInEditor(urls[3])
        _ = await eventually(3) { editor.active?.url == urls[3] }
        app.openInEditor(urls[0])
        _ = await eventually(3) { editor.active?.url == urls[0] }
        app.openInEditor(urls[2])
        _ = await eventually(3) { editor.active?.url == urls[2] }
        let key = KeyCommands.byID["editor.recentFile"].flatMap { Keybindings.shared.key(for: $0)?.display } ?? "none"
        check("the key is ⌃`", key == KeyCombo("ctrl+`")?.display, key)
        editor.perform("editor.recentFile")
        check(
            "⌃` goes to the file used before, not a tab beside it", editor.active?.url == urls[0],
            editor.active?.url?.lastPathComponent ?? "none")
        editor.perform("editor.recentFile")
        check("pressed again, back", editor.active?.url == urls[2], editor.active?.url?.lastPathComponent ?? "none")
        let store = RecentFilesStore.shared
        check(
            "the list is kept in the run's own support folder",
            store.file.standardizedFileURL.path.hasPrefix(AppEnvironment.supportDirectory.standardizedFileURL.path))
    }
}

extension NSView {
    /// A button under it by its accessibility identifier, depth first.
    fileprivate func button(accessibility id: String) -> NSButton? {
        if let button = self as? NSButton, button.accessibilityIdentifier() == id { return button }
        for view in subviews { if let found = view.button(accessibility: id) { return found } }
        return nil
    }
}
#endif
