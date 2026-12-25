#if E2E
import AppKit

/// Daily driver: `browser.tabLayout` on the sidebar — full size, the rail's
/// Browser panel lists the pages as vertical tabs in the row's order and
/// the row shows only the address, centred (folded into `N ▾` while the panel is
/// on something else); a drag reorders the workspace, the page-tab menu
/// is the row's, and the keyboard walks, selects and closes. Pages are an
/// echo server's on 127.0.0.1.
extension E2ERunner {
    package func browserVerticalTabsChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the vertical tabs' echo server starts", false, "\(error)") }
        defer { server.stop() }
        app.store.select(tab)
        Settings.shared.set("browser.tabLayout", .string("sidebar"))
        defer { Settings.shared.set("browser.tabLayout", nil) }
        let first = URL(string: server.baseURL + "/cookie/get?vtab=one")!
        app.showBrowserPage(first)
        guard let browser = app.browser, let workspace = app.browserWorkspace(for: tab) else { return check("full size has a browser", false) }
        _ = await eventually(5) { workspace.active?.url == first && workspace.active?.isLoading == false }
        // The pages made here, closed at the end: a Browser Page's is kept, and
        // a kept page left behind would stand first in the next checks' row.
        var made = workspace.active.map { [$0] } ?? []
        for name in ["two", "three"] {
            let page = workspace.newPage(URL(string: server.baseURL + "/cookie/get?vtab=\(name)")!)
            made.append(page)
            _ = await eventually(5) { !page.isLoading && page.url != nil }
        }
        defer {
            for page in made {
                if let index = workspace.pages.firstIndex(where: { $0 === page }) { workspace.close(index) }
            }
        }
        app.showBrowserPanel(nil)
        let panel = app.browserPanel
        check("full size, the panel's tabs list every page", await eventually(3) { panel.rows(.tabs).count == workspace.pages.count }, "\(panel.rows(.tabs).map(\.spoken))")
        check("…the first section", panel.sections.first?.id == .tabs)
        check("…and This Tab's rows aren't listed twice", panel.rows(.thisTab).isEmpty)
        check("…the one showing highlighted", panel.rows(.tabs).first(where: \.isShowing).map { $0.target == .tabPage(tab: tab.id, index: workspace.activeIndex) } == true)
        check("the row shows only the address", await eventually(2) { browser.tabLayout == .addressOnly && browser.strip.isHidden }, "\(browser.tabLayout)")
        check(
            "…centred, the whole address, the site button at its start",
            browser.address.superview?.isDescendant(of: browser.strip) == false && !browser.address.isHidden && browser.addressRest.isHidden
                && browser.siteButton.superview === browser.address.superview,
            "\(browser.siteButton.superview.map { String(describing: type(of: $0)) } ?? "nothing")")

        app.sidebarPanel.panel = .files
        check(
            "the panel on something else: the pages folded into N ▾",
            await eventually(2) { (browser.tabLayout == .folded || browser.tabLayout == .compactFolded) && !browser.pagesButton.isHidden }, "\(browser.tabLayout)")
        app.showBrowserPanel(nil)
        _ = await eventually(2) { browser.tabLayout == .addressOnly }

        // A drag: the last page to the front of its run (after the kept pages,
        // a Browser Page's among them) — the row's order too.
        let last = workspace.pages[workspace.pages.count - 1]
        let front = workspace.pages.firstIndex { !$0.isKept && !$0.isPinned } ?? 0
        if let row = panel.rows(.tabs).last {
            app.browserPanelActions.moveTab(row, 0)
            check(
                "a dragged tab takes its place in the workspace", workspace.pages.indices.contains(front) && workspace.pages[front] === last,
                "\(workspace.pages.map { "\($0.url?.query ?? "-") pin \($0.isPinned) kept \($0.isKept)" }), row \(row.target)")
            check(
                "…and the panel follows",
                await eventually(2) { panel.rows(.tabs).contains { $0.url == last.url && $0.target == .tabPage(tab: tab.id, index: front) } })
        }

        // The page-tab menu, the row's own, and the other size.
        if let row = panel.rows(.tabs).first, let menu = app.browserVerticalTabMenu(row) {
            let ids = menu.items.compactMap { $0.identifier?.rawValue }
            check("its menu is the row's page-tab menu", ["browserTabRename", "browserTabPin", "browserTabSuspend"].allSatisfy(ids.contains), "\(ids)")
            check("…with the other size", ids.contains("browserTabOpenBeside"))
        } else {
            check("a vertical tab's menu", false)
        }

        // The keyboard: ↓ walks, ↩ shows, ⌫ closes.
        func key(_ code: UInt16, _ characters: String) -> Bool {
            guard
                let event = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                    characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
            else { return false }
            return app.sidebarKey(event)
        }
        workspace.select(0)
        _ = await eventually(2) { panel.rows(.tabs).first?.isShowing == true }
        panel.tabKey = nil
        check("↓ is the panel's", key(125, "\u{F701}"))
        check("…standing on the tab after the one showing", panel.tabKey == panel.rows(.tabs).dropFirst().first?.id, panel.tabKey ?? "none")
        check("↩ shows it", key(36, "\r") && workspace.activeIndex == 1, "\(workspace.activeIndex)")
        let count = workspace.pages.count
        check("⌫ closes it", key(51, "\u{7F}") && workspace.pages.count == count - 1, "\(workspace.pages.count)")

        // A pinned tab is listed first and isn't closed by its ×.
        workspace.setPinned(workspace.pages.count - 1, true)
        _ = await eventually(2) { panel.rows(.tabs).first?.isTabPinned == true }
        if let pinned = panel.rows(.tabs).first {
            check("a pinned page is the first tab", pinned.isTabPinned)
            app.closeBrowserVerticalTab(pinned)
            check("…and stays open", workspace.pages.count == count - 1)
            if case .tabPage(_, let index) = pinned.target { workspace.setPinned(index, false) }
        }

        Settings.shared.set("browser.tabLayout", .string("row"))
        check("Tabs in the row: the strip back, the panel's tabs gone", await eventually(3) { browser.tabLayout != .addressOnly && panel.rows(.tabs).isEmpty })
        app.hideOverlay()
    }
}
#endif
