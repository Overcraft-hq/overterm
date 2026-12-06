import AppKit

/// Open This Pane's Server (`splits.openPort`, no key by default; ACT-U9):
/// the focused pane's one server opened where Settings ▸ Browser says, as
/// its pill's Open does; several, a menu of them at the pane's top corner,
/// chosen by keyboard or pointer; none, said.
extension TerminalWindowController {
    /// What the command would do for the selected tab's focused pane now:
    /// its own servers, then the tab's Kubernetes forwards, as its pills.
    package func paneServerChoice() -> PanePills.Open {
        guard let tab = store.selected else { return .none }
        return PanePills.open(tab.ports(of: tab.terminal) + tab.forwardPorts)
    }

    @objc package func openPaneServer(_ sender: Any?) {
        guard let tab = store.selected else { return }
        let pane = tab.terminal
        switch paneServerChoice() {
        case .none:
            tell("Nothing to open", "Nothing in this pane listens on a port a browser opens.")
        case .one(let port):
            if let url = port.url { openLink(url, for: tab) }
        case .choose(let ports):
            let menu = NSMenu(title: "Open This Pane's Server")
            for port in ports {
                menu.addItem(
                    ClosureMenuItem(PanePills.choiceTitle(port)) { [weak self, weak tab] in
                        guard let url = port.url else { return }
                        self?.openLink(url, for: tab)
                    })
            }
            let corner = NSPoint(x: 16, y: pane.isFlipped ? 16 : pane.bounds.height - 16)
            menu.popUp(positioning: menu.items.first, at: corner, in: pane)
        }
    }
}
