#if E2E
import AppKit

/// The vertical tab list (`TabList`, the Tabs panel): off by default and
/// out of the rail until Settings turns it on; then the window's tabs by
/// island, each row with its state, branch, ports and last notice, and a
/// press on a row going to its tab. Run inside the `groups` scenario, with
/// its island of two and its loose tab.
extension E2ERunner {
    func tabListChecks(group: TabGroup, island: [Tab], loose: Tab) async {
        let settings = Settings.shared
        check("the tab list is off by default", !settings.bool("general.verticalTabs") && !SidebarPanel.shown.contains(.tabs))
        app.showTabList(nil)
        check("and View ▸ Tab List shows nothing while it is off", app.sidebarPanel.panel != .tabs, "\(app.sidebarPanel.panel)")

        settings.set("general.verticalTabs", .bool(true))
        check("on: its icon is in the rail", await eventually(3) { SidebarPanel.shown.contains(.tabs) }, "\(SidebarPanel.shown)")
        app.showTabList(nil)
        check("View ▸ Tab List shows it", app.sidebarPanel.panel == .tabs && app.sidebarItem?.isCollapsed == false)

        // A checkout of its own for the loose tab: a HEAD naming a branch.
        let checkout = FileManager.default.temporaryDirectory.appendingPathComponent("tablist-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: checkout.appendingPathComponent(".git"), withIntermediateDirectories: true)
        try? "ref: refs/heads/feat/vertical\n".write(to: checkout.appendingPathComponent(".git/HEAD"), atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: checkout) }
        loose.attachedCheckout = checkout
        let asking = island[1]
        asking.activity.handle(.notification(title: "Claude Code", body: "Claude needs your permission to use Bash"), visible: false)
        asking.forwardPorts = [ListeningPort(pid: 0, process: "kubectl", port: 18080, address: "127.0.0.1")]

        guard let column = app.sidebarItem?.viewController.view else { return check("the sidebar is there", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        func row(_ tab: Tab) -> String { Self.accessibilityElement("tabs.row.\(tab.title)", in: column)?.text ?? "" }
        check(
            "every tab is a row, its island's name over the island",
            await eventually(5) { ([loose] + island).allSatisfy { !row($0).isEmpty } && Self.accessibilityPress("tabs.group.\(group.name)", in: column, press: false) },
            "\(Self.accessibilityElementTexts(column).suffix(12))")
        check(
            "the asking tab says it waits, what it asked and its port",
            await eventually(5) {
                let words = row(asking)
                return words.contains("Waiting for you") && words.contains("Claude needs your permission to use Bash") && words.contains(":18080")
            }, row(asking))
        check("the loose tab says its checkout's branch", await eventually(5) { row(loose).contains("on feat/vertical") }, row(loose))

        // A press on a row goes to its tab; the strip follows.
        app.store.select(island[0])
        check("a press on a row selects its tab", Self.accessibilityPress("tabs.row.\(loose.title)", in: column) && app.store.selectedID == loose.id)

        // Off again: the panel gives way to Files and leaves the rail.
        asking.activity.seen()
        asking.forwardPorts = []
        loose.attachedCheckout = nil
        settings.set("general.verticalTabs", nil)
        check("off: the sidebar on it shows Files", await eventually(3) { self.app.sidebarPanel.panel == .files }, "\(app.sidebarPanel.panel)")
        check("and its icon goes", !SidebarPanel.shown.contains(.tabs))
    }
}
#endif
