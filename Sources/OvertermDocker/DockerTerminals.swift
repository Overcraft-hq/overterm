import AppKit
import Combine
import SwiftUI

/// A container's shell inside its detail, the page's Terminal tab: a
/// libghostty surface of its own, in no tab of the strip. The window makes
/// it (`DockerActions.makeTerminal`), as it makes a tab's, so its pty, its
/// tag (`OVERTERM_TAB_ID`) and its run's marker are a pane's; the census
/// lists it as one, under this terminal's own id.
@MainActor
package final class DockerTerminal: ObservableObject, Identifiable {
    /// What the census files its processes under, in place of a tab's id.
    package let id = UUID()
    package let containerID: String
    /// The container's name when it was opened: what the tab and the
    /// questions say.
    package let name: String
    /// What was typed into its shell (`DockerCommands.embeddedShell`).
    package let command: String
    package let terminal: TerminalView
    /// Its shell ended — the container's shell exited, or the container
    /// stopped: its last screen kept until it is closed or opened again.
    @Published package var ended = false

    package init(containerID: String, name: String, command: String, terminal: TerminalView) {
        self.containerID = containerID
        self.name = name
        self.command = command
        self.terminal = terminal
    }
}

/// The page's container shells: one a container, kept while the window
/// lives — through another container picked, another tab of the detail,
/// the page hidden — and closed on purpose: the Terminal tab's ×, asked as
/// a tab's close is (`closeQuestion`), or Move to a Tab, which hands the
/// live surface to the strip. A window closing closes them, its question
/// counting them; quitting asks as it does for tabs.
@MainActor
package final class DockerTerminals: ObservableObject {
    /// By container id.
    @Published package private(set) var shells: [String: DockerTerminal] = [:]
    /// Bumped to give the shown terminal the keyboard.
    @Published package var focus = 0
    /// The set changed: the census's context follows (the window's).
    package var changed: () -> Void = {}
    /// One is closed for good: Left Behind remembers its tag (the window's).
    package var retired: (DockerTerminal) -> Void = { _ in }

    package init() {}

    package func terminal(for containerID: String) -> DockerTerminal? { shells[containerID] }

    /// The live ones: what a window's or the app's close asks about.
    package var live: [DockerTerminal] { shells.values.filter { !$0.ended }.sorted { $0.name < $1.name } }

    /// `entry` for its container: one already there is closed first (an
    /// ended one opened again).
    package func add(_ entry: DockerTerminal) {
        if let old = shells[entry.containerID] { end(old) }
        shells[entry.containerID] = entry
        changed()
    }

    /// Closes the container's terminal: its surface freed, its pty ended.
    package func close(_ containerID: String) {
        guard let entry = shells.removeValue(forKey: containerID) else { return }
        end(entry)
        changed()
    }

    /// Takes the container's terminal out, its surface alive: Move to a Tab.
    package func take(_ containerID: String) -> DockerTerminal? {
        guard let entry = shells.removeValue(forKey: containerID) else { return nil }
        entry.terminal.onClose = nil
        entry.terminal.removeFromSuperview()
        changed()
        return entry
    }

    /// Every one closed: the window goes.
    package func closeAll() {
        guard !shells.isEmpty else { return }
        let all = Array(shells.values)
        shells = [:]
        for entry in all { end(entry) }
        changed()
    }

    /// Ended ones whose container the list no longer has: nothing to open
    /// again. A live one stays whatever the list says — a reconnecting
    /// engine lists nothing for a moment; its exec ends by itself when the
    /// container really goes.
    package func prune(listed: Set<String>) {
        let gone = Self.prunable(shells.mapValues { $0.ended }, listed: listed)
        guard !gone.isEmpty else { return }
        for id in gone {
            if let entry = shells.removeValue(forKey: id) { end(entry) }
        }
        changed()
    }

    /// Its surface freed — which ends its pty — and Left Behind told.
    private func end(_ entry: DockerTerminal) {
        retired(entry)
        entry.terminal.onClose = nil
        entry.terminal.close()
        entry.terminal.removeFromSuperview()
    }

    // MARK: Pure

    /// The container ids `prune` closes: ended, and not listed.
    package nonisolated static func prunable(_ ended: [String: Bool], listed: Set<String>) -> Set<String> {
        Set(ended.filter { $0.value && !listed.contains($0.key) }.keys)
    }

    /// The detail's tabs: Terminal only where a page can hold one (the
    /// right-hand pane's detail has none).
    package nonisolated static func tabs(withTerminal: Bool) -> [ContainerTab] {
        withTerminal ? ContainerTab.allCases : ContainerTab.allCases.filter { $0 != .terminal }
    }

    /// The × on the Terminal tab: what it asks, or nil to close at once —
    /// always asked by default, as a tab's close is; under "only when
    /// something is running", a live container shell still asks, an ended
    /// one doesn't.
    package nonisolated static func closeQuestion(
        name: String, ended: Bool, confirm: Settings.CloseConfirmation
    ) -> (title: String, detail: String)? {
        if ended { return confirm == .always ? ("Close the shell in “\(name)”?", "Its shell has ended.") : nil }
        return ("Close the shell in “\(name)”?", "It is still running inside the container. Closing ends it.")
    }

    /// What a window's or the app's close adds for the page's live shells.
    package nonisolated static func closeSentence(_ count: Int) -> String? {
        switch count {
        case 0: nil
        case 1: "A container's shell on the Docker page ends too."
        default: "\(count) container shells on the Docker page end too."
        }
    }
}

/// The Terminal tab's surface, hosted: the model's terminal put in a view
/// of this tab's and taken out again when SwiftUI drops it — never closed
/// here (`DockerTerminals` decides that). Hidden with the page, it stops
/// rendering; its pty runs on.
package struct DockerTerminalHost: NSViewRepresentable {
    package let terminal: TerminalView
    /// `DockerTerminals.focus`: a change gives it the keyboard.
    package let focus: Int

    package init(terminal: TerminalView, focus: Int) {
        self.terminal = terminal
        self.focus = focus
    }

    package func makeNSView(context: Context) -> DockerTerminalContainer {
        let view = DockerTerminalContainer()
        view.setAccessibilityIdentifier("docker.terminal")
        view.attach(terminal)
        view.focusSeen = focus
        view.takeKeyboard()
        return view
    }

    package func updateNSView(_ view: DockerTerminalContainer, context: Context) {
        if view.terminal !== terminal { view.attach(terminal) }
        if view.focusSeen != focus {
            view.focusSeen = focus
            view.takeKeyboard()
        }
    }

    package static func dismantleNSView(_ view: DockerTerminalContainer, coordinator: Void) {
        view.detach()
    }
}

/// The view a page's terminal lives in while its tab shows.
package final class DockerTerminalContainer: NSView {
    package private(set) weak var terminal: TerminalView?
    var focusSeen = 0

    func attach(_ terminal: TerminalView) {
        detach()
        self.terminal = terminal
        terminal.removeFromSuperview()
        terminal.frame = bounds
        terminal.autoresizingMask = [.width, .height]
        addSubview(terminal)
        terminal.setVisible(!isHiddenOrHasHiddenAncestor)
    }

    func detach() {
        guard let terminal, terminal.superview === self else { return }
        terminal.setVisible(false)
        terminal.removeFromSuperview()
        self.terminal = nil
    }

    /// The keyboard to the terminal, now and once more after the page's
    /// list has settled (it takes the keyboard as its table comes in).
    func takeKeyboard() {
        DispatchQueue.main.async { [weak self] in
            guard let self, let terminal = self.terminal, let window = self.window, terminal.superview === self else { return }
            window.makeFirstResponder(terminal)
        }
    }

    package override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { takeKeyboard() }
    }

    package override func viewDidHide() {
        super.viewDidHide()
        if let terminal, terminal.superview === self { terminal.setVisible(false) }
    }

    package override func viewDidUnhide() {
        super.viewDidUnhide()
        if let terminal, terminal.superview === self { terminal.setVisible(true) }
    }

    package override func layout() {
        super.layout()
        terminal?.frame = bounds
    }
}
