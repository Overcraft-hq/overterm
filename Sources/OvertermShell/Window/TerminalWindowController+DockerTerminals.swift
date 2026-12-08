import AppKit

/// The Docker page's container shells (`DockerTerminals`): surfaces in no
/// tab of the strip, made here as a tab's pane is, counted by the census
/// as panes of their own, asked about when the window or the app closes.
extension TerminalWindowController {
    /// A surface for the page's Terminal tab: a pane's — its tag, its run's
    /// marker, its MCP token — its shell in the home folder, `command`
    /// typed into it. Nil when libghostty made none.
    package func makeDockerTerminal(_ command: String) -> TerminalView? {
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let terminal = TerminalView(initialInput: command + "\n", fontSize: fontSize)
        guard terminal.surface != nil else {
            terminal.close()
            return nil
        }
        // ⌘F has no bar to show on the page: nothing searched unseen.
        terminal.onSearchRequest = { _ in NSSound.beep() }
        return terminal
    }

    /// Move to a Tab: the live surface becomes a tab's pane, the page
    /// stepping aside for it.
    package func adoptDockerTerminal(_ terminal: TerminalView) {
        terminal.onSearchRequest = nil
        terminal.setVisible(true)
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        addTab(terminal, .here, after: store.selected)
        window?.makeFirstResponder(terminal)
    }

    /// The census hears of the page's shells as of tabs' panes; a closed
    /// one is remembered by Left Behind as a closed pane is.
    package func wireDockerTerminals() {
        dockerPage.terminals.changed = { ActivityMonitor.shared.contextChanged() }
        dockerPage.terminals.retired = { [weak self] entry in self?.retireDockerTerminal(entry) }
    }

    /// What the census calls one: its tab's title, were it a tab.
    package nonisolated static func dockerTerminalTitle(_ name: String) -> String { "Docker shell: \(name)" }

    /// The page's shells as the census's panes, under each one's own id.
    package func dockerTerminalPanes(surfaces: SurfaceProcesses = .shared) -> [ActivityContext.Pane] {
        dockerPage.terminals.shells.values.sorted { $0.name < $1.name }.map { entry in
            let pane = entry.terminal
            let login = surfaces.login(of: pane)
            if login != nil { pane.readTerminalDeviceOncePaired() }
            return ActivityContext.Pane(
                tag: pane.processTag, tab: entry.id, window: window?.windowNumber, login: login, terminal: pane.terminalDevice,
                title: ActivityText.title(Self.dockerTerminalTitle(entry.name)))
        }
    }

    private func retireDockerTerminal(_ entry: DockerTerminal) {
        let tag = entry.terminal.processTag
        MCPCallLog.shared.forget(pane: tag)
        MCPToolListings.shared.forget(pane: tag)
        AgentToolGate.shared.forget(pane: tag)
        LeftBehindLedger.shared.retire(
            ActivityContext.Pane(tag: tag, tab: entry.id, window: window?.windowNumber, title: ActivityText.title(Self.dockerTerminalTitle(entry.name))))
    }
}
