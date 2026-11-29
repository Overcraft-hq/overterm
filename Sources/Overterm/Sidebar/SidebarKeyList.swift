import Foundation

/// A sidebar list's walk by keyboard (A11Y-U2): where ↑↓ (k j) take the
/// row the keyboard stands on. Pure.
package enum SidebarKeyList {
    /// From `current` by `step` over `ids`: the first (or last) row when it
    /// stands on none or on one that went; the ends hold.
    package static func move<ID: Equatable>(from current: ID?, by step: Int, in ids: [ID]) -> ID? {
        guard !ids.isEmpty else { return nil }
        guard let current, let at = ids.firstIndex(of: current) else { return step < 0 ? ids.last : ids.first }
        return ids[min(max(at + step, 0), ids.count - 1)]
    }
}
