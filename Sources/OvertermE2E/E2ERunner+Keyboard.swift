#if E2E
import AppKit

/// P14 (Overcraft-hq/issue-tracker#24): the chrome's text over the
/// contrast floor, the keyboard between columns by command, and the
/// sidebar's panels walked with it — asked of the views, the keys handed to
/// the views themselves, never the system's input.
extension E2ERunner {
    package func keyboardScenario() async {
        // The floor, on the theme this run has.
        if let theme = app.theme {
            func rgb(_ color: NSColor) -> (ChromeContrast.RGB, Double) {
                let c = color.usingColorSpace(.sRGB) ?? color
                return (ChromeContrast.RGB(Double(c.redComponent), Double(c.greenComponent), Double(c.blueComponent)), Double(c.alphaComponent))
            }
            let (ground, _) = rgb(theme.winNS)
            let (second, alpha) = rgb(theme.text2NS)
            check("the secondary text reads on the window (4.5:1)", ChromeContrast.ratio(second.over(ground, alpha: alpha), ground) >= 4.5)
        }

        // A checkout with a folder, a file and a commit.
        let repo = scratch.appendingPathComponent("keyboard-repo")
        try? FileManager.default.removeItem(at: repo)
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "print(1)\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? "# keys\n".write(to: repo.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "First keys"], in: repo)
        app.newTab(in: repo)
        guard let terminal = app.store.selected?.terminal else { return check("a tab in the checkout", false) }
        _ = await eventually(8) { self.app.tree.root?.standardizedFileURL.path == repo.standardizedFileURL.path }
        if app.sidebarItem?.isCollapsed == true { app.toggleFileTree(nil) }
        app.sidebarPanel.panel = .files
        app.focusSelectedTerminal()

        // Showing the sidebar's panels, or their content changing, never takes the keyboard.
        app.sidebarPanel.panel = .git
        await pause(0.3)
        app.sidebarPanel.panel = .files
        app.tree.reload()
        await pause(0.3)
        check("the sidebar changing leaves the keyboard in the terminal", app.window?.firstResponder === terminal)

        // The columns: the sidebar by its command, then back.
        check("Focus the Sidebar gives it the keyboard", app.focusColumn(.sidebar) && app.focusedColumn == .sidebar)
        guard let keys = app.window?.firstResponder as? NSView else { return check("the sidebar has a key view", false) }
        func press(_ code: UInt16, _ characters: String) {
            guard
                let event = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                    characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
            else { return }
            (app.window?.firstResponder as? NSView)?.keyDown(with: event)
        }
        press(125, "")
        check("↓ picks the first row", app.tree.selectedRow?.entry.name == "src", app.tree.selectedRow?.entry.name ?? "none")
        press(124, "")
        check("→ opens the folder", await eventually(3) { self.app.tree.rows.map(\.entry.name) == ["src", "main.swift", "README.md"] })
        press(38, "j")
        check("j moves down into it", app.tree.selectedRow?.entry.name == "main.swift")
        // m: the row's menu, the right click's own list (rule 16).
        var fileMenu: [String]?
        app.sidebarMenuRecorder = {
            fileMenu = $0
            return true
        }
        press(46, "m")
        app.sidebarMenuRecorder = nil
        let fileTitles = fileMenu ?? []
        check(
            "m opens a file's menu — its right click's",
            fileTitles.first == "New File…" && fileTitles.contains("Open in Editor") && fileTitles.contains(OpenWith.submenuTitle)
                && fileTitles.last == "Move to Trash…", "\(fileTitles)")
        press(36, "\r")
        check(
            "↩ opens the file in the editor",
            await eventually(5) { self.app.editor?.active?.url?.lastPathComponent == "main.swift" }, app.editor?.active?.url?.path ?? "none")

        // Esc gives it back to the terminal.
        check("the sidebar's key view is the one asked", app.focusColumn(.sidebar) && app.window?.firstResponder === keys)
        press(53, "\u{1b}")
        check("Esc gives the keyboard back to the terminal", app.window?.firstResponder === app.store.selected?.terminal)

        // Files' own keys (EDIT-U1), asked of the window as the key view asks.
        await fileTreeKeyChecks(repo: repo, terminal: terminal, keys: keys)

        // Overgit the same way: a commit stood on and opened.
        app.sidebarPanel.panel = .git
        if !app.overgit.isExpanded(.commits) { app.overgit.toggle(.commits) }
        _ = await eventually(8) { !self.app.overgit.commits.isEmpty }
        app.focusColumn(.sidebar)
        app.overgit.keyFocus = .section(.commits)
        press(125, "")
        check("↓ from Commits stands on the commit", app.overgit.keyCommit?.subject == "First keys", "\(String(describing: app.overgit.keyFocus))")
        press(36, "\r")
        check("↩ opens it in the right-hand pane", await eventually(3) { self.app.rightPane.mode == .commit })
        press(53, "\u{1b}")

        // Changes by keyboard (GIT-U1): its files stood on, Space stages, m's menu, ↩ the diff, c the message.
        try? "print(2)\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? "new\n".write(to: repo.appendingPathComponent("notes.txt"), atomically: true, encoding: .utf8)
        await app.diff.refresh()
        _ = await eventually(5) { self.app.diff.files.count == 2 }
        if !app.overgit.isExpanded(.changes) { app.overgit.toggle(.changes) }
        app.focusColumn(.sidebar)
        app.overgit.keyFocus = .section(.changes)
        let rows = app.overgitChangeItems
        press(125, "")
        check("↓ from Changes stands on its first file", rows.first.map { app.overgit.keyFocus == $0 } == true, "\(rows) \(String(describing: app.overgit.keyFocus))")
        guard case .change(let first, staged: false) = rows.first else { return check("an unstaged first row", false) }
        _ = await eventually(3) { self.app.overgit.keyAnchor?.window != nil }
        var menu: [String]?
        app.sidebarMenuRecorder = {
            menu = $0
            return true
        }
        press(46, "m")
        app.sidebarMenuRecorder = nil
        check("m opens the row's menu — its right click's", menu == ["Stage", "Open Diff", "—", "Discard Changes…"], "\(menu ?? [])")
        press(36, "\r")
        check("↩ opens its diff in the right-hand pane", await eventually(3) { self.app.rightPane.mode == .changes })
        app.focusColumn(.sidebar)
        press(49, " ")
        check(
            "Space stages it, and the keyboard goes on to the next file",
            await eventually(5) { self.app.diff.files.first { $0.path == first }?.isStaged == true } && app.overgit.keyFocus == rows.dropFirst().first,
            "\(String(describing: app.overgit.keyFocus))")
        press(8, "c")
        check(
            "c puts the keyboard in the commit message",
            await eventually(3) { self.app.window?.firstResponder is NSText && self.app.focusedColumn == .sidebar },
            String(describing: app.window?.firstResponder))

        // A click on a row puts the keyboard there; content changing never does.
        app.focusSelectedTerminal()
        await app.diff.refresh()
        await pause(0.3)
        check("Changes redrawn leaves the keyboard in the terminal", app.window?.firstResponder === terminal)
        if let sha = app.overgit.commits.first?.sha { app.overgit.clicked(.commit(sha)) }
        check("a clicked row takes the keyboard to the sidebar", app.focusedColumn == .sidebar && app.overgit.keyCommit != nil)
        // Overgit's worktrees (A11Y-U2): a row stood on, ← back to the title.
        if !app.overgit.isExpanded(.worktrees) { app.overgit.toggle(.worktrees) }
        _ = await eventually(5) { !self.app.worktrees.worktrees.isEmpty }
        app.focusColumn(.sidebar)
        app.overgit.keyFocus = .section(.worktrees)
        press(125, "")
        check(
            "↓ from Worktrees stands on its first worktree", app.overgit.keyFocus == app.overgitWorktreeItems.first && !app.overgitWorktreeItems.isEmpty,
            "\(String(describing: app.overgit.keyFocus)) \(app.overgitWorktreeItems)")
        press(123, "")
        check("← goes back to its title, the section closed", app.overgit.keyFocus == .section(.worktrees) && !app.overgit.isExpanded(.worktrees))

        // Snippets (A11Y-U2): walked, ↩ types one in without running it.
        let snippetOne = Snippet(name: "e2e keys one", command: "echo keys-one-typed")
        let snippetTwo = Snippet(name: "e2e keys two", command: "echo keys-two-typed")
        app.snippets.upsert(snippetOne)
        app.snippets.upsert(snippetTwo)
        app.sidebarPanel.panel = .snippets
        app.sidebarPanel.snippetKey = nil
        app.focusColumn(.sidebar)
        let order = app.snippets.snippets.map(\.id)
        press(38, "j")
        check("j stands on the first snippet", app.sidebarPanel.snippetKey == order.first, "\(String(describing: app.sidebarPanel.snippetKey))")
        press(125, "")
        check("↓ the next", order.count > 1 && app.sidebarPanel.snippetKey == order[1])
        press(40, "k")
        check("k back", app.sidebarPanel.snippetKey == order.first)
        var snippetMenu: [String]?
        app.sidebarMenuRecorder = {
            snippetMenu = $0
            return true
        }
        press(46, "m")
        app.sidebarMenuRecorder = nil
        // The tab is in a repository: a snippet of yours can go into it (EDIT-N6).
        check(
            "m opens a snippet's menu — its right click's",
            snippetMenu == ["Run", "Insert", "—", "Edit…", "Save to This Repository…", "Move to This Repository…", "Delete…"], "\(snippetMenu ?? [])")
        app.sidebarPanel.snippetKey = snippetOne.id
        press(36, "\r")
        check(
            "↩ types it into the terminal, not run",
            await eventually(5) { (terminal.visibleText ?? "").contains("echo keys-one-typed") }
                && !(terminal.visibleText ?? "").contains("\nkeys-one-typed"),
            String((terminal.visibleText ?? "").suffix(80)).debugDescription)
        terminal.pressControlC()
        app.snippets.delete(snippetOne)
        app.snippets.delete(snippetTwo)
        app.sidebarPanel.panel = .files

        app.focusSelectedTerminal()
        _ = try? await git(["reset", "-q", "--hard"], in: repo)
        try? FileManager.default.removeItem(at: repo.appendingPathComponent("notes.txt"))

        // The Inbox: reached by its command, J and K its own.
        if app.inboxItem?.isCollapsed == true { app.toggleInbox(nil) }
        app.focusSelectedTerminal()
        check("Focus the Inbox gives it the keyboard", app.focusColumn(.inbox) && app.focusedColumn == .inbox)
        check(
            "its own host, which reads J and K",
            app.window?.firstResponder.map { String(describing: type(of: $0)).contains("InboxHostingView") } == true,
            String(describing: app.window?.firstResponder))

        // F6 and ⇧F6 walk the open columns, wrapping.
        app.focusSelectedTerminal()
        let open = app.openColumns
        app.focusColumn(by: 1)
        let after = open[(open.firstIndex(of: .terminal)! + 1) % open.count]
        check("F6: the next open column", app.focusedColumn == after, "\(open) → \(app.focusedColumn)")
        app.focusColumn(by: -1)
        check("⇧F6: back", app.focusedColumn == .terminal)
        app.toggleInbox(nil)

        // A closed column is a beep, and stays closed.
        app.editorItem?.isCollapsed = true
        check("a closed column isn't opened for it", !app.focusColumn(.editor) && app.editorItem?.isCollapsed == true)
        app.focusSelectedTerminal()

        // CON-G6: Pin / Unpin Tab is a command — a key bound to it in
        // keybindings.json lands on its menu item, and the item pins.
        if let pin = KeyCommands.byID["tabs.pin"], let key = KeyCombo("ctrl+alt+cmd+9"), let tab = app.store.selected {
            check("Pin / Unpin Tab has no key by default", Keybindings.shared.key(for: pin) == nil)
            Keybindings.shared.set(pin, to: key)
            Keybindings.shared.apply(to: NSApp.mainMenu)
            let item = menuItem("File", "Pin / Unpin Tab")
            check("its item carries the command's id", item?.identifier?.rawValue == "tabs.pin")
            check("a key bound to it is on its item", item.map { ($0.keyEquivalent, $0.keyEquivalentModifierMask) == key.menuKey } == true, item?.keyEquivalent ?? "none")
            let was = tab.isPinned
            if let item { perform(item) }
            check("the item pins the tab", tab.isPinned != was)
            if let item { perform(item) }
            Keybindings.shared.reset(pin)
            Keybindings.shared.apply(to: NSApp.mainMenu)
            check("reset, the item has no key again", menuItem("File", "Pin / Unpin Tab")?.keyEquivalent == "")
        } else {
            check("Pin / Unpin Tab is a command", false)
        }
    }
}
#endif
