#if E2E
import AppKit
import SwiftUI

/// The Activity page's header in a narrow window (ACT-U1): its controls —
/// grouping, Yours/All, the filter, the pause, the keys — each inside the
/// window and none over another, the status words under the list. A page of
/// its own in a window of its own, never shown on the person's screen;
/// read by its accessibility frames, never by input.
extension E2ERunner {
    package func activityNarrowHeaderChecks() {
        guard let theme = app.theme else { return check("a theme for the narrow page", false) }
        let page = ActivityPageModel(monitor: app.activityPage.monitor)
        page.section = .processes
        page.following = true
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 600), styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: ActivityPageView(page: page, theme: theme, copy: { _ in }))
        window.orderBack(nil)
        defer {
            page.close()
            window.orderOut(nil)
        }
        guard let root = window.contentView else { return check("the narrow page has a view", false) }
        root.layoutSubtreeIfNeeded()
        let ids = ["activity.grouping", "activity.everyone", "activity.filter", "activity.pause", "activity.keysButton"]
        let frames = ids.compactMap { id in Self.accessibilityElement(id, in: root).map { (id, $0.frame) } }
        let bounds = window.frame.insetBy(dx: -1, dy: -1)
        check("900 pt wide: every header control is laid out", frames.count == ids.count, "\(frames.map(\.0))")
        let outside = frames.filter { !bounds.contains($0.1) }.map(\.0)
        check("900 pt wide: each header control inside the window", outside.isEmpty, "\(outside)")
        var overlapping: [String] = []
        for (index, first) in frames.enumerated() {
            for second in frames.dropFirst(index + 1) where first.1.insetBy(dx: 1, dy: 1).intersects(second.1.insetBy(dx: 1, dy: 1)) {
                overlapping.append("\(first.0)×\(second.0)")
            }
        }
        check("900 pt wide: no header control over another", overlapping.isEmpty, "\(overlapping)")
        // ACT-U4: Group is a menu of the six groupings, named as it is now.
        let grouping = Self.accessibilityElement("activity.grouping", in: root)?.text ?? ""
        check("Group names the grouping shown", grouping.contains("Group: \(page.grouping.title)"), grouping)
        let status = Self.accessibilityElement("activity.following", in: root)?.frame
        let filter = frames.first { $0.0 == "activity.filter" }?.1
        check(
            "900 pt wide: what the page says is under the list, not in the header",
            status.map { status in filter.map { status.maxY <= $0.minY } ?? false } ?? false, "\(status ?? .zero)")
    }
}
#endif
