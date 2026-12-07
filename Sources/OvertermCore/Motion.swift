import AppKit
import Combine
import SwiftUI

/// Reduce Motion, asked in one place.
///
/// System Settings ▸ Accessibility ▸ Display ▸ Reduce Motion is read from
/// `NSWorkspace` and followed as it changes; every animation in the app asks
/// here — the columns opening and closing, Tab Peek, the status loops, the
/// SwiftUI transitions — rather than each reading the system on its own (only
/// the status loops ever did). With it on, a change lands in one step.
///
/// `override` stands in for the system in a test or a scenario: SwiftUI's
/// own `accessibilityReduceMotion` can't be set from outside, which is why
/// the status loops read this too.
@MainActor
package final class Motion: NSObject, ObservableObject {
    package static let shared = Motion()

    /// Whether motion is reduced now: the override, else the setting
    /// (Settings ▸ Accessibility ▸ Motion), else the system.
    @Published package private(set) var reduced: Bool

    /// A test's or a scenario's answer in place of the system's; nil follows
    /// the system again.
    package var override: Bool? {
        didSet { refresh() }
    }

    /// The person's own answer for this app (`accessibility.motion`):
    /// reduced or full whatever the system says; nil follows the system.
    package var preference: Bool? {
        didSet { refresh() }
    }

    private let system: () -> Bool

    package init(
        system: @escaping () -> Bool = { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion },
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
        let now = Self.decide(override: override, preference: preference, system: system())
        if now != reduced { reduced = now }
    }

    // MARK: The decisions

    /// The override wins; without one, the setting; without that, the system.
    package nonisolated static func decide(override: Bool?, preference: Bool? = nil, system: Bool) -> Bool {
        override ?? preference ?? system
    }

    /// A SwiftUI animation, or none when motion is reduced.
    package nonisolated static func animation(_ animation: Animation?, reduced: Bool) -> Animation? {
        reduced ? nil : animation
    }

    /// How long a transition takes: none when motion is reduced.
    package nonisolated static func duration(_ seconds: TimeInterval, reduced: Bool) -> TimeInterval {
        reduced ? 0 : seconds
    }

    /// `animation`, decided now.
    package func animation(_ animation: Animation?) -> Animation? {
        Self.animation(animation, reduced: reduced)
    }

    /// Whether something asked to animate still should.
    package func animates(_ asked: Bool = true) -> Bool {
        asked && !reduced
    }

    /// `duration`, decided now.
    package func duration(_ seconds: TimeInterval) -> TimeInterval {
        Self.duration(seconds, reduced: reduced)
    }

    /// A column collapsed or expanded: through the split view's animator, or
    /// at once when motion is reduced. The last ask wins: a column opened
    /// again while its close still animates (⇧⌘B twice, quickly) was
    /// collapsed by that close's end a moment later, its button still lit —
    /// so each animation's end puts the item where it was last asked to be.
    package func setCollapsed(_ item: NSSplitViewItem, _ collapsed: Bool) {
        asked[ObjectIdentifier(item)] = collapsed
        if reduced {
            item.isCollapsed = collapsed
        } else {
            let landing = Landing(motion: self, item: item)
            NSAnimationContext.runAnimationGroup({ _ in item.animator().isCollapsed = collapsed }, completionHandler: Self.landed(landing))
        }
    }

    /// `item` set at once, not animated, and remembered as its last ask:
    /// an animation still running ends there rather than where it was
    /// going. Set straight on the item, the editor Presentation Mode shut
    /// as a file's open still animated was opened again at its end.
    package func setAtOnce(_ item: NSSplitViewItem, _ collapsed: Bool) {
        asked[ObjectIdentifier(item)] = collapsed
        if item.isCollapsed != collapsed { item.isCollapsed = collapsed }
    }

    /// What each item was last asked to be.
    private var asked: [ObjectIdentifier: Bool] = [:]

    /// Animations ended, for tests: a check that waits for this, not a time.
    package private(set) var landings = 0

    private func land(_ item: NSSplitViewItem) {
        landings += 1
        guard let wanted = asked[ObjectIdentifier(item)], item.isCollapsed != wanted else { return }
        item.isCollapsed = wanted
    }

    /// The animation's end, built outside the main actor (CLAUDE.md: a
    /// completion handler written in a `@MainActor` type traps when called
    /// elsewhere) and handed to it.
    private nonisolated static func landed(_ landing: Landing) -> @Sendable () -> Void {
        {
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let item = landing.item else { return }
                    landing.motion?.land(item)
                }
            }
        }
    }

    private final class Landing: @unchecked Sendable {
        weak var motion: Motion?
        weak var item: NSSplitViewItem?

        init(motion: Motion, item: NSSplitViewItem) {
            self.motion = motion
            self.item = item
        }
    }
}

/// `withAnimation`, asking `Motion` first: with Reduce Motion on, the change
/// is made without one.
@MainActor
package func withMotion<Result>(_ animation: Animation? = .default, _ body: () throws -> Result) rethrows -> Result {
    try withAnimation(Motion.shared.animation(animation), body)
}

extension View {
    /// `.animation(_:value:)`, asking `Motion` first.
    package func motionAnimation<V: Equatable>(_ animation: Animation?, value: V) -> some View {
        modifier(MotionAnimation(animation: animation, value: value))
    }
}

private struct MotionAnimation<V: Equatable>: ViewModifier {
    let animation: Animation?
    let value: V
    @ObservedObject private var motion = Motion.shared

    func body(content: Content) -> some View {
        content.animation(motion.animation(animation), value: value)
    }
}
