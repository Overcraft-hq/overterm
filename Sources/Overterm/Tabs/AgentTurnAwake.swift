import Combine
import Foundation
import IOKit.pwr_mgt

/// Keeps the Mac awake while an agent's turn runs (ERA-N7): one power
/// assertion of Overterm's — `PreventUserIdleSystemSleep`, so the Mac
/// doesn't idle-sleep in the middle of a turn; the display may still
/// sleep — held while any tab's agent works and released when the last
/// turn ends, its agent waits for you, or its tab or window closes.
/// `agents.keepAwake` switches it off. Activity's Preventing Sleep column
/// shows it on Overterm's own row (`ActivitySleepHold`).
///
/// A turn is the agent's progress (OSC 9;4, `TabActivity.isWorking`) in a
/// tab with an agent (`Tab.agent`, or one the census saw in a pane); a tab
/// marked waiting isn't working for anybody — an agent asking overnight
/// would otherwise keep the Mac up till morning.
@MainActor
package final class AgentTurnAwake {
    package static let shared: AgentTurnAwake = {
        let awake = AgentTurnAwake()
        awake.watchSettings()
        return awake
    }()

    /// The assertion's name, as `pmset -g assertions` and Activity show it.
    package nonisolated static let reason = "Overterm: an agent's turn is running"

    /// Each window's count of tabs whose agent is mid-turn.
    private var working: [ObjectIdentifier: Int] = [:]
    private var assertion: IOPMAssertionID?
    private var settingsWatch: AnyCancellable?
    /// Whether the switch is on (`agents.keepAwake`).
    package var enabled: () -> Bool = { Settings.shared.keepAwakeDuringTurns }
    /// The system's calls; a test's own stand-ins.
    package var take: () -> IOPMAssertionID? = AgentTurnAwake.createAssertion
    package var give: (IOPMAssertionID) -> Void = { _ = IOPMAssertionRelease($0) }

    package init() {}

    /// The assertion is held.
    package var isHolding: Bool { assertion != nil }
    /// Tabs mid-turn over every window.
    package var turns: Int { working.values.reduce(0, +) }

    /// Whether a tab counts: its agent mid-turn and not waiting on you. Pure.
    package nonisolated static func isTurn(isWorking: Bool, mark: TabActivity.Mark, hasAgent: Bool) -> Bool {
        isWorking && hasAgent && mark != .waiting
    }

    /// How many of `tabs` are mid-turn.
    package static func turns(in tabs: [Tab]) -> Int {
        tabs.count { tab in
            isTurn(isWorking: tab.activity.isWorking, mark: tab.activity.mark, hasAgent: tab.askableAgent != nil)
        }
    }

    /// A window's tabs, again: after any of their activity changed, or one closed.
    package func report(_ window: ObjectIdentifier, tabs: [Tab]) {
        let count = Self.turns(in: tabs)
        if count == 0 { working[window] = nil } else { working[window] = count }
        apply()
    }

    /// A window closed: its tabs' turns with it.
    package func forget(_ window: ObjectIdentifier) {
        working[window] = nil
        apply()
    }

    /// Takes or gives back the assertion for what is known now — also
    /// when the switch changed.
    package func apply() {
        let wanted = enabled() && turns > 0
        if wanted, assertion == nil {
            assertion = take()
        } else if !wanted, let held = assertion {
            give(held)
            assertion = nil
        }
    }

    /// The switch turned off with a turn running gives the assertion back
    /// at once; turned on, takes it. `@Published` emits before the change:
    /// applied on the next turn of the main queue.
    private func watchSettings() {
        settingsWatch = Settings.shared.$values.dropFirst().sink { [weak self] _ in
            DispatchQueue.main.async { self?.apply() }
        }
    }

    /// At quit: nothing held past the app (the system drops a dead
    /// process's assertions too).
    package func releaseAll() {
        working = [:]
        apply()
    }

    private nonisolated static func createAssertion() -> IOPMAssertionID? {
        var id = IOPMAssertionID(0)
        let made = IOPMAssertionCreateWithName(
            kIOPMAssertionTypePreventUserIdleSystemSleep as CFString, IOPMAssertionLevel(kIOPMAssertionLevelOn), reason as CFString, &id)
        return made == kIOReturnSuccess ? id : nil
    }
}
