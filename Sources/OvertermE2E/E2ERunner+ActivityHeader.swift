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

    /// A narrow split's pane header over five servers (ACT-U10): two pills
    /// and a "+3", every one inside the header. A shadow tab of the run's
    /// own pane, in a window of its own, so no census tick rewrites its
    /// ports; nothing is pressed.
    package func activityPanePillChecks(tab: Tab) {
        guard let theme = app.theme else { return check("a theme for the pane header", false) }
        let pane = tab.terminal
        let shadow = Tab(terminal: pane)
        let ports = (0..<5).map { index in
            ListeningPort(pid: pid_t(4200 + index), process: "acme-server", port: 5170 + index, address: "127.0.0.1", start: 1)
        }
        shadow.panePorts = [ObjectIdentifier(pane): ports]
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 420, height: 38), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(
            rootView: PaneHeaderView(
                tab: shadow, pane: pane, store: TabStore(), blocks: PaneBlocks(), theme: theme, actions: app.paneHeaderActions(for: shadow)))
        window.orderBack(nil)
        defer { window.orderOut(nil) }
        guard let root = window.contentView else { return check("the pane header has a view", false) }
        root.layoutSubtreeIfNeeded()
        let drawn = ports.filter { Self.accessibilityElement("pill.tcp.\($0.port)", in: root) != nil }.map(\.port)
        check("five servers: two pills drawn", drawn == [5170, 5171], "\(drawn)")
        let more = Self.accessibilityElement("pill.more", in: root)
        check("and a +3 holding the rest", more?.text.contains("3 more servers") == true, more?.text ?? "none")
        let bounds = window.frame.insetBy(dx: -1, dy: -1)
        let frames = (drawn.map { "pill.tcp.\($0)" } + ["pill.more"]).compactMap { Self.accessibilityElement($0, in: root)?.frame }
        check("420 pt wide: every pill inside the header", !frames.isEmpty && frames.allSatisfy { bounds.contains($0) }, "\(frames)")
    }
}
#endif
