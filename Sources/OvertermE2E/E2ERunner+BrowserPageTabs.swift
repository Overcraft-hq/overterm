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
        if let index = workspace.pages.firstIndex(where: { $0 === page }) { workspace.close(index) }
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
