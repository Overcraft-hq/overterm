import AppKit

/// The overview's keys (AGT-U3): ← → ↑ ↓ and h j k l move the highlight
/// across the cards as the grid lays them out, ↩ goes to the highlighted
/// card's tab, 1–9 to the nth card's, Esc closes. Pure.
package enum AgentOverviewKeys {
    package enum Action: Equatable {
        case move(Int)
        case choose
        case chooseNth(Int)
        case close
        /// Cards or the task board (ERA-N1): `t`.
        case toggleMode
    }

    /// The grid's own sizes (`AgentOverviewView`): its cards at least
    /// `minimum` wide, `spacing` apart, in a panel at most `panel` wide,
    /// `inset` in from the view on each side.
    package static let minimum: CGFloat = 280
    package static let spacing: CGFloat = 12
    package static let panel: CGFloat = 1100
    package static let outer: CGFloat = 28
    package static let inner: CGFloat = 16

    /// How many cards a row holds in a view `width` wide — as an adaptive
    /// `LazyVGrid` counts them.
    package static func columns(width: CGFloat) -> Int {
        let grid = min(width - 2 * outer, panel) - 2 * inner
        return max(1, Int((grid + spacing) / (minimum + spacing)))
    }

    /// What a key does; nil for one the overview leaves alone.
    package static func action(keyCode: UInt16, characters: String?, modifiers: NSEvent.ModifierFlags, columns: Int) -> Action? {
        let flags = modifiers.intersection([.command, .control, .option])
        guard flags.isEmpty else { return nil }
        switch keyCode {
        case 53: return .close
        case 36, 76: return .choose
        case 123: return .move(-1)
        case 124: return .move(1)
        case 125: return .move(columns)
        case 126: return .move(-columns)
        default: break
        }
        switch characters {
        case "h": return .move(-1)
        case "l": return .move(1)
        case "j": return .move(columns)
        case "k": return .move(-columns)
        case "t": return .toggleMode
        case let digit? where digit.count == 1 && ("1"..."9").contains(digit): return .chooseNth(Int(digit)! - 1)
        default: return nil
        }
    }

    /// The card `offset` away from `current` among `count`, staying in
    /// bounds rather than wrapping — a grid's ↓ on the last row stays.
    /// Nothing highlighted: the first.
    package static func moved(from current: Int?, by offset: Int, count: Int) -> Int? {
        guard count > 0 else { return nil }
        guard let current else { return 0 }
        let next = current + offset
        guard next >= 0, next < count else { return current }
        return next
    }
}
