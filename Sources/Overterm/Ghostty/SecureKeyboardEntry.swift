import AppKit
import Carbon
import Combine

/// Secure Keyboard Entry (TERM-N7): Overterm ▸ Secure Keyboard Entry and
/// `terminal.secureKeyboardEntry`, and on its own while a pane's terminal
/// asks for a password (libghostty's `SECURE_INPUT`). Held only while the
/// app is active and a protected pane has the keyboard (`SecureInput`).
@MainActor
package final class SecureKeyboardEntry: NSObject, ObservableObject {
    package static let shared = SecureKeyboardEntry()

    /// Whether secure input is held now.
    @Published package private(set) var isHeld = false
    /// Bumped when a pane's prompt or the switch changes: the headers' lock.
    @Published package private(set) var revision = 0

    private var latch = SecureInput.Latch()
    private var observers: [NSObjectProtocol] = []
    private var settingsSink: AnyCancellable?
    private var lastSetting: Bool?
    /// The system calls; a test hands in its own.
    package var apply: (SecureInput.Latch.Change) -> Void = { change in
        switch change {
        case .enable: EnableSecureEventInput()
        case .disable: DisableSecureEventInput()
        }
    }

    override private init() {
        super.init()
        let center = NotificationCenter.default
        let names: [Notification.Name] = [
            NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification,
            NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification,
        ]
        for name in names {
            observers.append(
                center.addObserver(forName: name, object: nil, queue: .main) { _ in
                    MainActor.assumeIsolated { SecureKeyboardEntry.shared.update() }
                })
        }
        settingsSink = Settings.shared.objectWillChange.sink { _ in
            // Emitted before the change: read it on the next turn.
            DispatchQueue.main.async { SecureKeyboardEntry.shared.settingsChanged() }
        }
        lastSetting = Settings.shared.secureKeyboardEntry
    }

    /// Whether a pane's typing is protected: the switch, or its prompt.
    package func protects(_ pane: TerminalView) -> Bool {
        SecureInput.protects(setting: Settings.shared.secureKeyboardEntry, passwordPrompt: pane.passwordPrompt)
    }

    /// libghostty's `SECURE_INPUT` for a pane.
    package func request(_ request: SecureInput.Request, for pane: TerminalView) {
        let now = SecureInput.prompt(pane.passwordPrompt, after: request)
        guard now != pane.passwordPrompt else { return }
        pane.passwordPrompt = now
        revision += 1
        update()
    }

    /// Looked at again: the app's activity, the key window's first
    /// responder, the switch and that pane's prompt.
    package func update() {
        let focused = NSApp.keyWindow?.firstResponder as? TerminalView
        let wanted = SecureInput.wanted(appActive: NSApp.isActive, focusedPaneProtected: focused.map(protects))
        if let change = latch.want(wanted) {
            apply(change)
            isHeld = latch.held
        }
    }

    /// Given back at quit, whatever the state.
    package func release() {
        if let change = latch.want(false) {
            apply(change)
            isHeld = false
        }
    }

    private func settingsChanged() {
        let now = Settings.shared.secureKeyboardEntry
        guard now != lastSetting else { return }
        lastSetting = now
        revision += 1
        update()
    }

    @objc package func toggleSecureKeyboardEntry(_ sender: Any?) {
        Settings.shared.set("terminal.secureKeyboardEntry", .bool(!Settings.shared.secureKeyboardEntry))
        settingsChanged()
    }
}

extension SecureKeyboardEntry: NSMenuItemValidation {
    package func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        if menuItem.action == #selector(toggleSecureKeyboardEntry(_:)) {
            menuItem.state = Settings.shared.secureKeyboardEntry ? .on : .off
        }
        return true
    }
}
