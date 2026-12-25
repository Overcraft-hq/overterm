import AppKit

/// The buttons at the strip's right end, right-clicked: hidden, or the
/// hidden ones brought back, as the sidebar's rail does with its icons.
extension TerminalWindowController {
    package func menu(for place: StripEnd) -> NSMenu {
        let menu = NSMenu()
        if case .button(let button) = place {
            menu.addItem(ClosureMenuItem("Hide \(button.title)") { Settings.shared.set(button.key, .bool(false)) })
            menu.addItem(.separator())
        }
        // A button whose feature is off has nothing to show.
        let offered = StripButton.hidden.filter { button in
            switch button {
            case .browser: browserButton.isEnabled
            case .simulator: browserButton.isSimulatorEnabled
            default: true
            }
        }
        for button in offered {
            menu.addItem(ClosureMenuItem("Show \(button.title)") { Settings.shared.set(button.key, .bool(true)) })
        }
        if !offered.isEmpty { menu.addItem(.separator()) }
        menu.addItem(ClosureMenuItem("Customize Toolbar…") { [weak self] in self?.openSettings(.appearance, focus: StripButton.pullRequest.key) })
        return menu
    }
}
