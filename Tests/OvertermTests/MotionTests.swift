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

    /// ⇧⌘B twice, quickly: a column opened again while its close still
    /// animates stays open once every animation has ended — the last ask
    /// wins, whichever animation ends last.
    func testAColumnReopenedMidCloseStaysOpen() {
        let motion = Motion(system: { false }, center: NotificationCenter())
        let split = NSSplitViewController()
        let body = NSSplitViewItem(viewController: NSViewController())
        body.viewController.view = NSView(frame: NSRect(x: 0, y: 0, width: 600, height: 400))
        let column = NSSplitViewItem(viewController: NSViewController())
        column.viewController.view = NSView(frame: NSRect(x: 0, y: 0, width: 300, height: 400))
        column.canCollapse = true
        split.addSplitViewItem(body)
        split.addSplitViewItem(column)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentViewController = split
        defer { window.close() }
        for (close, open) in [(true, false), (false, true)] {
            motion.setCollapsed(column, close)
            motion.setCollapsed(column, open)
            RunLoop.main.run(until: Date().addingTimeInterval(1))
            XCTAssertEqual(column.isCollapsed, open, "the later ask, \(open ? "collapsed" : "open"), holds")
        }
    }

    /// Presentation Mode shuts the editor at once, just after a file opened
    /// it with an animation: the open's end leaves it shut.
    func testAColumnSetAtOnceMidOpenStaysAsSet() {
        let motion = Motion(system: { false }, center: NotificationCenter())
        let split = NSSplitViewController()
        let body = NSSplitViewItem(viewController: NSViewController())
        body.viewController.view = NSView(frame: NSRect(x: 0, y: 0, width: 600, height: 400))
        let column = NSSplitViewItem(viewController: NSViewController())
        column.viewController.view = NSView(frame: NSRect(x: 0, y: 0, width: 300, height: 400))
        column.canCollapse = true
        column.isCollapsed = true
        split.addSplitViewItem(body)
        split.addSplitViewItem(column)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentViewController = split
        defer { window.close() }
        motion.setCollapsed(column, false)
        motion.setAtOnce(column, true)
        // Until the open's end has run, bounded.
        let deadline = Date().addingTimeInterval(5)
        while motion.landings == 0, Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
        XCTAssertEqual(motion.landings, 1, "the open's end ran")
        XCTAssertTrue(column.isCollapsed, "set at once after the ask: it stays shut")
    }
}
