import Foundation

/// A tab closed a moment ago, its programs still running until the clock is
/// out: out of the strip and the body, its panes hidden, everything else as
/// it was — so ⇧⌘T gives back the same tab, not a new shell with its text.
@MainActor
package struct ClosingTab: Identifiable {
    package let tab: Tab
    package let clock: GraceClock
    /// The tab before it in the strip, to go back next to.
    package let after: Tab.ID?
    /// Its island, when it was the last tab in it: the island goes from the
    /// strip with it, and comes back with it.
    package let island: TabGroup?
    /// The close sheet's answers about what outlives it, carried out only
    /// when it ends: reopened, nothing of it was stopped.
    package var stop: [ActivitySignalTarget] = []
    package var keep: Set<ActivityProcessID> = []

    package nonisolated var id: UUID { tabID }
    private let tabID: UUID

    package init(tab: Tab, clock: GraceClock, after: Tab.ID?, island: TabGroup?) {
        self.tab = tab
        self.clock = clock
        self.after = after
        self.island = island
        tabID = tab.id
    }
}

extension TabStore {
    /// Every tab with programs of its own: the strip's, and those closed a
    /// moment ago that still run. What asks whose a process or an agent's
    /// call is, or what quitting ends, asks this; what lists tabs to a
    /// person, `tabs`.
    package var liveTabs: [Tab] { tabs + closing.map(\.tab) }

    package func isClosing(_ tab: Tab) -> Bool { closing.contains { $0.tab === tab } }
}
