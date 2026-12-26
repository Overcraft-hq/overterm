import AppKit

/// The menu bar. Built in code — there is no nib. Items target the first
/// responder (nil action target): the focused terminal handles copy/paste,
/// and tab items fall through to the window controller.
///
/// An item with a shortcut is a KeyCommand: it carries the command's id and
/// starts with its default key; Keybindings then puts on the key the user
/// chose (Settings ▸ Keyboard Shortcuts, keybindings.json).
@MainActor
package enum MainMenu {
    package static func build() -> NSMenu {
        let main = NSMenu()

        let appItem = NSMenuItem()
        let appMenu = NSMenu()
        // The standard panel, with the commit it was built from (AboutPanel).
        command(appMenu, "About Overterm", #selector(AppDelegate.showAbout(_:)), "app.about")
        appMenu.addItem(.separator())
        command(appMenu, "View Latest Changelog", #selector(AppDelegate.showChangelog(_:)), "app.changelog")
        command(appMenu, "Check for Updates…", #selector(AppDelegate.checkForUpdates(_:)), "app.checkForUpdates")
        appMenu.addItem(.separator())
        command(appMenu, "Settings…", #selector(AppDelegate.showSettings(_:)), "app.settings")
        appMenu.addItem(.separator())
        // TERM-N7: ticked while the switch is on (its own validateMenuItem).
        command(appMenu, "Secure Keyboard Entry", #selector(SecureKeyboardEntry.toggleSecureKeyboardEntry(_:)), "app.secureKeyboardEntry")
            .target = SecureKeyboardEntry.shared
        appMenu.addItem(.separator())
        command(appMenu, "Hide Overterm", #selector(NSApplication.hide(_:)), "app.hide")
        command(appMenu, "Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "app.hideOthers")
        appMenu.addItem(.separator())
        command(appMenu, "Quit When Agents Finish", #selector(AppDelegate.quitWhenAgentsFinish(_:)), "app.quitWhenAgentsFinish")
        command(appMenu, "Quit Overterm", #selector(NSApplication.terminate(_:)), "app.quit")
        appItem.submenu = appMenu
        main.addItem(appItem)

        let fileItem = NSMenuItem()
        let fileMenu = NSMenu(title: "File")
        // TERM-G3: another window, a tab in it (AppDelegate's: any window, or none, asks it).
        command(fileMenu, "New Window", #selector(AppDelegate.newWindow(_:)), "window.new")
        command(fileMenu, "New Tab", #selector(TerminalWindowController.newTab(_:)), "tabs.new")
        command(fileMenu, "New Claude Tab", #selector(TerminalWindowController.newClaudeTab(_:)), "tabs.newClaude")
        command(fileMenu, "New Codex Tab", #selector(TerminalWindowController.newCodexTab(_:)), "tabs.newCodex")
        command(fileMenu, "New opencode Tab", #selector(TerminalWindowController.newOpencodeTab(_:)), "tabs.newOpencode")
        command(fileMenu, "New pi Tab", #selector(TerminalWindowController.newPiTab(_:)), "tabs.newPi")
        command(fileMenu, "New Gemini Tab", #selector(TerminalWindowController.newGeminiTab(_:)), "tabs.newGemini")
        command(fileMenu, "New Task…", #selector(TerminalWindowController.newTask(_:)), "tasks.new")
        // A tab in a folder picked in Finder's panel: into a repository without `cd`.
        command(fileMenu, "Open Folder…", #selector(TerminalWindowController.openFolder(_:)), "file.openFolder")
        // A browser page kept nowhere: on the Browser Page while it shows, else the column (browser Stage 3).
        command(fileMenu, "New Private Page", #selector(TerminalWindowController.newPrivateBrowserPage(_:)), "browser.privatePage")
        // An island kept by name, opened again in any checkout (TERM-N2).
        command(fileMenu, "Save Tabs as Layout…", #selector(TerminalWindowController.saveTabsAsLayout(_:)), "layouts.save")
        command(fileMenu, "Open Layout…", #selector(TerminalWindowController.openLayoutPicker(_:)), "layouts.open")
        command(fileMenu, "Remember This Checkout's Working Set", #selector(TerminalWindowController.rememberWorkingSet(_:)), "workingSet.remember")
        command(fileMenu, "Restore This Checkout's Working Set…", #selector(TerminalWindowController.restoreWorkingSet(_:)), "workingSet.restore")
        command(fileMenu, "Clean Up Merged Worktrees…", #selector(TerminalWindowController.cleanUpMergedWorktrees(_:)), "worktrees.cleanUp")
        command(fileMenu, "Pin / Unpin Tab", #selector(TerminalWindowController.togglePinTab(_:)), "tabs.pin")
        // Ticked while the selected tab is suspended (TERM-U4).
        command(fileMenu, "Suspend / Resume Tab", #selector(TerminalWindowController.toggleSuspendTab(_:)), "tabs.suspend")
        // Ticked while the selected tab is muted.
        command(fileMenu, "Mute / Unmute Tab", #selector(TerminalWindowController.toggleMuteTab(_:)), "tabs.mute")
        command(fileMenu, "Mark Tab as Unread", #selector(TerminalWindowController.markTabUnread(_:)), "tabs.markUnread")
        command(fileMenu, "Copy Link to Tab", #selector(TerminalWindowController.copyTabLink(_:)), "tabs.copyLink")
        fileMenu.addItem(.separator())
        command(fileMenu, "Save", #selector(EditorViewController.saveDocument(_:)), "file.save")
        // The window's: from any focus, the editor's files (EDIT-G8).
        command(fileMenu, "Save As…", #selector(TerminalWindowController.saveEditorFileAs(_:)), "file.saveAs")
        command(fileMenu, "Save All", #selector(TerminalWindowController.saveAllEditorFiles(_:)), "file.saveAll")
        // The list of the page on screen — Docker's, Kubernetes', Activity's
        // (CON-G2); enabled while it lists something (validateMenuItem). Its
        // id is the one Kubernetes' own item had, so a key bound to it stays.
        command(fileMenu, "Export List as CSV…", #selector(TerminalWindowController.exportShownList(_:)), "kubernetes.exportCSV")
        fileMenu.addItem(.separator())
        // ⌘W: the focused pane when the tab is split, else the tab (or the
        // Settings tab, when that is the one showing).
        command(fileMenu, "Close", #selector(TerminalWindowController.closeSelectedTab(_:)), "tabs.close")
        command(fileMenu, "Reopen Closed Tab", #selector(TerminalWindowController.reopenClosedTab(_:)), "tabs.reopenClosed")
        command(fileMenu, "Close Window", #selector(NSWindow.performClose(_:)), "window.close")
        fileItem.submenu = fileMenu
        main.addItem(fileItem)

        let editItem = NSMenuItem()
        let editMenu = NSMenu(title: "Edit")
        // First-responder actions: the editor's text view answers them with
        // its file's own undo; the terminal never sees them (Ghostty holds
        // ⌘Z and ⇧⌘Z there, and has nothing to cut).
        command(editMenu, "Undo", Selector(("undo:")), "edit.undo")
        command(editMenu, "Redo", Selector(("redo:")), "edit.redo")
        editMenu.addItem(.separator())
        command(editMenu, "Cut", #selector(NSText.cut(_:)), "edit.cut")
        command(editMenu, "Copy", #selector(NSText.copy(_:)), "edit.copy")
        command(editMenu, "Paste", #selector(NSText.paste(_:)), "edit.paste")
        command(editMenu, "Select All", #selector(NSText.selectAll(_:)), "edit.selectAll")
        command(editMenu, "Clipboard History", #selector(TerminalWindowController.showClipboardHistory(_:)), "clipboard.history")
        editMenu.addItem(.separator())
        // ⌘F in the terminal is Ghostty's start_search → the overlay; this is
        // the editor's find bar (the terminal never lets the key reach here).
        let find = command(editMenu, "Find…", #selector(NSResponder.performTextFinderAction(_:)), "edit.find")
        find.tag = NSTextFinder.Action.showFindInterface.rawValue
        // ⌘F in the terminal stays Ghostty's start_search (`search.terminal`,
        // menu: false); this item's key works from any focus (EDIT-U4).
        command(editMenu, "Search Terminal & Files…", #selector(TerminalWindowController.findInTerminal(_:)), "search.files")
        editMenu.addItem(.separator())
        command(
            editMenu, "Ask an Agent About the Selection", #selector(TerminalWindowController.askAboutSelection(_:)),
            "agents.askSelection")
        command(
            editMenu, "Queue a Prompt for This Agent…", #selector(TerminalWindowController.showPromptQueue(_:)), "agents.queuePrompt")
        command(
            editMenu, "Copy the Last Command's Output", #selector(TerminalWindowController.copyLastOutput(_:)),
            "terminal.copyOutput")
        command(
            editMenu, "Run the Last Command Again", #selector(TerminalWindowController.rerunLastCommand(_:)),
            "terminal.rerun")
        command(
            editMenu, "Commands Run in This Pane…", #selector(TerminalWindowController.showPaneCommands(_:)),
            "terminal.commands")
        command(editMenu, "Copy Mode", #selector(TerminalWindowController.toggleCopyMode(_:)), "terminal.copyMode")
        command(editMenu, "Open Output in Editor", #selector(TerminalWindowController.openPaneOutput(_:)), "terminal.openOutput")
        command(editMenu, "Save Output As…", #selector(TerminalWindowController.savePaneOutput(_:)), "terminal.saveOutput")
        editItem.submenu = editMenu
        main.addItem(editItem)

        // View: what is used every day at the top; each feature's commands
        // in a submenu of its own (DISC-U2). Keybindings finds an item by its
        // identifier in any submenu, so keys and rebinding are unchanged.
        let viewItem = NSMenuItem()
        let viewMenu = NSMenu(title: "View")
        command(viewMenu, "Command Palette", #selector(TerminalWindowController.showPalette(_:)), "palette.show")
        command(viewMenu, "Tab Info", #selector(TerminalWindowController.showSelectedTabInfo(_:)), "tabs.info")
        command(viewMenu, "Inbox", #selector(TerminalWindowController.toggleInbox(_:)), "inbox.show")
        command(viewMenu, "Agent Overview", #selector(TerminalWindowController.showAgentOverview(_:)), "agents.overview")
        command(
            viewMenu, "Next Failure or Tab That Needs You", #selector(TerminalWindowController.showNextAttention(_:)),
            "tabs.nextAttention")
        // ⇧⌘E is free in Ghostty v1.3.1 (only ⌘E and ⌃⇧E are bound); ⇧⌘↓
        // would never arrive — jump_to_prompt eats it in performKeyEquivalent.
        command(viewMenu, "Tab Peek", #selector(TerminalWindowController.toggleTabPeek(_:)), "tabs.peek")
        command(viewMenu, "Presentation Mode", #selector(TerminalWindowController.togglePresentation(_:)), "view.presentation")
        viewMenu.addItem(.separator())
        command(viewMenu, "Toggle Sidebar", #selector(TerminalWindowController.toggleFileTree(_:)), "sidebar.toggle")
        // Ticked while the sidebar is on it.
        command(viewMenu, "Overgit", #selector(TerminalWindowController.showOvergit(_:)), "overgit.show")
        command(viewMenu, "API Client", #selector(TerminalWindowController.showAPIClient(_:)), "api.show")
        command(viewMenu, "Database", #selector(TerminalWindowController.showDatabase(_:)), "database.show")
        command(viewMenu, "Files", #selector(TerminalWindowController.showFiles(_:)), "files.show")
        command(viewMenu, "Sessions", #selector(TerminalWindowController.showSessions(_:)), "sessions.show")
        command(viewMenu, "Snippets", #selector(TerminalWindowController.showSnippets(_:)), "snippets.show")
        // Off with Settings ▸ General ▸ Vertical tab list.
        command(viewMenu, "Tab List", #selector(TerminalWindowController.showTabList(_:)), "tabs.list")
        // Ticked while the pane shows (TerminalWindowController.validateMenuItem).
        command(viewMenu, "Changes", #selector(TerminalWindowController.toggleDiff(_:)), "changes.toggle")
        // Ticked while the column shows; off with Settings ▸ Browser.
        command(viewMenu, "Browser Beside the Terminal", #selector(TerminalWindowController.toggleBrowser(_:)), "browser.toggle")
        // The window's own browser, a page over the body (browser Stage 3);
        // its key again goes back to the terminal.
        command(viewMenu, "Browser Full Size", #selector(TerminalWindowController.toggleBrowserPage(_:)), "browser.page")
        // A page to the other place: the column's to the Browser Page, the
        // Browser Page's into this tab (browser Stage 5); titled as it moves.
        command(viewMenu, "Lock Page", #selector(TerminalWindowController.moveShownBrowserPage(_:)), "browser.movePage")
        // The title bar's phone; off with Settings ▸ Simulator.
        command(viewMenu, "Simulator", #selector(TerminalWindowController.toggleSimulator(_:)), "simulator.toggle")
        command(viewMenu, "Pull Request", #selector(TerminalWindowController.showPullRequest(_:)), "pullRequest.show")
        command(viewMenu, "Create Pull Request…", #selector(TerminalWindowController.createPullRequest(_:)), "pullRequest.create")
        command(viewMenu, "Review Branch", #selector(TerminalWindowController.reviewBranch(_:)), "review.branch")
        command(viewMenu, "Usage", #selector(TerminalWindowController.showUsage(_:)), "usage.show")
        viewMenu.addItem(.separator())
        developMenu(viewMenu)

        // GIT-U2: what Overgit's buttons do, in the checkout of the tab in
        // front — from the menu, ⌘K and a key, without opening the panel.
        let git = submenu(viewMenu, "Git")
        command(git, "Fetch", #selector(TerminalWindowController.gitFetch(_:)), "git.fetch")
        command(git, "Pull", #selector(TerminalWindowController.gitPull(_:)), "git.pull")
        command(git, "Pull with Rebase", #selector(TerminalWindowController.gitPullRebase(_:)), "git.pullRebase")
        command(git, "Push", #selector(TerminalWindowController.gitPush(_:)), "git.push")
        git.addItem(.separator())
        command(git, "Commit…", #selector(TerminalWindowController.gitCommit(_:)), "git.commit")
        command(git, "Stash Changes…", #selector(TerminalWindowController.gitStash(_:)), "git.stash")
        git.addItem(.separator())
        command(git, "New Branch…", #selector(TerminalWindowController.gitNewBranch(_:)), "git.newBranch")
        command(git, "Check Out Branch…", #selector(TerminalWindowController.gitCheckOutBranch(_:)), "git.checkOut")
        git.addItem(.separator())
        // The inbox across every repository: a page, ⌃⌥⌘I again goes back.
        command(git, "Pull Requests (Every Repository)", #selector(TerminalWindowController.togglePullRequestInbox(_:)), "pullRequests.inbox")

        let groups = submenu(viewMenu, "Groups")
        for n in 1...9 {
            // One selector, the group's number in the tag: nine near-identical
            // selectors would be nine places to keep in step.
            command(groups, "Go to Group \(n)", #selector(TerminalWindowController.showGroup(_:)), "groups.goto\(n)").tag = n
        }
        groups.addItem(.separator())
        command(groups, "Group Selected Tabs", #selector(TerminalWindowController.groupSelectedTabs(_:)), "groups.new")
        command(groups, "Group Switcher", #selector(TerminalWindowController.showGroupSwitcher(_:)), "groups.switcher")
        command(groups, "Focus on This Group", #selector(TerminalWindowController.toggleFocusedGroup(_:)), "groups.focus")
        command(groups, "Stash Group", #selector(TerminalWindowController.stashSelectedGroup(_:)), "groups.stash")
        command(groups, "Broadcast Input to Group…", #selector(TerminalWindowController.broadcastToGroup(_:)), "groups.broadcast")

        // Ghostty's own defaults, so they also work while the editor has the keyboard.
        let panes = submenu(viewMenu, "Panes")
        command(panes, "Split Right", #selector(TerminalWindowController.splitRight(_:)), "splits.right")
        command(panes, "Split Down", #selector(TerminalWindowController.splitDown(_:)), "splits.down")
        command(panes, "Split Best Fit", #selector(TerminalWindowController.splitPaneBestFit(_:)), "splits.bestFit")
        command(panes, "Next Pane", #selector(TerminalWindowController.selectNextPane(_:)), "splits.next")
        command(panes, "Previous Pane", #selector(TerminalWindowController.selectPreviousPane(_:)), "splits.previous")
        command(panes, "Zoom Pane", #selector(TerminalWindowController.togglePaneZoom(_:)), "splits.zoom")
        command(panes, "Equalize Panes", #selector(TerminalWindowController.equalizePanes(_:)), "splits.equalize")
        // The layout once it is made (TERM-G7): no keys by default, any can be bound.
        command(panes, "Swap with Next Pane", #selector(TerminalWindowController.swapPanes(_:)), "splits.swap")
        command(panes, "Rotate Split", #selector(TerminalWindowController.rotatePanes(_:)), "splits.rotate")
        command(panes, "Move Pane to New Tab", #selector(TerminalWindowController.movePaneToNewTab(_:)), "splits.moveToNewTab")
        panes.addItem(.separator())
        command(panes, "Rename Pane…", #selector(TerminalWindowController.renamePane(_:)), "splits.rename")
        command(panes, "Lock Pane Input", #selector(TerminalWindowController.togglePaneInputLock(_:)), "splits.lockInput")
        command(panes, "Mirror Keys", #selector(TerminalWindowController.toggleKeyMirror(_:)), "splits.mirrorKeys")
        command(panes, "Open This Pane's Server", #selector(TerminalWindowController.openPaneServer(_:)), "splits.openPort")

        let columns = submenu(viewMenu, "Columns")
        command(columns, "Focus the Sidebar", #selector(TerminalWindowController.focusSidebarColumn(_:)), "columns.sidebar")
        command(columns, "Focus the File Tree", #selector(TerminalWindowController.focusFileTree(_:)), "files.focus")
        command(columns, "Focus the Terminal", #selector(TerminalWindowController.focusTerminalColumn(_:)), "columns.terminal")
        command(columns, "Focus the Editor", #selector(TerminalWindowController.focusEditorColumn(_:)), "columns.editor")
        command(columns, "Focus the Right Pane", #selector(TerminalWindowController.focusRightColumn(_:)), "columns.right")
        command(columns, "Focus the Inbox", #selector(TerminalWindowController.focusInboxColumn(_:)), "columns.inbox")
        // BROW-U3: from the terminal too, the column opened if it isn't.
        command(columns, "Focus the Browser's Address", #selector(TerminalWindowController.focusBrowserAddress(_:)), "browser.focusAddress")
        // The sidebar on the rail's Browser panel (browser Stage 4); no key by
        // default, here so View stays short.
        command(columns, "Browser Panel", #selector(TerminalWindowController.showBrowserPanel(_:)), "browser.panel")
        command(columns, "Browser History", #selector(TerminalWindowController.showBrowserHistory(_:)), "browser.history")
        // ⌘K over the database's tables; no key by default, here as the two above are.
        command(columns, "Go to Table…", #selector(TerminalWindowController.goToDatabaseTable(_:)), "database.goToTable")
        command(columns, "Next Column", #selector(TerminalWindowController.focusNextColumn(_:)), "columns.next")
        command(columns, "Previous Column", #selector(TerminalWindowController.focusPreviousColumn(_:)), "columns.previous")

        viewMenu.addItem(.separator())

        // A page over the body, as Settings; ⌥⌘P again goes back to the terminal.
        let docker = submenu(viewMenu, "Docker")
        command(docker, "Show Docker", #selector(TerminalWindowController.toggleDockerPage(_:)), "docker.page")
        command(docker, "Docker Switcher", #selector(TerminalWindowController.showDockerSwitcher(_:)), "docker.switch")
        // The rail's panel: the checkout's stack (CON-G6).
        command(docker, "Docker Panel", #selector(TerminalWindowController.showDockerPanel(_:)), "docker.panel")
        docker.addItem(.separator())
        command(docker, "Compose Up", #selector(TerminalWindowController.composeUp(_:)), "docker.composeUp")
        command(docker, "Compose Down…", #selector(TerminalWindowController.composeDown(_:)), "docker.composeDown")
        command(docker, "Compose Restart", #selector(TerminalWindowController.composeRestart(_:)), "docker.composeRestart")
        command(docker, "Compose Watch", #selector(TerminalWindowController.composeWatch(_:)), "docker.composeWatch")
        // Docker's way: ⌥⌘J again goes back to the terminal.
        let kubernetes = submenu(viewMenu, "Kubernetes")
        command(kubernetes, "Show Kubernetes", #selector(TerminalWindowController.toggleKubernetesPage(_:)), "kubernetes.page")
        command(kubernetes, "Kubernetes Switcher", #selector(TerminalWindowController.showKubernetesSwitcher(_:)), "kubernetes.switch")
        command(kubernetes, "Kubernetes Panel", #selector(TerminalWindowController.showKubernetesPanel(_:)), "kubernetes.panel")
        command(
            kubernetes, "Terminal in Kubernetes Context…", #selector(TerminalWindowController.openKubernetesTerminalPicker(_:)),
            "kubernetes.terminal")
        // Docker's way: ⌥⌘A again goes back to the terminal.
        let activity = submenu(viewMenu, "Activity")
        command(activity, "Show Activity", #selector(TerminalWindowController.toggleActivityPage(_:)), "activity.page")
        command(activity, "Activity Switcher", #selector(TerminalWindowController.showActivitySwitcher(_:)), "activity.switch")
        command(activity, "Activity: Listening", #selector(TerminalWindowController.showActivityListening(_:)), "activity.listening")
        command(activity, "Free a Port…", #selector(TerminalWindowController.showActivityFreePort(_:)), "activity.freePort")
        // The Disk page (D-1): ⌥⌘V again goes back to the terminal.
        let disk = submenu(viewMenu, "Disk")
        command(disk, "Show Disk", #selector(TerminalWindowController.toggleDiskPage(_:)), "disk.page")
        // The rail's Terraform panel; its switcher scopes the palette to the roots.
        let terraform = submenu(viewMenu, "Terraform")
        command(terraform, "Show Terraform", #selector(TerminalWindowController.showTerraformPanel(_:)), "terraform.show")
        command(terraform, "Terraform Switcher", #selector(TerminalWindowController.showTerraformSwitcher(_:)), "terraform.switch")
        command(terraform, "Every Checkout's Roots", #selector(TerminalWindowController.toggleTerraformPage(_:)), "terraform.page")
        command(
            terraform, "Terminal in Terraform Root…", #selector(TerminalWindowController.openTerraformTerminalPicker(_:)), "terraform.terminal")
        command(terraform, "Plan Terraform Root", #selector(TerminalWindowController.planSelectedTerraformRoot(_:)), "terraform.plan")
        command(
            terraform, "Copy Terraform Plan Summary", #selector(TerminalWindowController.copyTerraformPlanSummary(_:)), "terraform.copySummary")
        let notes = submenu(viewMenu, "Notes")
        command(notes, "Show Notes", #selector(TerminalWindowController.showNotes(_:)), "notes.show")
        command(notes, "Today’s Note", #selector(TerminalWindowController.openDailyNote(_:)), "notes.daily")
        command(notes, "Previous Daily Note", #selector(TerminalWindowController.openPreviousDailyNote(_:)), "notes.previousDaily")
        command(notes, "Next Daily Note", #selector(TerminalWindowController.openNextDailyNote(_:)), "notes.nextDaily")
        command(notes, "Graph View", #selector(TerminalWindowController.showNotesGraph(_:)), "notes.graph")
        notes.addItem(.separator())
        command(notes, "New Note…", #selector(TerminalWindowController.newNote(_:)), "notes.new")
        command(notes, "Note for This Branch", #selector(TerminalWindowController.showBranchNote(_:)), "notes.branchNote")
        command(
            notes, "Last Command’s Output to Today’s Note", #selector(TerminalWindowController.lastOutputToNote(_:)), "notes.outputToDaily")
        command(notes, "Ask an Agent About This Note…", #selector(TerminalWindowController.askAgentAboutNote(_:)), "notes.askAgent")
        command(notes, "Live Preview", #selector(TerminalWindowController.toggleNoteLivePreview(_:)), "notes.livePreview")
        command(notes, "Quick Note…", #selector(TerminalWindowController.showQuickNote(_:)), "notes.quickNote")
        command(notes, "Review Note for This Pull Request", #selector(TerminalWindowController.openReviewNote(_:)), "notes.reviewNote")
        command(notes, "Post Review Note as a Comment…", #selector(TerminalWindowController.postReviewNote(_:)), "notes.postReviewNote")
        command(notes, "This Note’s Git History", #selector(TerminalWindowController.showNoteGitHistory(_:)), "notes.gitHistory")
        command(
            notes, "Undo Overterm’s Last Note Change…", #selector(TerminalWindowController.revertLastNoteChange(_:)), "notes.revertLastChange")
        notes.addItem(.separator())
        command(notes, "Print Note…", #selector(TerminalWindowController.printNote(_:)), "notes.print")
        command(notes, "Export Note as PDF…", #selector(TerminalWindowController.exportNoteAsPDF(_:)), "notes.exportPDF")
        command(notes, "Copy Drawing as PNG", #selector(TerminalWindowController.copyDrawingAsPNG(_:)), "notes.copyDrawingPNG")
        command(notes, "Copy Drawing as SVG", #selector(TerminalWindowController.copyDrawingAsSVG(_:)), "notes.copyDrawingSVG")
        command(notes, "Export Drawing…", #selector(TerminalWindowController.exportDrawing(_:)), "notes.exportDrawing")
        command(notes, "Draw This Compose Stack", #selector(TerminalWindowController.drawComposeStack(_:)), "notes.drawCompose")
        command(notes, "Draw This Terraform Plan", #selector(TerminalWindowController.drawTerraformPlan(_:)), "notes.drawPlan")
        command(notes, "Draw This Kubernetes Tree", #selector(TerminalWindowController.drawKubernetesTree(_:)), "notes.drawKubeTree")
        viewItem.submenu = viewMenu
        main.addItem(viewItem)

        let windowItem = NSMenuItem()
        let windowMenu = NSMenu(title: "Window")
        command(windowMenu, "Minimize", #selector(NSWindow.performMiniaturize(_:)), "window.minimize")
        windowMenu.addItem(.separator())
        command(windowMenu, "Show Next Tab", #selector(TerminalWindowController.selectNextTab(_:)), "tabs.next")
        command(windowMenu, "Show Previous Tab", #selector(TerminalWindowController.selectPreviousTab(_:)), "tabs.previous")
        // Where you were: the tab and pane before the last jump.
        command(windowMenu, "Back to the Last Tab or Pane", #selector(TerminalWindowController.goBackInTabs(_:)), "tabs.back")
        command(windowMenu, "Forward to the Next Tab or Pane", #selector(TerminalWindowController.goForwardInTabs(_:)), "tabs.forward")
        windowMenu.addItem(.separator())
        command(windowMenu, "Move Tab to New Window", #selector(TerminalWindowController.moveSelectedTabToNewWindow(_:)), "tabs.moveToNewWindow")
        command(windowMenu, "Move Group to New Window", #selector(TerminalWindowController.moveSelectedGroupToNewWindow(_:)), "groups.moveToNewWindow")
        windowItem.submenu = windowMenu
        main.addItem(windowItem)
        NSApp.windowsMenu = windowMenu

        // Help (DISC-U1): macOS puts its menu search here — every item of
        // every menu found by typing a word of its title.
        let helpItem = NSMenuItem()
        let helpMenu = NSMenu(title: "Help")
        // Onboarding 7.10: the sidebar shown, its Start card open.
        command(helpMenu, "Getting Started", #selector(TerminalWindowController.showGettingStarted(_:)), "help.gettingStarted")
        // Onboarding 7.7: what Overterm found on this Mac, and where it looked.
        command(helpMenu, "Check Setup…", #selector(TerminalWindowController.showSetup(_:)), "help.setup")
        command(helpMenu, "Keyboard Shortcuts", #selector(AppDelegate.showKeyboardShortcuts(_:)), "help.shortcuts")
        // The keys of wherever the keyboard is (DISC-N1).
        command(helpMenu, "Keys Here", #selector(TerminalWindowController.showKeysHere(_:)), "help.keysHere")
        // Onboarding 7.8: Settings ▸ About at the changelog, the versions skipped too.
        command(helpMenu, whatsNewTitle(FirstRun.currentVersion), #selector(AppDelegate.showWhatsNew(_:)), "help.whatsNew")
        // Mirrored from the app menu, without its identifier: a key the
        // person gives it belongs on one item.
        helpMenu.addItem(withTitle: "View Latest Changelog", action: #selector(AppDelegate.showChangelog(_:)), keyEquivalent: "")
        // Onboarding 7.6: every tip shows again, asked first.
        command(helpMenu, "Reset Tips", #selector(TerminalWindowController.resetTips(_:)), "help.resetTips")
        helpMenu.addItem(.separator())
        command(helpMenu, "Overterm on GitHub", #selector(AppDelegate.openGitHub(_:)), "help.github")
        helpItem.submenu = helpMenu
        main.addItem(helpItem)
        NSApp.helpMenu = helpMenu

        return main
    }

    /// View ▸ Develop: Safari's Develop menu for the browser's page (browser
    /// analysis, Stage 7). Always there, enabled while the selected tab's
    /// browser shows a page (`validateDevelopMenuItem`). User Agent's
    /// presets are Safari's list, not commands; Other… is.
    private static func developMenu(_ viewMenu: NSMenu) {
        fillDevelop(submenu(viewMenu, "Develop"))
    }

    /// The browser toolbar's ⋯ (browser UX): View ▸ Develop's items, made
    /// again for the toolbar's pop-up — the same commands, validated by the
    /// window as the menu bar's are — without what ✦ holds.
    package static func browserDevelopMenu() -> NSMenu {
        let develop = NSMenu(title: "Develop")
        fillDevelop(develop)
        for id in ["browser.captureSizes", "browser.pickElement"] {
            if let item = develop.items.first(where: { $0.identifier?.rawValue == id }) { develop.removeItem(item) }
        }
        return develop
    }

    private static func fillDevelop(_ develop: NSMenu) {
        // Safari's Web Inspector rows (analysis 4.7), first as in Safari's
        // Develop menu. Their keys act only while a browser has the
        // keyboard, so the items carry none: their tooltips say which.
        for (title, action, id) in [
            ("Show Web Inspector", #selector(TerminalWindowController.toggleWebInspector(_:)), "browser.inspector"),
            ("Show JavaScript Console", #selector(TerminalWindowController.showWebConsole(_:)), "browser.console"),
            ("Show Page Source", #selector(TerminalWindowController.showPageSource(_:)), "browser.pageSource"),
            ("Start Element Selection", #selector(TerminalWindowController.startElementSelection(_:)), "browser.selectElement"),
            ("Start Timeline Recording", #selector(TerminalWindowController.toggleTimelineRecording(_:)), "browser.timeline"),
        ] {
            let item = command(develop, title, action, id)
            if let key = KeyCommands.byID[id]?.defaultKey.flatMap(KeyCombo.init) { item.toolTip = "\(key.display) while the browser has the keyboard" }
        }
        develop.addItem(.separator())
        let agents = submenu(develop, "User Agent")
        let safari = BrowserUserAgents.installedSafariVersion
        command(agents, "Default (Automatically Chosen)", #selector(TerminalWindowController.setBrowserUserAgent(_:)), "browser.userAgent.default")
        for group in BrowserUserAgents.presets(safariVersion: safari) {
            agents.addItem(.separator())
            for preset in group {
                let item = command(agents, preset.title, #selector(TerminalWindowController.setBrowserUserAgent(_:)), "browser.userAgent.\(preset.id)")
                item.representedObject = preset.value
                item.toolTip = preset.value
            }
        }
        agents.addItem(.separator())
        command(agents, "Other…", #selector(TerminalWindowController.setOtherBrowserUserAgent(_:)), "browser.userAgentOther")
        develop.addItem(.separator())
        // The page at a phone's or tablet's size, in this window, signed in:
        // Safari's Responsive Design Mode can't take another app's page.
        command(develop, "Device Mode", #selector(TerminalWindowController.toggleBrowserDeviceMode(_:)), "browser.deviceMode")
            .toolTip = "The page at a phone's or tablet's size, pixel ratio and user agent, signed in"
        // The page in light or dark, and at every size for an agent (BROW-N4).
        let appearance = submenu(develop, "Appearance")
        for scheme in BrowserColorScheme.allCases {
            let item = command(appearance, scheme.title, #selector(TerminalWindowController.setBrowserColorScheme(_:)), "browser.appearance.\(scheme.rawValue)")
            item.representedObject = scheme.rawValue
            item.toolTip = "The page's prefers-color-scheme, for this page until it closes"
        }
        command(develop, "Capture All Sizes for an Agent", #selector(TerminalWindowController.captureBrowserSizes(_:)), "browser.captureSizes")
            .toolTip = "The page at a phone's, a tablet's, a laptop's and a desktop's size, light and dark, drawn off screen and offered to an agent"
        // Point at an element instead of describing it (BROW-N2).
        command(develop, "Pick an Element for an Agent", #selector(TerminalWindowController.pickBrowserElement(_:)), "browser.pickElement")
            .toolTip = "Click an element on the page to ask an agent about it; Esc cancels"
        develop.addItem(.separator())
        command(develop, "Disable JavaScript", #selector(TerminalWindowController.toggleBrowserJavaScript(_:)), "browser.disableJavaScript")
        command(develop, "Disable Images", #selector(TerminalWindowController.toggleBrowserImages(_:)), "browser.disableImages")
        command(develop, "Empty Caches…", #selector(TerminalWindowController.emptyBrowserCaches(_:)), "browser.emptyCaches")
        develop.addItem(.separator())
        command(develop, "Save Page as Web Archive…", #selector(TerminalWindowController.saveBrowserWebArchive(_:)), "browser.saveWebArchive")
        command(develop, "Save Page as PDF…", #selector(TerminalWindowController.saveBrowserPDF(_:)), "browser.savePDF")
        command(develop, "Print Page…", #selector(TerminalWindowController.printBrowserPage(_:)), "browser.print")
        develop.addItem(.separator())
        // The address only, signed out there (decision 10); Technology
        // Preview's row hidden unless it is installed.
        command(develop, "Open in Safari", #selector(TerminalWindowController.openBrowserPageInSafari(_:)), "browser.openInSafari")
            .toolTip = BrowserOpenIn.note(.safari)
        command(
            develop, "Open in Safari Technology Preview", #selector(TerminalWindowController.openBrowserPageInTechnologyPreview(_:)),
            "browser.openInTechnologyPreview"
        ).toolTip = BrowserOpenIn.note(.technologyPreview)
        command(develop, "Open in Simulator", #selector(TerminalWindowController.openBrowserPageInSimulator(_:)), "browser.openInSimulator")
            .toolTip = "The address in the booted simulator's Safari"
    }

    /// A submenu of `menu`, under an item of the same title.
    private static func submenu(_ menu: NSMenu, _ title: String) -> NSMenu {
        let item = menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
        let sub = NSMenu(title: title)
        item.submenu = sub
        return sub
    }

    /// Help ▸ What's New's title, this build's version in it; ⌘K's row says the same.
    package static func whatsNewTitle(_ version: String) -> String { "What's New in \(version)" }

    /// An item for a KeyCommand, with the command's default key.
    @discardableResult
    private static func command(_ menu: NSMenu, _ title: String, _ action: Selector, _ id: String) -> NSMenuItem {
        let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
        item.identifier = NSUserInterfaceItemIdentifier(id)
        if let command = KeyCommands.byID[id], let key = command.menuKey(command.defaultKey.flatMap(KeyCombo.init)) {
            (item.keyEquivalent, item.keyEquivalentModifierMask) = key.menuKey
        }
        return item
    }
}
