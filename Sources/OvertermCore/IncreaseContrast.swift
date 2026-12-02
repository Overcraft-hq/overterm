import AppKit
import Combine

/// Increase Contrast for the chrome, asked in one place — `Motion`'s
/// pattern: System Settings ▸ Accessibility ▸ Display ▸ Increase Contrast
/// read from `NSWorkspace` and followed as it changes; `preference` the
/// person's answer for this app (Settings ▸ Accessibility ▸ Chrome
/// contrast); `override` a test's or a scenario's in place of both.
///
/// High, `ChromeTheme` draws its secondary and tertiary text to higher
/// floors (`ChromeContrast.highSecondary`, `highTertiary`) and its
/// hairlines heavier — over a faint terminal theme too.
@MainActor
package final class IncreaseContrast: NSObject, ObservableObject {
    package static let shared = IncreaseContrast()

    /// Whether the chrome is drawn at high contrast now.
    @Published package private(set) var high: Bool

    package var override: Bool? {
        didSet { refresh() }
    }

    /// Standard (false) or high (true) whatever the system says; nil
    /// follows the system.
    package var preference: Bool? {
        didSet { refresh() }
    }

    private let system: () -> Bool

    package init(
        system: @escaping () -> Bool = { NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast },
        center: NotificationCenter = NSWorkspace.shared.notificationCenter
    ) {
        self.system = system
        high = system()
        super.init()
        center.addObserver(
            self, selector: #selector(displayOptionsChanged),
            name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
    }

    @objc private func displayOptionsChanged(_ note: Notification) {
        refresh()
    }

    /// Reads the system (or the override, the setting) again; publishes
    /// only a change.
    package func refresh() {
        let now = Motion.decide(override: override, preference: preference, system: system())
        if now != high { high = now }
    }
}
