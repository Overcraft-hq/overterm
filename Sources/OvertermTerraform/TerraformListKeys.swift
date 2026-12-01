import Foundation

/// The keys the state and test views answer (TF-U10), as the plan's list
/// does: ↑↓ and j/k move, ↩ opens, / filters, o opens the block. Pure.
package enum TerraformListKeys {
    package enum Key: Equatable {
        case down, up, open, filter, block
    }

    /// The key a press means, or nil: one these lists don't take.
    package static func key(code: UInt16, characters: String?) -> Key? {
        switch code {
        case 125: return .down
        case 126: return .up
        case 36, 76: return .open
        default: break
        }
        switch characters {
        case "j": return .down
        case "k": return .up
        case " ": return .open
        case "/": return .filter
        case "o": return .block
        default: return nil
        }
    }

    /// The item `by` steps from `selected` in `items`, kept to its ends; the
    /// first (or last, going up) when nothing is selected or it is gone.
    package static func step<ID: Equatable>(_ items: [ID], from selected: ID?, by: Int) -> ID? {
        guard !items.isEmpty else { return nil }
        guard let selected, let index = items.firstIndex(of: selected) else { return by >= 0 ? items.first : items.last }
        return items[min(max(index + by, 0), items.count - 1)]
    }
}
