/// Secure Keyboard Entry (TERM-N7): macOS's `EnableSecureEventInput` keeps
/// other apps from reading keystrokes. It is process-wide, so it is held
/// only while Overterm is the active app and a protected pane has the
/// keyboard — the switch on, or the terminal asking for a password —
/// and given back as soon as either stops.
package enum SecureInput {
    /// What libghostty's `SECURE_INPUT` action asks of a pane.
    package enum Request: Sendable { case on, off, toggle }

    /// A pane's password prompt after a request.
    package static func prompt(_ current: Bool, after request: Request) -> Bool {
        switch request {
        case .on: true
        case .off: false
        case .toggle: !current
        }
    }

    /// Whether typing into a pane is protected.
    package static func protects(setting: Bool, passwordPrompt: Bool) -> Bool { setting || passwordPrompt }

    /// Whether secure input should be held now: never while another app is
    /// in front, nor while the keyboard is anywhere but a protected pane.
    package static func wanted(appActive: Bool, focusedPaneProtected: Bool?) -> Bool {
        appActive && focusedPaneProtected == true
    }

    /// The system call is counted: every enable needs its disable. This
    /// holds at most one, so a change of mind is always balanced.
    package struct Latch: Sendable, Equatable {
        package enum Change: Sendable, Equatable { case enable, disable }
        package private(set) var held = false
        package init() {}

        package mutating func want(_ on: Bool) -> Change? {
            guard on != held else { return nil }
            held = on
            return on ? .enable : .disable
        }
    }
}
