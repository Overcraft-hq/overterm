import Foundation

/// The roots panel's keys while it has the keyboard (TF-U1; analysis 7,
/// "While the plan or the roots list has the keyboard"): ↑↓ (k j) walk
/// the roots, ↩ opens or closes the one the keyboard is on, and a letter
/// runs that root's verb — the card's buttons and its right-click menu,
/// never anything of its own. State, Check Drift and Test, which the
/// design left without a letter, are `s`, `d` and ⇧T (`t` is Terminal's).
package enum TerraformPanelKey: Equatable, CaseIterable {
    case up, down, open
    case plan, validate, initialize, terminal, workspace, askWhy
    case state, drift, test
    case menu, help

    /// The key a press is, from its key code and characters as typed
    /// (shift kept: `T` is Test, `t` Terminal). Nil for any other.
    package init?(keyCode: UInt16, characters: String?) {
        switch keyCode {
        case 126: self = .up
        case 125: self = .down
        case 36, 76: self = .open
        // ⇧F10, as m: the card's menu (docs/vocabulary.md, rule 16).
        case 109: self = .menu
        default:
            switch characters {
            case "k": self = .up
            case "j": self = .down
            case "p": self = .plan
            case "v": self = .validate
            case "i": self = .initialize
            case "t": self = .terminal
            case "w": self = .workspace
            case "a": self = .askWhy
            case "s": self = .state
            case "d": self = .drift
            case "T": self = .test
            case "m": self = .menu
            case "?": self = .help
            default: return nil
            }
        }
    }

    /// The key as the `?` sheet shows it.
    package var keys: String {
        switch self {
        case .up: "↑ k"
        case .down: "↓ j"
        case .open: "↩"
        case .plan: "p"
        case .validate: "v"
        case .initialize: "i"
        case .terminal: "t"
        case .workspace: "w"
        case .askWhy: "a"
        case .state: "s"
        case .drift: "d"
        case .test: "⇧T"
        case .menu: "m"
        case .help: "?"
        }
    }

    package var title: String {
        switch self {
        case .up: "Previous root"
        case .down: "Next root"
        case .open: "Open or close the root's card"
        case .plan: "Plan"
        case .validate: "Validate"
        case .initialize: "Init…"
        case .terminal: "Terminal in This Root"
        case .workspace: "Select Workspace…"
        case .askWhy: "Ask Why: the last plan or init that failed"
        case .state: "State and Outputs"
        case .drift: "Check Drift"
        case .test: "Test"
        case .menu: "The root's menu — its right click's"
        case .help: "These keys"
        }
    }

    /// Whether the verb runs something in the root — refused while New
    /// Task's init writes its `.terraform`, as the card's buttons are.
    package var runsInRoot: Bool {
        switch self {
        case .plan, .initialize, .state, .drift, .test: true
        default: false
        }
    }

    /// Where the keyboard goes from `current` by `step` over `paths`:
    /// the first (or last) root when it stands on none. Pure.
    package static func move(from current: String?, by step: Int, in paths: [String]) -> String? {
        guard !paths.isEmpty else { return nil }
        guard let current, let at = paths.firstIndex(of: current) else { return step < 0 ? paths.last : paths.first }
        return paths[min(max(at + step, 0), paths.count - 1)]
    }
}
