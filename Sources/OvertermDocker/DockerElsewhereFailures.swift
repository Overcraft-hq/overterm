import Foundation

/// The containers outside the checkout that went wrong while the panel
/// watched (DOCK-U6): one seen up that then exited non-zero (or died),
/// kept for `keep` after it was seen down, and one unhealthy, kept while
/// it is — until dismissed. The panel's "elsewhere" lists only what runs,
/// so a stray container's crash used to leave it without a trace: the
/// attention mark goes only to the tab of the checkout a project's folder
/// is in. Not a test run's: their containers end 137 and 143 by design.
/// One a container never seen up (a crash from before Overterm looked) is
/// none of these. Pure.
package struct DockerElsewhereFailures: Equatable, Sendable {
    /// How long one that stopped stays listed.
    package static let keep: TimeInterval = 300

    /// Containers seen up at the last read: one of these found down and in
    /// trouble went wrong while watched.
    package private(set) var seenUp: Set<String> = []
    /// Each one listed, and since when.
    package private(set) var since: [String: Date] = [:]
    /// Dismissed by its ×: not listed again until it is up and well.
    package private(set) var dismissed: Set<String> = []

    package init() {}

    /// The engine's list read again, at `now`.
    package mutating func note(_ containers: [ContainerSummary], now: Date) {
        var seen: Set<String> = []
        var kept: [String: Date] = [:]
        var still: Set<String> = []
        for container in containers where !Testcontainers.isMember(container) {
            let id = container.Id
            let unhealthy = container.state.isUp && container.health == "unhealthy"
            if container.state.isUp { seen.insert(id) }
            // Up and well: nothing to show, a dismissal forgotten.
            if container.state.isUp && !unhealthy { continue }
            if dismissed.contains(id) {
                still.insert(id)
                continue
            }
            if unhealthy {
                kept[id] = since[id] ?? now
            } else if let at = since[id] {
                if now.timeIntervalSince(at) < Self.keep { kept[id] = at }
            } else if seenUp.contains(id), DockerAttention.trouble(of: container) != nil {
                kept[id] = now
            }
        }
        seenUp = seen
        since = kept
        dismissed = still
    }

    /// Its ×: gone from the list, until it is up and well again.
    package mutating func dismiss(_ id: String) {
        since[id] = nil
        dismissed.insert(id)
    }

    package func shows(_ id: String) -> Bool { since[id] != nil }
}
