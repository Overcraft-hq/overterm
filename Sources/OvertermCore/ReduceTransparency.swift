import AppKit
import Combine

/// Reduce Transparency for the window, asked in one place — `Motion`'s and
/// `IncreaseContrast`'s pattern: System Settings ▸ Accessibility ▸ Display
/// ▸ Reduce Transparency read from `NSWorkspace` and followed as it
/// changes; `override` a test's or a scenario's in place of it.
///
/// On, the window is drawn opaque whatever Settings ▸ Appearance ▸ Opacity
/// says: the chrome (`ChromeTheme`'s opacity 1, the window's own ground)
/// and the terminals (no `background-opacity` or blur in Ghostty's
/// overrides). The setting itself is kept, and comes back when it is off.
@MainActor
package final class ReduceTransparency: NSObject, ObservableObject {
    package static let shared = ReduceTransparency()

    /// Whether the window is drawn opaque now, whatever its opacity setting.
    @Published package private(set) var reduced: Bool

    package var override: Bool? {
        didSet { refresh() }
    }

    private let system: () -> Bool

    package init(
        system: @escaping () -> Bool = { NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency },
        center: NotificationCenter = NSWorkspace.shared.notificationCenter
    ) {
        self.system = system
        reduced = system()
        super.init()
        center.addObserver(
            self, selector: #selector(displayOptionsChanged),
            name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
    }

    @objc private func displayOptionsChanged(_ note: Notification) {
        refresh()
    }

    /// Reads the system (or the override) again; publishes only a change.
    package func refresh() {
        let now = override ?? system()
        if now != reduced { reduced = now }
    }

    /// The window's opacity as drawn: 1 while transparency is reduced.
    package nonisolated static func opacity(_ setting: CGFloat, reduced: Bool) -> CGFloat {
        reduced ? 1 : setting
    }
}
