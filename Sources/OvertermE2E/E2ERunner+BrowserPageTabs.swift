#if E2E
import AppKit
import WebKit

/// The Browser Page's page tabs (the column's share `BrowserViewController`):
/// Rename Tab… through its sheet, its name in the strip and the session,
/// and Use the Page's Title. Pages are the echo server's on 127.0.0.1.
extension E2ERunner {
    /// The selected tab's pages as the session file keeps them: full size
    /// shows the tab's own browser (browser UX), saved with the tab.
    private func savedTabPages() -> BrowserPageSession? {
        guard let state = SessionState.load(), let index = state.selectedIndex, state.tabs.indices.contains(index) else { return nil }
        let tab = state.tabs[index]
        guard let pages = tab.browserPages else { return nil }
        return BrowserPageSession(pages: pages, active: tab.browserPage ?? 0, open: false, marks: tab.browserMarks)
    }

    func browserPageTabsChecks(base: String) async {
        app.showBrowserPage()
        guard let controller = app.browserPageHost.controller, let tab = app.store.selected, let workspace = app.browserWorkspace(for: tab) else {
            return check("the browser full size has its pages", false)
        }
        let page = workspace.newPage(URL(string: base + "/cookie/get?tabs=renamed")!)
        _ = await eventually(5) { !page.isLoading && page.url != nil }
        await browserPageRenameChecks(controller: controller, workspace: workspace, page: page)
        await browserPagePinChecks(controller: controller, workspace: workspace, page: page, base: base)
        await browserPageSuspendChecks(controller: controller, workspace: workspace, page: page, base: base)
        await browserPageChipMenuChecks(controller: controller, workspace: workspace)
        // Every page these checks opened (a suspended one is another object): closed.
        for index in workspace.pages.indices.reversed() where workspace.pages[index].url?.query?.hasPrefix("tabs=") == true {
            workspace.close(index)
        }
    }

    /// Suspend Tab: the page let go — another object in its place, its web
    /// view gone, dimmed with a moon, saved suspended — and loaded again
    /// when it shows; a page with something typed kept, and said; a
    /// Private Page and the page showing greyed with why.
    private func browserPageSuspendChecks(controller: BrowserViewController, workspace: BrowserWorkspace, page: BrowserSession, base: String) async {
        let front = workspace.newPage(URL(string: base + "/cookie/get?tabs=front")!)
        _ = await eventually(5) { !front.isLoading && front.url != nil }
        guard let index = workspace.pages.firstIndex(where: { $0 === page }), let address = page.url else { return check("the page to suspend", false) }
        let showing = controller.tabMenu(for: workspace.activeIndex)?.items.first { $0.identifier?.rawValue == "browserTabSuspend" }
        check("the page showing can't be suspended, and says why", showing?.isEnabled == false && showing?.toolTip == "It is the page showing.")
        let web = page.webView
        check("Suspend Tab is chosen", chooseInPageTabMenu(controller, at: index, "browserTabSuspend"))
        await controller.suspending?.value
        let held = workspace.pages.indices.contains(index) ? workspace.pages[index] : nil
        check("suspended: another page in its place, nothing loaded", held !== page && held?.isSuspended == true, "\(String(describing: held?.isSuspended))")
        check("…its address and name kept", held?.url == address && held?.shownTitle == page.shownTitle)
        check("…its web view let go", !web.isDescendant(of: controller.view) && !BrowserParking.shared.holds(web))
        check("…dimmed with a moon in the strip", await eventually(3) { controller.strip.suspended.indices.contains(index) && controller.strip.suspended[index] })
        app.saveSession(to: SessionState.defaultURL)
        let saved = savedTabPages()
        let savedIndex = saved?.pages.firstIndex(of: address.absoluteString)
        let savedMark = savedIndex.flatMap { at in saved?.marks.flatMap { $0.indices.contains(at) ? $0[at] : nil } }
        check("…kept suspended in the session", savedMark?.isSuspended == true, "\(String(describing: saved))")
        guard let held else { return }

        // Shown: loaded again from its address.
        workspace.select(index)
        check("shown, it loads again", await eventually(5) { !held.isSuspended && held.url == address && !held.isLoading })
        check("…in the page", await eventually(3) { held.webView.isDescendant(of: controller.view) })

        // Something typed: kept, and said.
        _ = try? await held.evaluate(
            "const field = document.createElement('input'); document.body.appendChild(field); field.value = 'typed'; 'ok'")
        workspace.select(workspace.pages.firstIndex { $0 === front } ?? 0)
        guard let typedIndex = workspace.pages.firstIndex(where: { $0 === held }) else { return check("the typed page", false) }
        check("Suspend Tab is chosen on a page with something typed", chooseInPageTabMenu(controller, at: typedIndex, "browserTabSuspend"))
        await controller.suspending?.value
        check("…which keeps it", workspace.pages.contains { $0 === held } && !held.isSuspended)
        check("…and says why", controller.saying == BrowserPageSuspension.keptSaying(1), controller.saying)
        // Done with it: what it holds typed would keep it from any later suspension.
        if let typed = workspace.pages.firstIndex(where: { $0 === held }) { workspace.close(typed) }

        // A Private Page: greyed, saying why.
        let secret = workspace.newPrivatePage(URL(string: base + "/cookie/get?tabs=private")!)
        workspace.select(workspace.pages.firstIndex { $0 === front } ?? 0)
        if let secretIndex = workspace.pages.firstIndex(where: { $0 === secret }) {
            let item = controller.tabMenu(for: secretIndex)?.items.first { $0.identifier?.rawValue == "browserTabSuspend" }
            check("a Private Page can't be suspended, and says why", item?.isEnabled == false && item?.toolTip?.hasPrefix("A Private Page") == true)
            workspace.close(secretIndex)
        }
    }

    /// Pin Tab: first in the strip, its mark alone; Close refused and said;
    /// saved; Unpin Tab gives it back.
    private func browserPagePinChecks(controller: BrowserViewController, workspace: BrowserWorkspace, page: BrowserSession, base: String) async {
        let other = workspace.newPage(URL(string: base + "/cookie/get?tabs=other")!)
        _ = await eventually(5) { !other.isLoading && other.url != nil }
        guard let index = workspace.pages.firstIndex(where: { $0 === page }) else { return check("the page to pin", false) }
        check("Pin Tab is chosen", chooseInPageTabMenu(controller, at: index, "browserTabPin"))
        check("a pinned page goes first", workspace.pages.first === page && page.isPinned, "\(workspace.pages.map { $0.url?.query ?? "-" })")
        check("…the one showing still showing", workspace.active === other)
        let compact = await eventually(3) {
            controller.strip.pinned.first == true && controller.strip.pinned.dropFirst().allSatisfy { !$0 }
                && controller.strip.subviews.contains { stack in
                    stack.subviews.contains { $0.identifier?.rawValue == "browserTab-0" && abs($0.frame.width - BrowserTabStrip.pinnedWidth) < 1 }
                }
        }
        check("…drawn compact, its mark alone", compact, "\(controller.strip.pinned)")
        let menu = controller.tabMenu(for: 0)
        let close = menu?.items.first { $0.identifier?.rawValue == "browserTabClose" }
        check("its Close Tab is greyed, saying why", close?.isEnabled == false && close?.toolTip == BrowserWorkspace.pinnedStays)
        check("…and Unpin Tab offered", menu?.items.contains { $0.identifier?.rawValue == "browserTabUnpin" } == true)
        controller.closePage(0)
        check("closing it is refused and said", workspace.pages.first === page && controller.saying == BrowserWorkspace.pinnedStays, controller.saying)
        // Close Other Tabs itself would close the scenario's own page: its
        // rule is `BrowserPageTabsTests`'; here, what the pinned tab offers.
        let closeOthers = menu?.items.first { $0.identifier?.rawValue == "browserTabCloseOthers" }
        check("…and Close Other Tabs, for the unpinned ones", closeOthers?.isEnabled == true)
        app.saveSession(to: SessionState.defaultURL)
        let saved = savedTabPages()
        let pinnedSaved = saved?.marks?.first?.isPinned == true && saved?.pages.first == page.url?.absoluteString
        check("the pin is kept in the session, the page first", pinnedSaved, "\(String(describing: saved))")
        check("Unpin Tab is chosen", chooseInPageTabMenu(controller, at: 0, "browserTabUnpin"))
        check("…and the page is a plain tab again", !page.isPinned && workspace.pinnedCount == 0)
        if let at = workspace.pages.firstIndex(where: { $0 === other }) { workspace.close(at) }
    }

    /// The Browser Page's own tab in the strip, right-clicked: found by its
    /// frame, its menu's New Page, Reopen Closed Tab and Suspend Background
    /// Pages through their own actions, Close Browser Page offered; another
    /// page's tab offers Close alone.
    private func browserPageChipMenuChecks(controller: BrowserViewController, workspace: BrowserWorkspace) async {
        let found = await eventually(3) {
            guard let frame = self.app.store.overlayFrames[.browser] else { return false }
            return self.app.store.overlay(at: CGPoint(x: frame.midX, y: frame.midY)) == .browser
        }
        check("the Browser Page's tab is found where it is drawn", found, "\(app.store.overlayFrames)")
        func choose(_ id: String) -> Bool {
            guard let item = app.menu(for: .browser).items.first(where: { $0.identifier?.rawValue == id }), item.isEnabled, let action = item.action
            else { return false }
            return NSApp.sendAction(action, to: item.target, from: item)
        }
        let titles = app.menu(for: .browser).items.map(\.title)
        let offered = ["New Page", "New Private Page", "Reopen Closed Tab", "Suspend Background Pages", "Close Browser"]
        check("its menu offers the pages' verbs and Close Browser", offered.allSatisfy(titles.contains), "\(titles)")

        let before = workspace.pages.count
        check("New Page is chosen", choose("browserChipNewPage"))
        let made = await eventually(3) { workspace.pages.count == before + 1 && workspace.active?.url == nil }
        check("…and opens an empty page on the Browser Page", made && app.store.showingOverlay == .browser)
        if made, let fresh = workspace.active { workspace.close(workspace.pages.firstIndex { $0 === fresh } ?? workspace.activeIndex) }

        // Reopen Closed Tab: the page closed last — one of these checks'.
        if let closedIndex = workspace.pages.firstIndex(where: { $0.url?.query?.hasPrefix("tabs=") == true }) {
            let address = workspace.pages[closedIndex].url
            workspace.close(closedIndex)
            check("Reopen Closed Tab is chosen", choose("browserChipReopen"))
            check("…and opens it again", await eventually(3) { workspace.active?.url == address })
        }

        // Suspend Background Pages: the scenario's own page showing, so kept.
        if let main = workspace.pages.firstIndex(where: { $0.url?.query == "page=docs" }) { workspace.select(main) }
        let shown = workspace.active
        let background = workspace.pages.filter { $0 !== shown && !$0.isPrivate }
        check("Suspend Background Pages is chosen", choose("browserChipSuspend"))
        await controller.suspending?.value
        let suspended = workspace.pages.filter { $0 !== shown && !$0.isPrivate }.allSatisfy(\.isSuspended)
        check("…and suspends every page but the one showing", !background.isEmpty && suspended && workspace.active === shown)

        let other = app.menu(for: .settings).items.map(\.title)
        check("another page's tab offers Close alone", other == ["Close Settings"], "\(other)")
    }

    /// The item `id` of the page tab's menu at `index`, chosen through its own action.
    func chooseInPageTabMenu(_ controller: BrowserViewController, at index: Int, _ id: String) -> Bool {
        guard let item = controller.tabMenu(for: index)?.items.first(where: { $0.identifier?.rawValue == id }), item.isEnabled,
            let action = item.action
        else { return false }
        return NSApp.sendAction(action, to: item.target, from: item)
    }

    private func browserPageRenameChecks(controller: BrowserViewController, workspace: BrowserWorkspace, page: BrowserSession) async {
        guard let index = workspace.pages.firstIndex(where: { $0 === page }) else { return check("the page to rename", false) }
        let ids = controller.tabMenu(for: index)?.items.compactMap { $0.identifier?.rawValue } ?? []
        check("a page's tab offers Rename Tab…", ids.contains("browserTabRename"), "\(ids)")
        check("…and no Use the Page's Title before a name is given", !ids.contains("browserTabUsePageTitle"))
        check("Rename Tab… is chosen", chooseInPageTabMenu(controller, at: index, "browserTabRename"))
        guard let window = controller.view.window, let sheet = window.attachedSheet, let field = controller.renameField else {
            return check("…and asks for the name on the window", false)
        }
        check("…the field starting from what the tab says", field.stringValue == page.shownTitle, field.stringValue)
        field.stringValue = "  Echo docs  "
        window.endSheet(sheet, returnCode: .alertFirstButtonReturn)
        let shown = await eventually(3) {
            guard let at = workspace.pages.firstIndex(where: { $0 === page }) else { return false }
            return page.customTitle == "Echo docs" && controller.strip.titles.indices.contains(at) && controller.strip.titles[at] == "Echo docs"
        }
        check("the tab shows the name given, trimmed", shown, "\(controller.strip.titles)")
        app.saveSession(to: SessionState.defaultURL)
        let kept = savedTabPages()?.marks?.contains { $0.title == "Echo docs" } == true
        check("…kept in the session with its page", kept, "\(String(describing: savedTabPages()))")

        // Cancelled: the name stays.
        controller.rename(page)
        if let again = window.attachedSheet {
            controller.renameField?.stringValue = "Something else"
            window.endSheet(again, returnCode: .alertSecondButtonReturn)
        }
        check("a cancelled rename changes nothing", await eventually(2) { window.attachedSheet == nil } && page.customTitle == "Echo docs")

        let at = workspace.pages.firstIndex { $0 === page } ?? index
        check("Use the Page's Title is offered", chooseInPageTabMenu(controller, at: at, "browserTabUsePageTitle"))
        let back = await eventually(3) {
            guard let now = workspace.pages.firstIndex(where: { $0 === page }) else { return false }
            return page.customTitle == nil && controller.strip.titles.indices.contains(now) && controller.strip.titles[now] == BrowserTabStrip.title(of: page)
        }
        check("…and the tab follows the page again", back, "\(controller.strip.titles)")
    }
}
#endif
