import AppKit

/// Moving tabs between windows (TERM-G3): a tab, or an island with its
/// tabs, taken out of one window with its panes running and put into
/// another — a new one or one already open. Nothing is closed or asked: the
/// shells, agents and their conversations go on; each pane's ledger and the
/// tab's browser pages go with it.
extension TerminalWindowController {
    /// What a tab takes with it to another window.
    package struct CarriedTab {
        let tab: Tab
        let blocks: [ObjectIdentifier: PaneBlocks]
        let browser: BrowserWorkspace?
        let pendingPages: BrowserSavedPages?
    }

    /// Window ▸ Move Tab to New Window: the selected tab.
    @objc package func moveSelectedTabToNewWindow(_ sender: Any?) {
        guard let tab = store.selected, moveToNewWindow([tab]) != nil else { return NSSound.beep() }
    }

    /// Window ▸ Move Group to New Window: the selected tab's island.
    @objc package func moveSelectedGroupToNewWindow(_ sender: Any?) {
        guard let tab = store.selected, let group = store.group(of: tab), moveToNewWindow(group: group) != nil else {
            return NSSound.beep()
        }
    }

    /// Whether `tabs` can leave this window for a new one: not every tab it
    /// has — the window would only be swapped for another holding the same.
    package func canMoveToNewWindow(_ tabs: [Tab]) -> Bool {
        !tabs.isEmpty && tabs.count < store.tabs.count
    }

    /// The other windows a tab can move to, in the order they opened.
    package var otherWindows: [TerminalWindowController] {
        WindowList.controllers.filter { $0 !== self }
    }

    /// How a window is named in Move Tab to Window: its selected tab's title.
    package var windowName: String { store.selected?.title ?? "Window \(slot)" }

    /// `tabs` in a new window, cascaded from this one. Returns it.
    @discardableResult
    package func moveToNewWindow(_ tabs: [Tab]) -> TerminalWindowController? {
        guard canMoveToNewWindow(tabs) else { return nil }
        return moveIntoNewWindow(tabs, group: nil)
    }

    /// An island and its tabs in a new window: the island itself moves —
    /// its name, colour, binding and theme —, shown, not stashed.
    @discardableResult
    package func moveToNewWindow(group: TabGroup) -> TerminalWindowController? {
        let tabs = store.tabs(in: group)
        guard !group.isStashed, canMoveToNewWindow(tabs) else { return nil }
        return moveIntoNewWindow(tabs, group: group)
    }

    private func moveIntoNewWindow(_ tabs: [Tab], group: TabGroup?) -> TerminalWindowController {
        let target = TerminalWindowController()
        target.cascade(from: self)
        move(tabs, to: target, group: group)
        target.autosaveSession()
        target.showWindow(nil)
        return target
    }

    /// `tabs` into `target`, an island of its own there when `group` is
    /// given (it leaves this window), else in no island. This window closes
    /// when nothing is left in it, as after its last tab's close.
    package func move(_ tabs: [Tab], to target: TerminalWindowController, group: TabGroup?) {
        guard target !== self else { return }
        let moving = store.tabs.filter { tab in tabs.contains { $0 === tab } }
        guard !moving.isEmpty else { return }
        let carried = moving.map(release)
        if let group {
            if store.focusedGroupID == group.id { store.focusedGroupID = nil }
            store.groups.removeAll { $0.id == group.id }
            store.normalize()
            group.isStashed = false
            group.stashedAt = nil
            group.isCollapsed = false
            target.store.groups.append(group)
        }
        for item in carried { target.adopt(item, joining: group?.id) }
        if let last = carried.last { target.store.select(last.tab) }
        target.window?.makeKeyAndOrderFront(nil)
        target.focusSelectedTerminal()
        target.saveSession()
        afterTabsLeft(to: target)
    }

    /// Takes `tab` out of this window without closing a pane.
    private func release(_ tab: Tab) -> CarriedTab {
        let blocks = releaseViews(of: tab)
        // Its kept pages are this window's: they stay, in another tab's browser.
        if let workspace = browserWorkspaces[tab.id] { rehomeKeptPages(from: workspace, leaving: tab) }
        let browser = browserWorkspaces.removeValue(forKey: tab.id)
        if let browser, self.browser?.workspace === browser { self.browser?.show(nil, ports: []) }
        let pending = pendingBrowserPages.removeValue(forKey: tab.id)
        focus.forget(tab.id)
        broadcast.forget(tab)
        tab.groupID = nil
        store.remove(tab)
        return CarriedTab(tab: tab, blocks: blocks, browser: browser, pendingPages: pending)
    }

    /// A tab from another window, running, put at the end of this one's strip.
    private func adopt(_ carried: CarriedTab, joining group: TabGroup.ID?) {
        let tab = carried.tab
        adoptViews(of: tab, blocks: carried.blocks)
        if let browser = carried.browser { browserWorkspaces[tab.id] = browser }
        if let pages = carried.pendingPages { pendingBrowserPages[tab.id] = pages }
        store.insert(tab, after: store.tabs.last, joining: group)
        if tab.terminals.contains(where: { $0.kubePin != nil }) { followKubernetesPins() }
        keyMirror.refresh()
        updateGroupBars()
        updateAttentionBadge()
        peek.relayout()
    }

    /// What is left after tabs went to another window: the strip, the
    /// counts, and — when nothing is left — the window closed without
    /// asking (nothing in it to ask about), unless the editor holds unsaved
    /// changes: a fresh tab then, as after the last tab's close.
    private func afterTabsLeft(to target: TerminalWindowController) {
        keyMirror.refresh()
        updateGroupBars()
        updateAttentionBadge()
        peek.relayout()
        guard store.tabs.isEmpty else { return saveSession() }
        if unsavedEditorFile != nil {
            newTab(from: nil)
        } else {
            // Tabs closed a moment ago aren't ended by a move: they go along.
            handClosing(to: target)
            window?.close()
        }
    }

    /// The tab menu's Move Tab to New Window, Move Group to New Window and
    /// Move Tab to Window ▸ another window.
    package func addMoveItems(to menu: NSMenu, for tab: Tab) {
        menu.addItem(
            ClosureMenuItem("Move Tab to New Window", enabled: canMoveToNewWindow([tab])) { [weak self] in
                self?.moveToNewWindow([tab])
            })
        if let group = store.group(of: tab) {
            menu.addItem(
                ClosureMenuItem("Move Group to New Window", enabled: canMoveToNewWindow(store.tabs(in: group))) { [weak self] in
                    self?.moveToNewWindow(group: group)
                })
        }
        let others = otherWindows
        guard !others.isEmpty else { return }
        let windows = NSMenu()
        for other in others {
            windows.addItem(
                ClosureMenuItem(other.windowName) { [weak self, weak other] in
                    guard let other else { return }
                    self?.move([tab], to: other, group: nil)
                })
        }
        let item = NSMenuItem(title: "Move Tab to Window", action: nil, keyEquivalent: "")
        item.submenu = windows
        menu.addItem(item)
    }
}
