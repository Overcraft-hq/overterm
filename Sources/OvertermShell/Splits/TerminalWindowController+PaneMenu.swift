import AppKit

/// A terminal pane's right-click menu (TERM-U1): what the Edit, View and
/// Panes menus and the pane's header already do, for the pane under the
/// pointer. Only commands that exist elsewhere; nothing of its own.
package enum PaneMenu {
    package enum Command: Equatable {
        case copy, paste, selectAll
        case askAgent, copyLastOutput, rerun, commands, openOutput, saveOutput, search
        case splitRight, splitDown, splitBestFit, zoom, rename, clear
        case suspend, resume, lockInput, unlockInput, tabInfo, closePane
    }

    /// What the menu is made from, read as it opens.
    package struct State: Equatable {
        package var hasSelection: Bool
        package var hasLastCommand: Bool
        package var isSplit: Bool
        package var isZoomed: Bool
        package var isSuspended: Bool
        /// Locked by hand against typing (TERM-N3): what would type is greyed.
        package var isLocked: Bool

        package init(hasSelection: Bool, hasLastCommand: Bool, isSplit: Bool, isZoomed: Bool, isSuspended: Bool, isLocked: Bool = false) {
            self.hasSelection = hasSelection
            self.hasLastCommand = hasLastCommand
            self.isSplit = isSplit
            self.isZoomed = isZoomed
            self.isSuspended = isSuspended
            self.isLocked = isLocked
        }
    }

    package struct Entry: Equatable {
        package let command: Command
        package let title: String
        package let enabled: Bool
    }

    /// The entries in groups, each group a run between separators. A
    /// command that can't be done now is greyed, never left out — the menu
    /// keeps its shape.
    package static func groups(_ state: State) -> [[Entry]] {
        [
            [
                Entry(command: .copy, title: "Copy", enabled: state.hasSelection),
                Entry(command: .paste, title: "Paste", enabled: !state.isLocked),
                Entry(command: .selectAll, title: "Select All", enabled: true),
            ],
            [
                Entry(command: .askAgent, title: "Ask an Agent About the Selection…", enabled: state.hasSelection),
                Entry(command: .copyLastOutput, title: "Copy the Last Command's Output", enabled: state.hasLastCommand),
                Entry(command: .rerun, title: "Run the Last Command Again", enabled: state.hasLastCommand && !state.isLocked),
                Entry(command: .commands, title: "Commands Run in This Pane…", enabled: state.hasLastCommand),
                Entry(command: .openOutput, title: "Open Output in Editor", enabled: true),
                Entry(command: .saveOutput, title: "Save Output As…", enabled: true),
                Entry(command: .search, title: "Search Terminal & Files…", enabled: true),
            ],
            [
                Entry(command: .splitRight, title: "Split Right", enabled: true),
                Entry(command: .splitDown, title: "Split Down", enabled: true),
                Entry(command: .splitBestFit, title: "Split Best Fit", enabled: true),
                Entry(command: .zoom, title: state.isZoomed ? "Unzoom Pane" : "Zoom Pane", enabled: state.isSplit),
                Entry(command: .rename, title: "Rename Pane…", enabled: true),
                Entry(command: .clear, title: "Clear the Screen", enabled: !state.isLocked),
            ],
            [
                state.isSuspended
                    ? Entry(command: .resume, title: "Resume Tab", enabled: true)
                    : Entry(command: .suspend, title: "Suspend Tab", enabled: true),
                state.isLocked
                    ? Entry(command: .unlockInput, title: "Unlock Pane Input", enabled: true)
                    : Entry(command: .lockInput, title: "Lock Pane Input", enabled: true),
                Entry(command: .tabInfo, title: "Tab Info", enabled: true),
            ],
            [Entry(command: .closePane, title: state.isSplit ? "Close Pane" : "Close Tab", enabled: true)],
        ]
    }

    /// The titles as the menu shows them, a separator as "—", a greyed one
    /// in brackets — what the tests read.
    package static func titles(_ state: State) -> [String] {
        groups(state).enumerated().flatMap { index, group in
            (index > 0 ? ["—"] : []) + group.map { $0.enabled ? $0.title : "(\($0.title))" }
        }
    }
}

extension TerminalWindowController {
    /// Every window's panes ask their own window's controller.
    package static func installPaneMenu() {
        TerminalView.contextMenu = { pane in
            (pane.window?.windowController as? TerminalWindowController)?.paneMenu(for: pane)
        }
    }

    package func paneMenuState(for pane: TerminalView) -> PaneMenu.State? {
        guard let tab = tab(containing: pane) else { return nil }
        return PaneMenu.State(
            hasSelection: pane.hasSelection,
            hasLastCommand: blocks(of: pane).ledger.lastFinished != nil,
            isSplit: tab.isSplit,
            isZoomed: tab.zoomed != nil,
            isSuspended: tab.isSuspended,
            isLocked: pane.inputLocked)
    }

    /// The menu for `pane`. The pane takes the keyboard first, as a press
    /// on it does, so what the menu runs acts on it.
    package func paneMenu(for pane: TerminalView) -> NSMenu? {
        guard let state = paneMenuState(for: pane) else { return nil }
        if window?.firstResponder !== pane { window?.makeFirstResponder(pane) }
        let menu = NSMenu()
        menu.autoenablesItems = false
        for (index, group) in PaneMenu.groups(state).enumerated() {
            if index > 0 { menu.addItem(.separator()) }
            for entry in group {
                let item = ClosureMenuItem(entry.title, enabled: entry.enabled) { [weak self, weak pane] in
                    guard let self, let pane else { return }
                    MainActor.assumeIsolated { self.perform(entry.command, on: pane) }
                }
                // Not auto-enabled: greyed by hand, or a greyed entry shows black.
                item.isEnabled = entry.enabled
                menu.addItem(item)
            }
        }
        return menu
    }

    package func perform(_ command: PaneMenu.Command, on pane: TerminalView) {
        guard let tab = tab(containing: pane) else { return }
        switch command {
        case .copy: pane.copy(nil)
        case .paste: pane.paste(nil)
        case .selectAll: pane.selectAll(nil)
        case .askAgent:
            window?.makeFirstResponder(pane)
            askAboutSelection(nil)
        case .copyLastOutput: copyOutput(of: pane)
        case .rerun: rerun(in: pane)
        case .commands: showCommands(of: pane)
        case .openOutput: openOutputInEditor(of: pane)
        case .saveOutput: saveOutput(of: pane)
        case .search: showSpotlight(for: pane, needle: nil)
        case .splitRight: split(pane, .right)
        case .splitDown: split(pane, .down)
        case .splitBestFit: splitBestFit(pane)
        case .rename: showPaneRename(for: pane)
        case .zoom: toggleSplitZoom(pane)
        case .clear: if !pane.refusesInput(.typed) { pane.perform(binding: "clear_screen") }
        case .suspend: suspendTab(tab)
        case .resume: resumeTab(tab)
        case .lockInput: setInputLock(true, on: pane)
        case .unlockInput: setInputLock(false, on: pane)
        case .tabInfo: showInfo(for: tab)
        case .closePane: closePane(pane, in: tab)
        }
    }
}
