import AppKit
import SwiftUI
import GhosttyKit

/// What the window does with an island: the chip's menu, the Group menu and
/// the shortcuts all land here. The ordering lives in `TabStore+Groups`;
/// this is the part that touches terminals, sheets and the keyboard.
extension TerminalWindowController {
    // MARK: Making one

    /// ⌃⌘G: the selected tabs — or just the selected one — become an island.
    @objc package func groupSelectedTabs(_ sender: Any?) {
        let members = store.multiSelection.isEmpty ? [store.selected].compactMap { $0 } : store.selectedTabs
        guard !members.isEmpty, let group = store.addToNewGroup(members) else { return }
        store.clearMultiSelection()
        // The name is editable in the chip straight away, prefilled from the
        // git root, as the design has it, with the rest of the group's
        // settings under it while they are still worth deciding.
        store.renamingGroupID = group.id
        showGroupPopover(for: group)
    }

    /// The new island's settings, under its chip. Also Group ▸ Edit Group…
    /// and a ⌥-click on a chip, because the three decisions it holds are
    /// the ones you revisit.
    package func showGroupPopover(for group: TabGroup, waiting: Int = 20) {
        if waiting == 20 { groupPopover?.close() }
        guard let theme else { return }
        guard let chip = chip(of: group) else {
            // A brand-new island has no chip yet — SwiftUI lays the strip out
            // a turn later, and a popover needs something to point at. Wait
            // for it rather than not appearing at all, but not forever.
            guard waiting > 0 else { return }
            DispatchQueue.main.async { [weak self] in self?.showGroupPopover(for: group, waiting: waiting - 1) }
            return
        }
        let popover = NSPopover()
        popover.behavior = .transient
        popover.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua)
        popover.contentViewController = NSHostingController(
            rootView: GroupPopover(
                group: group, theme: theme,
                folder: store.tabs(in: group).first.flatMap { $0.attachedCheckout?.path ?? $0.workingDirectory },
                done: { [weak self] in
                    self?.groupPopover?.close()
                    self?.store.renamingGroupID = nil
                    self?.focusSelectedTerminal()
                }))
        popover.show(relativeTo: chip.rect, of: chip.strip, preferredEdge: chip.strip.isFlipped ? .maxY : .minY)
        groupPopover = popover
    }

    /// An island's chip, as something a popover can point at. The strip
    /// publishes frames top-left; the host is flipped, so that is its space.
    package func chip(of group: TabGroup) -> (strip: NSView, rect: CGRect)? {
        guard let strip = tabBarView, let frame = store.groupChipFrames[group.id] else { return nil }
        var rect = frame
        if !strip.isFlipped { rect.origin.y = strip.bounds.height - frame.maxY }
        return (strip, rect)
    }

    /// The island holds every tab there is, so nothing in the strip says
    /// whether this new tab is one of its own (`NewTabGroup.ask`). The tab
    /// is already open, outside it; this only offers to move it in, and
    /// records the answer so the question is asked once.
    package func askNewTabGroup(for tab: Tab, in group: TabGroup, waiting: Int = 20) {
        guard let theme else { return }
        guard let chip = chip(of: group) else {
            guard waiting > 0 else { return }
            DispatchQueue.main.async { [weak self, weak tab] in
                guard let tab else { return }
                self?.askNewTabGroup(for: tab, in: group, waiting: waiting - 1)
            }
            return
        }
        newTabPopover?.close()
        let popover = NSPopover()
        popover.behavior = .transient
        popover.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua)
        popover.contentViewController = NSHostingController(
            rootView: NewTabPrompt(
                group: group, theme: theme,
                keepOut: { [weak self] in
                    group.takesNewTabs = false
                    self?.newTabPopover?.close()
                    self?.focusSelectedTerminal()
                },
                join: { [weak self, weak tab] in
                    group.takesNewTabs = true
                    if let tab { self?.store.add([tab], to: group) }
                    self?.newTabPopover?.close()
                    self?.focusSelectedTerminal()
                }))
        popover.show(relativeTo: chip.rect, of: chip.strip, preferredEdge: chip.strip.isFlipped ? .maxY : .minY)
        newTabPopover = popover
    }

    /// Group ▸ Add Tab to Group ▸ <name>.
    package func addSelectedTabs(to group: TabGroup) {
        let members = store.multiSelection.isEmpty ? [store.selected].compactMap { $0 } : store.selectedTabs
        store.add(members, to: group)
        store.clearMultiSelection()
    }

    /// Where the tab is, since the strip now shows only the folder's name:
    /// the whole path, readable, and one click to copy it.
    package func addWorkingDirectoryItems(to menu: NSMenu, for tab: Tab) {
        guard let directory = tab.workingDirectory else { return }
        menu.addItem(.separator())
        let shown = (directory as NSString).abbreviatingWithTildeInPath
        let path = NSMenuItem(title: shown, action: nil, keyEquivalent: "")
        path.isEnabled = false
        path.toolTip = directory
        menu.addItem(path)
        menu.addItem(
            ClosureMenuItem("Copy Working Directory") {
                guard let board = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) else { return }
                board.clearContents()
                board.setString(directory, forType: .string)
            })
        menu.addItem(
            ClosureMenuItem("Reveal in Finder") {
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: directory)])
            })
    }

    /// The tab menu's group entries. With tabs ⌘-clicked the wording is
    /// about all of them, as the design has it ("Add 2 Tabs to New Group").
    package func addGroupItems(to menu: NSMenu, for tab: Tab) {
        let members = store.multiSelection.isEmpty ? [tab] : store.selectedTabs
        let n = members.count
        let what = n == 1 ? "Tab" : "\(n) Tabs"
        menu.addItem(
            ClosureMenuItem("Add \(what) to New Group") { [weak self] in
                guard let self else { return }
                if self.store.multiSelection.isEmpty { self.store.select(tab) }
                self.groupSelectedTabs(nil)
            })
        let others = switcherGroups.filter { $0.id != tab.groupID && !$0.isStashed }
        if !others.isEmpty {
            let item = NSMenuItem(title: "Add \(what) to Group", action: nil, keyEquivalent: "")
            let submenu = NSMenu()
            for group in others {
                submenu.addItem(
                    ClosureMenuItem(group.name) { [weak self] in
                        guard let self else { return }
                        if self.store.multiSelection.isEmpty { self.store.select(tab) }
                        self.addSelectedTabs(to: group)
                    })
            }
            item.submenu = submenu
            menu.addItem(item)
        }
        if let group = store.group(of: tab) {
            menu.addItem(ClosureMenuItem("Remove from \(group.name)") { [weak self] in self?.store.removeFromGroup(members) })
        }
    }

    /// An island's menu. AppKit, not SwiftUI's `.contextMenu`: the strip
    /// lives in the title bar, which takes right-clicks first.
    /// The group's menu ▸ Terminal Theme: the window's own, the popular
    /// ten and yours — a checkout told apart at a glance.
    private func themeItem(for group: TabGroup) -> NSMenuItem {
        let item = NSMenuItem(title: "Terminal Theme", action: nil, keyEquivalent: "")
        let themes = NSMenu()
        let same = ClosureMenuItem("Same as the Window") { [weak self] in self?.setTheme(nil, of: group) }
        same.state = group.theme == nil ? .on : .off
        themes.addItem(same)
        themes.addItem(.separator())
        let yours = ThemeCatalog.shared.entries.filter { $0.source == .user }.map(\.theme.name)
        var names = ThemeCatalog.popular + yours
        if let current = group.theme, !names.contains(current) { names.append(current) }
        for name in names where ThemeCatalog.read(name) != nil {
            let entry = ClosureMenuItem(name) { [weak self] in self?.setTheme(name, of: group) }
            entry.state = group.theme == name ? .on : .off
            themes.addItem(entry)
        }
        item.submenu = themes
        return item
    }

    package func menu(for group: TabGroup) -> NSMenu {
        let tabs = store.tabs(in: group)
        let menu = NSMenu()
        menu.addItem(ClosureMenuItem("Rename Group…") { [weak self] in self?.store.renamingGroupID = group.id })
        menu.addItem(ClosureMenuItem("Group Settings…") { [weak self] in self?.showGroupPopover(for: group) })
        let colorItem = NSMenuItem(title: "Color", action: nil, keyEquivalent: "")
        let colors = NSMenu()
        for color in TabColor.allCases {
            let item = ClosureMenuItem(color.name) { group.color = color }
            item.state = group.color == color ? .on : .off
            colors.addItem(item)
        }
        colorItem.submenu = colors
        menu.addItem(colorItem)
        menu.addItem(themeItem(for: group))
        let restore = ClosureMenuItem("Restore on Launch") { group.restoresOnLaunch.toggle() }
        restore.state = group.restoresOnLaunch ? .on : .off
        menu.addItem(restore)
        menu.addItem(.separator())
        menu.addItem(
            ClosureMenuItem(group.isCollapsed ? "Expand Group" : "Collapse Group") { [weak self] in
                self?.toggleGroupCollapsed(group)
            })
        menu.addItem(ClosureMenuItem("New Tab in Group") { [weak self] in self?.newTab(in: group) })
        menu.addItem(ClosureMenuItem("Broadcast Input to Group…") { [weak self] in self?.beginBroadcast(to: group) })
        let mirroring = keyMirror.scope == .group(group.id)
        menu.addItem(
            ClosureMenuItem(mirroring ? "Stop Mirroring Keys" : "Mirror Keys to Group") { [weak self] in
                mirroring ? self?.stopKeyMirror() : self?.beginKeyMirror(.group(group.id))
            })
        let idle = tabs.filter { !$0.activity.isWorking && !$0.isPinned }.count
        if idle > 0 {
            menu.addItem(ClosureMenuItem("Close Idle Tabs (\(idle))") { [weak self] in self?.closeIdleTabs(in: group) })
        }
        menu.addItem(.separator())
        menu.addItem(
            ClosureMenuItem(store.focusedGroupID == group.id ? "Leave Focus" : "Focus on This Group") { [weak self] in
                self?.toggleFocus(on: group)
            })
        menu.addItem(
            ClosureMenuItem(group.isStashed ? "Restore Group" : "Stash Group") { [weak self] in
                group.isStashed == true ? self?.restoreGroup(group) : self?.stashGroup(group)
            })
        menu.addItem(.separator())
        menu.addItem(
            ClosureMenuItem("Move Group to New Window", enabled: !group.isStashed && canMoveToNewWindow(tabs)) { [weak self] in
                self?.moveToNewWindow(group: group)
            })
        menu.addItem(ClosureMenuItem("Ungroup") { [weak self] in self?.store.ungroup(group) })
        menu.addItem(ClosureMenuItem("Close Group (\(tabs.count) tab\(tabs.count == 1 ? "" : "s"))") { [weak self] in self?.closeGroup(group) })
        return menu
    }

    /// ⌃⌘1…9: the nth island in the strip, counting the ones you can see —
    /// a stashed group is not in the strip, so it is not nth.
    @objc package func showGroup(_ sender: Any?) {
        guard let n = (sender as? NSMenuItem)?.tag, n >= 1 else { return }
        let islands = store.groups.filter { !$0.isStashed }
        guard islands.count >= n else { return }
        let group = islands[n - 1]
        if group.isCollapsed { store.setCollapsed(group, false) }
        selectGroup(group)
    }

    package func selectGroup(_ group: TabGroup) {
        guard let first = store.tabs(in: group).first else { return }
        store.select(first)
        focusSelectedTerminal()
    }

    package func toggleGroupCollapsed(_ group: TabGroup) {
        store.setCollapsed(group, !group.isCollapsed)
        if group.isCollapsed { peekGroup(nil) }
    }

    /// A new tab inside the island, after its last one — the island's own
    /// + and its menu. The one way to say "in this group" outright, so it
    /// is the one place that doesn't ask (`NewTabGroup`).
    package func newTab(in group: TabGroup) {
        guard let last = store.tabs(in: group).last else { return }
        newTab(from: last.terminal, joining: group.id)
    }

    // MARK: Closing

    package func closeGroup(_ group: TabGroup) {
        closeTabs(store.tabs(in: group))
    }

    /// Everything in the island that isn't working — the design's
    /// "Close Idle Tabs (1)".
    package func closeIdleTabs(in group: TabGroup) {
        closeTabs(store.tabs(in: group).filter { !$0.activity.isWorking && !$0.isPinned })
    }

    // MARK: Stash

    /// ⌃⌘S: the island leaves the strip, its processes untouched.
    @objc package func stashSelectedGroup(_ sender: Any?) {
        guard let group = store.selected.flatMap({ store.group(of: $0) }) else { return }
        stashGroup(group)
    }

    package func stashGroup(_ group: TabGroup) {
        // Its panes stop rendering while it is away; the ptys carry on, so an
        // agent in there keeps working and still raises its flags.
        store.tabs(in: group).flatMap(\.terminals).forEach { $0.setVisible(false) }
        store.stash(group)
        applyTabVisibility()
        focusSelectedTerminal()
    }

    package func restoreGroup(_ group: TabGroup) {
        store.restore(group)
        applyTabVisibility()
        focusSelectedTerminal()
    }

    // MARK: Focus

    /// ⌃⌘F: only this island is in the strip. Again, or Esc, leaves it.
    @objc package func toggleFocusedGroup(_ sender: Any?) {
        guard let group = store.focusedGroup ?? store.selected.flatMap({ store.group(of: $0) }) else { return }
        toggleFocus(on: group)
    }

    package func toggleFocus(on group: TabGroup) {
        let leaving = store.focusedGroupID == group.id
        store.setFocused(leaving ? nil : group)
        if leaving { summarizeHeldNotices() } else { focus.begin(group.id) }
        updateGroupBars()
        applyTabVisibility()
        focusSelectedTerminal()
    }

    // MARK: Broadcast

    /// ⌥⌘I: one line typed into every tab of the island at once.
    @objc package func broadcastToGroup(_ sender: Any?) {
        guard let group = store.selected.flatMap({ store.group(of: $0) }) else { return }
        beginBroadcast(to: group)
    }

    package func beginBroadcast(to group: TabGroup) {
        broadcast.members = { [weak self] group in self?.store.tabs(in: group) ?? [] }
        broadcast.hold = { tab in Self.broadcastHold(tab) }
        broadcast.begin(group: group, tabs: store.tabs(in: group))
        updateGroupBars()
        focusBroadcastField()
    }

    /// The bars take room only while one of them is on.
    package func updateGroupBars() {
        groupBars?.isHidden = !(broadcast.isOpen || focus.isFocusing || keyMirror.isOn)
    }

    /// Why a broadcast leaves `tab` out (TERM-G1): its focused pane
    /// suspended or pinned to production, a question on its screen —
    /// terraform's or its agent's.
    package static func broadcastHold(_ tab: Tab) -> BroadcastModel.Held? {
        let pane = tab.terminal
        if pane.inputLocked { return .locked }
        if pane.isSuspended { return .suspended }
        if tab.terraformAsk != nil { return .terraform }
        if tab.activity.mark == .waiting { return .asking }
        if let pin = pane.kubePin, pin.isProduction { return .production(context: pin.context) }
        return nil
    }

    /// Why Mirror Keys leaves `pane` out (TERM-N8): broadcast's guard, a
    /// pane at a time — its own lock, suspension and production pin (a
    /// Kubernetes context, or a terraform running on a production root),
    /// a terraform question on its screen or its tab's, and its tab's
    /// agent asking when it is the asking pane or one an agent runs in.
    package static func mirrorHold(_ pane: TerminalView, in tab: Tab) -> BroadcastModel.Held? {
        if pane.inputLocked { return .locked }
        if pane.isSuspended { return .suspended }
        if let pin = pane.kubePin, pin.isProduction { return .production(context: pin.context) }
        if let warning = TerraformPaneMonitor.shared.warnings[pane.processTag], warning.isProduction {
            return .production(context: "terraform " + warning.root)
        }
        if tab.terraformAsk != nil || TerraformPaneMonitor.shared.asks[pane.processTag] != nil { return .terraform }
        if tab.activity.mark == .waiting, tab.askingTerminal === pane || tab.resume(of: pane) != nil || tab.terminals.count == 1 {
            return .asking
        }
        return nil
    }

    // MARK: Mirror Keys

    /// Panes ▸ Mirror Keys (TERM-N8): on for the selected tab's panes when
    /// it is split, else for its island; off when on.
    @objc package func toggleKeyMirror(_ sender: Any?) {
        if keyMirror.isOn { return stopKeyMirror() }
        guard let tab = store.selected else { return }
        if tab.isSplit {
            beginKeyMirror(.tab(tab.id))
        } else if let group = store.group(of: tab) {
            beginKeyMirror(.group(group.id))
        } else {
            blocks(of: tab.terminal).say("Mirror Keys needs a split tab or a group of tabs", done: false)
        }
    }

    /// Mirror Keys on for `scope`, its panes framed and the bar saying
    /// where keys go and which panes are held.
    package func beginKeyMirror(_ scope: KeyMirrorModel.Scope) {
        keyMirror.members = { [weak self] scope in self?.keyMirrorMembers(scope) }
        keyMirror.hold = { pane, tab in Self.mirrorHold(pane, in: tab) }
        keyMirror.onChange = { [weak self] panes in self?.keyMirrorChanged(panes) }
        let name: String
        switch scope {
        case .tab(let id): name = store.tabs.first { $0.id == id }?.title ?? "this tab"
        case .group(let id): name = store.groups.first { $0.id == id }?.name ?? "the group"
        }
        if !keyMirror.begin(scope, name: name), let tab = store.selected {
            blocks(of: tab.terminal).say("Mirror Keys needs two panes to mirror between", done: false)
        }
        updateGroupBars()
    }

    package func stopKeyMirror() {
        keyMirror.stop()
        updateGroupBars()
    }

    /// The scope's panes: a tab's every pane, an island's tabs' focused
    /// ones. Nil once the tab or island is gone.
    private func keyMirrorMembers(_ scope: KeyMirrorModel.Scope) -> [KeyMirrorModel.Member]? {
        switch scope {
        case .tab(let id):
            guard let tab = store.tabs.first(where: { $0.id == id }) else { return nil }
            return tab.terminals.map { pane in
                KeyMirrorModel.Member(pane: pane, tab: tab, title: pane.title.map(Tab.shortened).flatMap { $0.isEmpty ? nil : $0 } ?? tab.title)
            }
        case .group(let id):
            guard let group = store.groups.first(where: { $0.id == id }) else { return nil }
            let tabs = store.tabs(in: group)
            return tabs.isEmpty ? nil : tabs.map { KeyMirrorModel.Member(pane: $0.terminal, tab: $0, title: $0.title) }
        }
    }

    /// The panes framed or unframed: their tabs' headers and hosts.
    private func keyMirrorChanged(_ panes: [TerminalView]) {
        for pane in panes {
            guard let tab = tab(containing: pane) else { continue }
            tab.objectWillChange.send()
            host(of: tab)?.needsLayout = true
        }
    }

    /// The bar's Include…: a production context's panes in this broadcast,
    /// its name typed first.
    package func includeBroadcastProduction(_ context: String) {
        guard let window else { return }
        let confirmation = WriteConfirmation(
            title: "Broadcast into production too?", scope: WriteConfirmation.productionMark + context, production: true,
            detail: "Every line you send goes to this island's panes pinned to \(context), with a Return after it.", button: "Include",
            typedName: context, critical: true)
        Task { @MainActor [weak self] in
            guard let typed = await confirmation.ask(on: window), typed == context else { return }
            self?.broadcast.includeProduction(context)
        }
    }

    package func stopBroadcast() {
        broadcast.stop()
        updateGroupBars()
        focusSelectedTerminal()
    }

    /// The bar's field, once SwiftUI has laid it out — as the palette's is.
    package func focusBroadcastField() {
        DispatchQueue.main.async { [weak self] in
            guard let bars = self?.groupBars, let field = TerminalWindowController.firstTextField(in: bars) else { return }
            self?.window?.makeFirstResponder(field)
        }
    }

    // MARK: Notices while focusing

    /// Every attention notice goes through here: while focusing on one
    /// island, another group's tab waits — unless its agent is blocked.
    /// `note` and `mark`: a notice that isn't the tab's own mark (a cluster
    /// failure under an agent's waiting mark).
    /// Every kind of mark told here raises T1 too (onboarding D-6(1)):
    /// the notice the first launch holds its question for is never one
    /// with no T1 to ask it.
    package func notifyUnlessHeld(_ tab: Tab, note: String? = nil, mark: TabActivity.Mark? = nil) {
        // Closed a moment ago: its marks are kept for Reopen, nothing said.
        guard !store.isClosing(tab) else { return }
        // Mute Tab: marked, never told — nor held for the summary.
        guard !tab.isMuted else { return }
        noteMarkRaised(on: tab)
        let name = store.group(of: tab)?.name ?? "Ungrouped"
        guard focus.shouldNotify(tab: tab, groupName: name, note: note, mark: mark) else { return }
        // VoiceOver hears it too, app in front or not (A11Y-G4): only
        // "needs you" and "failed", in words the strip already shows.
        Announcer.shared.announceMark(on: tab, mark: mark)
        // The tab's own mark: its notification answers the agent where the
        // Inbox would (AGT-U9, D-12 (b)).
        let answers = note == nil && !NSApp.isActive ? notificationAnswers(for: tab) : nil
        AttentionNotifier.notify(tab: tab, note: note, mark: mark, answers: answers, body: answers.map { notificationBody(for: tab, $0) })
        // In front, the system says nothing: a notice in the window does (AGT-U9).
        noticeInApp(tab, note: note, mark: mark)
    }

    package func leaveFocus() {
        guard let group = store.focusedGroup else { return }
        toggleFocus(on: group)
    }

    /// Focus left by anything but ⌃⌘F — `TabStore.reveal` bringing in a tab
    /// of another island, a loose one, Tab Peek's choice: the window's
    /// focus ends with it (held notices summarized, the bar hidden), so the
    /// strip and what is held never disagree.
    package func wireGroupFocus() {
        // At once, by the emitted value (the store's still says the old
        // one): a focus begun right after must not find these held.
        store.$focusedGroupID
            .filter { $0 == nil }
            .sink { [weak self] _ in
                guard let self, self.focus.isFocusing else { return }
                self.summarizeHeldNotices()
                self.updateGroupBars()
            }
            .store(in: &cancellables)
    }

    /// Leaving focus: one line for everything that waited.
    package func summarizeHeldNotices() {
        let held = focus.end()
        guard !held.isEmpty else { return }
        AttentionNotifier.summarize(held)
    }

    // MARK: The switcher

    /// ⌃⌘G: the islands and their tabs; again, or Esc, closes it.
    @objc package func showGroupSwitcher(_ sender: Any?) {
        guard let switcherView else { return }
        if !switcherView.isHidden { return hideGroupSwitcher() }
        guard !store.groups.isEmpty else { return }
        store.switcherQuery = ""
        store.switcherTab = nil
        store.switcherHighlight = store.selected.flatMap { $0.groupID } ?? store.groups.first?.id
        switcherView.isHidden = false
        switcherView.superview?.addSubview(switcherView, positioned: .above, relativeTo: nil)
        window?.makeFirstResponder(switcherView)
    }

    package func hideGroupSwitcher() {
        guard switcherView?.isHidden == false else { return }
        switcherView?.isHidden = true
        focusSelectedTerminal()
    }

    /// The switcher's own keys: the arrows walk the islands, → into the
    /// highlighted one's tabs and ← back out; typing filters them, ⌫ takes
    /// a character off (GRP-U1); ↩ switches, ⌥↩ moves the current tab into
    /// the highlighted group.
    package func handleSwitcher(key event: NSEvent) -> Bool {
        let shown = switcherGroups
        let current = shown.firstIndex { $0.id == store.switcherHighlight } ?? 0
        let tabs = shown.indices.contains(current) ? switcherTabs(of: shown[current]) : []
        let inTabs = store.switcherTab.flatMap { id in tabs.firstIndex { $0.id == id } }
        switch Int(event.keyCode) {
        case 125, 126:  // down, up
            let step = event.keyCode == 125 ? 1 : -1
            if let inTabs {
                store.switcherTab = tabs[max(0, min(inTabs + step, tabs.count - 1))].id
            } else if !shown.isEmpty {
                store.switcherHighlight = shown[max(0, min(current + step, shown.count - 1))].id
            }
            return true
        case 124:  // right: into the island's tabs, the selected one if it is there
            guard inTabs == nil, let first = tabs.first else { return true }
            store.switcherTab = tabs.first { $0.id == store.selectedID }?.id ?? first.id
            return true
        case 123:  // left: back to the islands
            store.switcherTab = nil
            return true
        case 36, 76:  // return, enter
            if let inTabs { chooseGroupTab(tabs[inTabs]); return true }
            guard shown.indices.contains(current) else { return true }
            let group = shown[current]
            if event.modifierFlags.contains(.option) { moveSelectedTab(to: group) } else { chooseGroup(group) }
            return true
        default:
            let modifiers = !event.modifierFlags.intersection([.command, .control]).isEmpty
            guard
                let query = GroupSwitcherFilter.query(
                    store.switcherQuery, typing: event.characters, delete: event.keyCode == 51, modifiers: modifiers)
            else { return event.keyCode == 51 }
            setSwitcherQuery(query)
            return true
        }
    }

    /// The filter changed: back on the islands, the first one left highlighted.
    package func setSwitcherQuery(_ query: String) {
        store.switcherQuery = query
        store.switcherTab = nil
        let shown = switcherGroups
        if !shown.contains(where: { $0.id == store.switcherHighlight }) { store.switcherHighlight = shown.first?.id }
    }

    /// Esc: the filter cleared first, then the switcher closed.
    package func escapeGroupSwitcher() {
        if !store.switcherQuery.isEmpty { return setSwitcherQuery("") }
        hideGroupSwitcher()
    }

    /// The islands the switcher lists: strip order, stashed last, filtered by what was typed.
    package var switcherGroups: [TabGroup] {
        GroupSwitcherFilter.groups(GroupSwitcherFilter.order(store), tabs: { self.store.tabs(in: $0) }, query: store.switcherQuery)
    }

    /// An island's tabs as the switcher's tab column lists them.
    package func switcherTabs(of group: TabGroup) -> [Tab] {
        GroupSwitcherFilter.tabs(of: group, store.tabs(in: group), query: store.switcherQuery)
    }

    package func chooseGroup(_ group: TabGroup) {
        hideGroupSwitcher()
        if group.isStashed { restoreGroup(group) } else { selectGroup(group) }
    }

    package func chooseGroupTab(_ tab: Tab) {
        hideGroupSwitcher()
        store.select(tab)
        focusSelectedTerminal()
    }

    /// ⌥↩ in the switcher: the tab you were on joins that island.
    package func moveSelectedTab(to group: TabGroup) {
        guard let tab = store.selected else { return }
        store.add([tab], to: group)
        hideGroupSwitcher()
        focusSelectedTerminal()
    }

    // MARK: Peeking into a collapsed island

    /// Hovering a collapsed chip: its terminals as a live row (TabPeek).
    package func peekGroup(_ group: TabGroup?) {
        guard let group, group.isCollapsed else { return peek.peekGroup(nil) }
        peek.peekGroup(store.tabs(in: group))
    }
}
