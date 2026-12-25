import AppKit

/// keybindings.json's two-step keys: the first held, what may follow shown,
/// the second doing its menu command. With none bound nothing here runs
/// past one look at the list.
extension TerminalWindowController {
    func installKeySequences(in content: NSView, theme: ChromeTheme) {
        let host = KeySequenceHostingView(rootView: KeySequenceHint(model: keySequence, theme: theme))
        host.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(host)
        NSLayoutConstraint.activate([
            host.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -20),
            host.centerXAnchor.constraint(equalTo: content.centerXAnchor),
        ])
        keySequenceView = host
        keySequenceKeys = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown]) { [weak self] event in
            guard let self else { return event }
            guard event.type == .keyDown else {
                self.keySequence.cancel()
                return event
            }
            return self.handleKeySequence(event) ? nil : event
        }
        NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: window, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.keySequence.cancel() }
        }
    }

    /// Whether a two-step key takes `event`, asked by the window's other key
    /// monitors too: AppKit calls them in no order.
    package func keySequenceTakes(_ event: NSEvent) -> Bool {
        guard keySequenceMayAct(event) else { return false }
        if keySequence.pending != nil { return true }
        guard let key = KeyCombo(event: event) else { return false }
        return Keybindings.shared.sequences.contains { $0.sequence.first == key }
    }

    /// The window's own keys only: not a sheet's, nor one being recorded in
    /// Settings, nor while the peek or the overview has its own.
    private func keySequenceMayAct(_ event: NSEvent) -> Bool {
        guard event.window === window, window?.attachedSheet == nil, !(window?.firstResponder is KeyRecorderView) else { return false }
        return !peek.isOpen && overviewView?.isHidden != false
    }

    package func handleKeySequence(_ event: NSEvent) -> Bool {
        guard keySequenceMayAct(event) else { return false }
        let key = keySequence.pending == nil ? KeyCombo(event: event) : KeyCombo(pressed: event)
        switch keySequence.press(key, isRepeat: event.isARepeat, sequences: { Keybindings.shared.sequences }) {
        case .pass: return false
        case .taken: return true
        case .unknown: NSSound.beep()
        case .run(let command): if !Self.performMenuCommand(command, in: NSApp.mainMenu) { NSSound.beep() }
        }
        return true
    }

    /// Does what the command's menu item does, unless it is greyed now.
    static func performMenuCommand(_ id: String, in menu: NSMenu?) -> Bool {
        guard let menu else { return false }
        if let index = menu.items.firstIndex(where: { $0.identifier?.rawValue == id }) {
            menu.update()
            guard menu.items[index].isEnabled else { return false }
            menu.performActionForItem(at: index)
            return true
        }
        return menu.items.contains { performMenuCommand(id, in: $0.submenu) }
    }
}
