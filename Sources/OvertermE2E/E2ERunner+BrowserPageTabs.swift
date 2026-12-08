#if E2E
import AppKit
import WebKit

/// The Browser Page's page tabs (the column's share `BrowserViewController`):
/// Rename Tab… through its sheet, its name in the strip and the session,
/// and Use the Page's Title. Pages are the echo server's on 127.0.0.1.
extension E2ERunner {
    func browserPageTabsChecks(base: String) async {
        app.showBrowserPage()
        guard let controller = app.browserPageHost.controller else { return check("the Browser Page has its browser", false) }
        let workspace = app.windowBrowserWorkspace()
        let page = workspace.newPage(URL(string: base + "/cookie/get?tabs=renamed")!)
        _ = await eventually(5) { !page.isLoading && page.url != nil }
        await browserPageRenameChecks(controller: controller, workspace: workspace, page: page)
        await browserPagePinChecks(controller: controller, workspace: workspace, page: page, base: base)
        if let index = workspace.pages.firstIndex(where: { $0 === page }) { workspace.close(index) }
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
        let saved = SessionState.load()?.browserPage
        let pinnedSaved = saved?.marks?.first?.isPinned == true && saved?.pages.first == page.url?.absoluteString
        check("the pin is kept in the session, the page first", pinnedSaved, "\(String(describing: saved))")
        check("Unpin Tab is chosen", chooseInPageTabMenu(controller, at: 0, "browserTabUnpin"))
        check("…and the page is a plain tab again", !page.isPinned && workspace.pinnedCount == 0)
        if let at = workspace.pages.firstIndex(where: { $0 === other }) { workspace.close(at) }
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
        let kept = SessionState.load()?.browserPage?.marks?.contains { $0.title == "Echo docs" } == true
        check("…kept in the session with its page", kept, "\(String(describing: SessionState.load()?.browserPage))")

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
