import AppKit

/// A closed tab's programs kept for a short grace (docs/design/keepalive/
/// design.md, 4): `withdraw` takes the tab out of the window at once,
/// `endClosing` ends it — when its clock is out, on End Now, or when the
/// window or the app goes — and `bringBack` puts it back as it was.
extension TerminalWindowController {
    /// The grace a close of `tabs` gives: Settings ▸ General's seconds; none
    /// when nothing would be left, since the window closes then.
    package func closeGrace(for tabs: [Tab]) -> Int {
        let left = store.tabs.contains { tab in !tabs.contains { $0 === tab } }
        return left ? Settings.shared.closeGrace : 0
    }

    package static func isBusy(_ tab: Tab) -> Bool { tab.terminals.contains { $0.needsConfirmClose } }

    /// The close sheet's Close Tab: what runs something keeps running for
    /// `seconds`, the rest ends now. The survivors ticked are stopped, and
    /// the others kept, when the tab they belong to ends.
    package func close(_ tabs: [Tab], grace seconds: Int, survivors boxes: [(NSButton, ActivitySurvivors.Survivor)]) {
        let closing = tabs.filter { tab in store.tabs.contains { $0 === tab } }
        let kept = seconds > 0 && closing.count < store.tabs.count ? Array(closing.filter(Self.isBusy).suffix(CloseGrace.limit)) : []
        var rest = boxes
        var answers: [Tab.ID: [(NSButton, ActivitySurvivors.Survivor)]] = [:]
        if let snapshot = ActivityMonitor.shared.snapshot {
            for tab in kept {
                let own = Set(Self.survivors(of: tab.terminals, in: snapshot).all.map(\.identity))
                answers[tab.id] = rest.filter { own.contains($0.1.identity) }
                rest.removeAll { own.contains($0.1.identity) }
            }
        }
        // One no tab can be named for waits for the last that ends.
        if let last = kept.last {
            answers[last.id, default: []] += rest
            rest = []
        }
        for tab in closing {
            if kept.contains(where: { $0 === tab }) {
                withdraw(tab, for: seconds, survivors: answers[tab.id] ?? [])
            } else {
                closeTabsWithoutAsking([tab])
            }
        }
        settleSurvivors(rest)
    }

    /// `tab` out of the strip and the body, nothing in it ended. Its marks
    /// go on being kept, its notices not shown, and its agent keeps its
    /// tools — but what it asks to change is refused (`MCPApprovals`).
    package func withdraw(_ tab: Tab, for seconds: Int, survivors boxes: [(NSButton, ActivitySurvivors.Survivor)] = []) {
        guard let index = store.index(of: tab) else { return }
        while store.closing.count >= CloseGrace.limit { endClosing(store.closing[0]) }
        let group = store.group(of: tab)
        var entry = ClosingTab(
            tab: tab, clock: GraceClock(seconds: seconds), after: index > 0 ? store.tabs[index - 1].id : nil,
            island: group.flatMap { store.tabs(in: $0).count == 1 ? $0 : nil })
        entry.stop = boxes.filter { $0.0.state == .on }.map { ActivitySignalTarget($0.1.identity, path: $0.1.path) }
        entry.keep = Set(boxes.filter { $0.0.state != .on }.map(\.1.identity))
        AttentionNotifier.withdraw(tab: tab)
        focus.forget(tab.id)
        broadcast.forget(tab)
        if let workspace = browserWorkspaces[tab.id] {
            // Its kept pages are the window's: they stay, in another tab's browser.
            rehomeKeptPages(from: workspace, leaving: tab)
            if browser?.workspace === workspace { browser?.show(nil, ports: []) }
            workspace.setMediaSuspended(true)
        }
        host(of: tab)?.setVisible(false)
        // The keyboard first: a hidden view that has it makes AppKit walk
        // the whole window for the next one.
        if let responder = window?.firstResponder as? NSView, tab.terminals.contains(where: { responder.isDescendant(of: $0) }) {
            window?.makeFirstResponder(nil)
        }
        for pane in tab.terminals {
            pane.setVisible(false)
            pane.removeFromSuperview()
        }
        removeHost(of: tab)
        store.withdraw(entry)
        MCPApprovals.shared.closed(panes: Set(tab.terminals.map(\.processTag)))
        stripChanged()
        followGrace()
    }

    /// A closing tab ended: all that closing it at once does, and the
    /// sheet's answers about what outlives it.
    package func endClosing(_ entry: ClosingTab) {
        guard store.isClosing(entry.tab) else { return }
        rememberClosed(entry.tab)
        forgetBrowser(of: entry.tab)
        endPanes(of: entry.tab)
        store.leaveClosing(entry.id)
        settle(entry)
        followGrace()
    }

    private func settle(_ entry: ClosingTab) {
        LeftBehindLedger.shared.keep(Array(entry.keep))
        // Each picked alone, as `settleSurvivors` does.
        if !entry.stop.isEmpty { leftBehindStop(entry.stop, pick: .picked) }
    }

    /// The window goes: what its closing tabs' sheets answered is done now.
    package func settleClosingAnswers() { store.closing.forEach(settle) }

    /// A question asked again of what outlives a closing tab starts from
    /// what its close sheet was answered.
    package static func tick(_ boxes: [(NSButton, ActivitySurvivors.Survivor)], as closing: [ClosingTab]) {
        let ticked = Set(closing.flatMap { $0.stop.map(\.identity) })
        for (box, survivor) in boxes where ticked.contains(survivor.identity) { box.state = .on }
    }

    /// `worktree` is going: a tab closed in it a moment ago has no grace.
    /// One where a terraform write began comes back, and holds the removal.
    package func endClosing(in worktree: Worktree) {
        for entry in store.closing where isIn(worktree, entry.tab) {
            if terraformWrites(tabs: [entry.tab], path: .tabs).isEmpty { endClosing(entry) } else { bringBack(entry.id, selecting: false) }
        }
    }

    /// End Now, from the chip's list: a terraform write begun in it since
    /// asks first, as any close does (4.8).
    package func endClosingNow(_ id: Tab.ID) {
        guard let entry = store.closing.first(where: { $0.id == id }) else { return }
        if terraformCloseGuard(tabs: [entry.tab], path: .tabs, proceed: { [weak self] in self?.endClosing(entry) }) { return }
        endClosing(entry)
    }

    /// The same tab back where it was: its processes, scrollback, splits,
    /// pages and island. The island gone meanwhile, it is a loose tab.
    @discardableResult
    package func bringBack(_ id: Tab.ID, selecting: Bool = true) -> Tab? {
        guard let entry = store.closing.first(where: { $0.id == id }) else { return nil }
        let tab = entry.tab
        if let island = entry.island, store.group(island.id) == nil, !island.isStashed, !island.isCollapsed { store.groups.append(island) }
        if let group = tab.groupID.flatMap({ store.group($0) }), !group.isStashed, !group.isCollapsed {
            tab.groupID = group.id
        } else {
            tab.groupID = nil
        }
        installHost(for: tab)
        let anchor = entry.after.flatMap { id in store.tabs.first { $0.id == id } }
        let selected = store.selected
        store.leaveClosing(entry.id)
        store.insert(tab, after: anchor ?? store.tabs.last, joining: tab.groupID)
        if entry.after == nil {
            store.move(tab, by: -store.tabs.count)
            store.normalize()
        }
        if !selecting, let selected {
            store.select(selected)
            applyTabVisibility()
        }
        browserWorkspaces[tab.id]?.setMediaSuspended(false)
        if tab.terminals.contains(where: { $0.kubePin != nil }) { followKubernetesPins() }
        stripChanged()
        followGrace()
        drainPromptQueues()
        if selecting { window?.makeFirstResponder(tab.terminal) }
        return tab
    }

    /// The closing tabs of a window that goes because its last tabs moved
    /// to `target`: they go there too, their clocks as they were.
    package func handClosing(to target: TerminalWindowController) {
        for entry in store.closing {
            let tab = entry.tab
            for pane in tab.terminals {
                let key = ObjectIdentifier(pane)
                if let ledger = paneBlocks.removeValue(forKey: key) { target.paneBlocks[key] = ledger }
                target.wire(pane, in: tab)
            }
            if let workspace = browserWorkspaces.removeValue(forKey: tab.id) { target.browserWorkspaces[tab.id] = workspace }
            if let pages = pendingBrowserPages.removeValue(forKey: tab.id) { target.pendingBrowserPages[tab.id] = pages }
            store.leaveClosing(entry.id)
            while target.store.closing.count >= CloseGrace.limit { target.endClosing(target.store.closing[0]) }
            target.store.adoptClosing(entry)
        }
        followGrace()
        target.followGrace()
    }

    /// One timer for the clock that runs out first. It fires on the uptime
    /// clock as `GraceClock` counts, and looks again rather than trust it.
    package func followGrace() {
        graceTimer?.invalidate()
        graceTimer = nil
        guard let left = store.closing.map({ $0.clock.left() }).min() else { return }
        let timer = Timer(timeInterval: max(left, 0.05), repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.graceDue() }
        }
        RunLoop.main.add(timer, forMode: .common)
        graceTimer = timer
    }

    private func graceDue() {
        for entry in store.closing where entry.clock.isOver() {
            // Begun after the close, a terraform write isn't cut off unasked:
            // that can leave a state locked. The tab comes back and says so.
            if terraformWrites(tabs: [entry.tab], path: .tabs).isEmpty {
                endClosing(entry)
            } else {
                bringBack(entry.id, selecting: false)
                tell("“\(entry.tab.title)” is back", "Terraform is changing something in it: ending it now could leave its state locked. Close it once that is done.")
            }
        }
        followGrace()
    }

    /// What follows the strip losing or gaining a tab.
    private func stripChanged() {
        keyMirror.refresh()
        updateGroupBars()
        updateAttentionBadge()
        peek.relayout()
        ActivityMonitor.shared.contextChanged()
    }
}
