import AppKit
import Foundation

/// A container's shell in its detail (`e`, Shell): the Terminal tab, so the
/// person stays on the page. The engine's rules are a shell in a tab's —
/// the command `DockerCommands` builds, the engine's name typed on
/// production, refused where `docker.engines` sets `writable: false`.
/// Shell in a Tab stays beside it, and Move to a Tab hands a live one to
/// the strip.
extension DockerPageModel {
    /// Said when the window could make no terminal.
    package static let noTerminal = "No terminal could be opened here."

    /// The container's shell in its detail: the live one shown, else one
    /// opened — asked first where the engine's class says.
    package func openShellHere(_ container: ContainerSummary) {
        if let open = terminals.terminal(for: container.Id), !open.ended { return showShell(of: container.Id) }
        guard container.state == .running else { return refuse("Shell", "It isn't running.") }
        guardedExec(container, "Open a shell") { [weak self] in self?.startShell(container) }
    }

    /// Opened, once asked: `DockerCommands.embeddedShell` typed into the
    /// window's new surface, an ended one before it closed.
    private func startShell(_ container: ContainerSummary) {
        let command = DockerCommands.embeddedShell(in: container, endpoint: docker.endpoint)
        guard let terminal = actions?.makeTerminal(command) else { return refuse("Shell", Self.noTerminal) }
        let entry = DockerTerminal(containerID: container.Id, name: container.name, command: command, terminal: terminal)
        terminal.onClose = { [weak self, weak entry] _ in
            guard let entry else { return }
            self?.shellClosing(entry)
        }
        terminals.add(entry)
        showShell(of: container.Id)
    }

    /// The page on the container, its Terminal tab showing, the keyboard
    /// in it.
    package func showShell(of containerID: String) {
        section = .containers
        selection = [containerID]
        showDetail = true
        detailTab = .terminal
        terminals.focus += 1
        if !visible { actions?.openPage() }
    }

    /// libghostty's close: the shell exited — the tab says it ended and
    /// keeps its last screen — or ⌘W was pressed in it, which closes the
    /// page as ⌘W does anywhere on it; the shell lives on. It can come a
    /// moment before the process is marked exited: looked at again first.
    private func shellClosing(_ entry: DockerTerminal) {
        Task { @MainActor [weak self, weak entry] in
            for attempt in 0...4 {
                if attempt > 0 { try? await Task.sleep(nanoseconds: 50_000_000) }
                guard let entry else { return }
                if entry.terminal.processExited {
                    entry.ended = true
                    self?.terminals.changed()
                    return
                }
            }
            self?.actions?.closePage()
        }
    }

    /// The Terminal tab's ×: asked as a tab's close is, then closed.
    package func closeShell(_ containerID: String) {
        guard let entry = terminals.terminal(for: containerID) else { return }
        let close = { [weak self] in
            guard let self else { return }
            self.terminals.close(containerID)
            if self.detailTab == .terminal, self.selection == [containerID] { self.detailTab = .overview }
        }
        guard let question = DockerTerminals.closeQuestion(name: entry.name, ended: entry.ended, confirm: Settings.shared.confirmClose) else {
            return close()
        }
        actions?.confirm(question.title, question.detail, "Close", close)
    }

    /// Move to a Tab: the live shell handed to the strip, the detail back
    /// on its Overview.
    package func moveShellToTab(_ containerID: String) {
        guard let entry = terminals.take(containerID) else { return }
        if detailTab == .terminal { detailTab = .overview }
        actions?.moveTerminalToTab(entry.terminal)
    }
}
