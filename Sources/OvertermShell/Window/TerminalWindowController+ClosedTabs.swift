import AppKit

/// Reopen Closed Tab (TERM-G4): the last tabs closed in this window. One
/// still running out its grace (`+CloseGrace`) comes back as it was; after
/// that, each is a new shell in its old folders with its text printed again
/// — nothing that ran in it comes back, and the line under the text says so.
extension TerminalWindowController {
    /// What `tab` leaves to reopen, taken as it closes. Not while the
    /// window or the app is going: nothing is left to reopen into.
    package func rememberClosed(_ tab: Tab) {
        guard let closed = closedTab(tab) else { return }
        closedTabs.push(closed)
    }

    /// The tab as the session saves it, each pane's text by its token:
    /// shells' only, never a pane that printed Terraform's secrets, no
    /// agent to resume.
    package func closedTab(_ tab: Tab) -> ClosedTab? {
        let closing = store.closing.first { $0.tab === tab }
        guard closing != nil || store.tabs.contains(where: { $0 === tab }) else { return nil }
        let panes = tab.terminals
        var texts: [String?] = []
        for pane in panes {
            let keeps = ClosedTab.keepsText(agent: tab.agent != nil || tab.resume(of: pane) != nil, terraformSensitive: terraformSensitive(pane))
            let text = keeps ? Self.savedText(of: pane).map { Scrollback.trimmed($0, keeping: Settings.shared.scrollbackLines) } : nil
            texts.append(text?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false ? text : nil)
        }
        func token(_ pane: TerminalView) -> String? {
            guard let i = panes.firstIndex(where: { $0 === pane }), texts[i] != nil else { return nil }
            return ClosedTab.token(i)
        }
        let pages = browserPages(of: tab)
        let state = SessionState.TabState(
            workingDirectory: tab.workingDirectory, customTitle: tab.customTitle, color: tab.color?.rawValue,
            isPinned: tab.isPinned, attachedCheckout: tab.attachedCheckout?.path,
            panes: tab.isSplit ? SessionState.PaneLayout(tab.splits, directory: \.workingDirectory, scrollback: token) : nil,
            focusedPane: tab.isSplit ? panes.firstIndex { $0 === tab.terminal } : nil,
            scrollback: tab.isSplit ? nil : token(tab.terminal),
            browserURL: pages.map { $0.urls[$0.active].absoluteString },
            browserPages: pages?.urls.map(\.absoluteString), browserPage: pages?.active,
            kubeContext: tab.isSplit ? nil : Self.savedKubePin(tab.terminal),
            paneKubeContexts: tab.isSplit && panes.contains { Self.savedKubePin($0) != nil } ? panes.map(Self.savedKubePin) : nil,
            browserMarks: pages?.savedMarks, paneNames: Self.savedPaneNames(tab), isMuted: tab.isMuted ? true : nil,
            paneStartedByAgent: Self.savedStartedByAgent(tab))
        let index = store.index(of: tab)
        let before = closing?.after ?? index.flatMap { $0 > 0 ? store.tabs[$0 - 1].id : nil }
        return ClosedTab(state: state, texts: texts, groupID: tab.groupID, after: before, title: tab.title)
    }

    @objc package func reopenClosedTab(_ sender: Any?) {
        guard reopenLastClosedTab() != nil else { return NSSound.beep() }
    }

    /// The newest closed tab opened again, beside the tab it followed and
    /// in its island while that is open and showing. One still in its grace
    /// first: that is the same tab, running.
    @discardableResult
    package func reopenLastClosedTab() -> Tab? {
        if let running = store.closing.last { return bringBack(running.id) }
        guard let closed = closedTabs.pop() else { return nil }
        let state = closed.resolved { Scrollback.save($0, keeping: Settings.shared.scrollbackLines) }
        let group = closed.groupID.flatMap { store.group($0) }.flatMap { $0.isStashed || $0.isCollapsed ? nil : $0 }
        let anchor = closed.after.flatMap { id in store.tabs.first { $0.id == id } }
        let kube = state.hasKubeContext ? Self.kubernetesRestoreList() : nil
        var lost: [KubeTerminalLost] = []
        let tab = rebuildTab(
            state, island: group?.id, after: anchor ?? store.tabs.last, resumesAgents: false, kube: kube, lost: &lost,
            note: Scrollback.reopenedNote)
        if kube != nil { followKubernetesPins() }
        if let first = lost.first { kubernetesPage.terminalProblem = first.help }
        if let tab {
            store.select(tab)
            window?.makeFirstResponder(tab.terminal)
        }
        return tab
    }
}
