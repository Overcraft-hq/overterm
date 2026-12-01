import AppKit
import SwiftUI
import XCTest

@testable import OvertermCore

/// Reduce Motion, asked in one place (A11Y-U4).
@MainActor
final class MotionTests: XCTestCase {
    func testTheOverrideWinsOverTheSystem() {
        XCTAssertTrue(Motion.decide(override: nil, system: true))
        XCTAssertFalse(Motion.decide(override: nil, system: false))
        XCTAssertTrue(Motion.decide(override: true, system: false))
        XCTAssertFalse(Motion.decide(override: false, system: true))
    }

    func testReducedMotionTakesTheAnimationAndTheDurationAway() {
        XCTAssertNil(Motion.animation(.easeOut(duration: 0.2), reduced: true))
        XCTAssertNotNil(Motion.animation(.easeOut(duration: 0.2), reduced: false))
        XCTAssertEqual(Motion.duration(0.18, reduced: true), 0)
        XCTAssertEqual(Motion.duration(0.18, reduced: false), 0.18)
    }

    func testItFollowsTheSystemAsItChanges() {
        var system = false
        let center = NotificationCenter()
        let motion = Motion(system: { system }, center: center)
        XCTAssertFalse(motion.reduced)
        XCTAssertTrue(motion.animates())

        system = true
        center.post(name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
        XCTAssertTrue(motion.reduced, "the notification reads the system again")
        XCTAssertFalse(motion.animates())
        XCTAssertFalse(motion.animates(false), "never animates what didn't ask to")
        XCTAssertNil(motion.animation(.default))
        XCTAssertEqual(motion.duration(0.3), 0)
    }

    func testTheOverrideStandsInUntilCleared() {
        var system = false
        let motion = Motion(system: { system }, center: NotificationCenter())
        motion.override = true
        XCTAssertTrue(motion.reduced)
        system = true
        motion.override = false
        XCTAssertFalse(motion.reduced, "the override, not the system")
        motion.override = nil
        XCTAssertTrue(motion.reduced, "cleared, the system again")
    }

    func testOnlyAChangeIsPublished() {
        let motion = Motion(system: { false }, center: NotificationCenter())
        var published: [Bool] = []
        let sink = motion.$reduced.dropFirst().sink { published.append($0) }
        motion.refresh()
        motion.override = false
        motion.override = true
        motion.override = true
        XCTAssertEqual(published, [true])
        sink.cancel()
    }

    func testAColumnCollapsesAtOnceWhenMotionIsReduced() {
        let motion = Motion(system: { true }, center: NotificationCenter())
        let controller = NSViewController()
        controller.view = NSView()
        let item = NSSplitViewItem(viewController: controller)
        motion.setCollapsed(item, true)
        XCTAssertTrue(item.isCollapsed)
        motion.setCollapsed(item, false)
        XCTAssertFalse(item.isCollapsed)
    }
}
