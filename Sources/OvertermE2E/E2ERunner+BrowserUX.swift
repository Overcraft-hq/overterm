#if E2E
import AppKit

/// The browser column's UX items (issue-tracker#78), run inside the
/// `browser` scenario: each asks the window and the views, or sends the
/// menu's own actions — never the system's input.
extension E2ERunner {
    /// BROW-U3: the address field from anywhere, and ⌘K's rows.
    func browserFocusAddressChecks(tab: Tab, second: URL) async {
        app.closeBrowser()
        check("the column is shut", await eventually(2) { self.app.browserItem?.isCollapsed == true })
        app.focusBrowserAddress(nil)
        check(
            "Focus the Browser's Address opens the column on the browser",
            await eventually(2) { self.app.browserItem?.isCollapsed == false && self.app.browserColumn?.mode == .web })
        check(
            "…with the keyboard in the address field",
            await eventually(2) { (self.window.firstResponder as? NSTextView)?.delegate === self.app.browser?.address },
            "\(window.firstResponder.map { "\(Swift.type(of: $0))" } ?? "nothing")")
        app.focusBrowserAddress(nil)
        check("asked again, it never shuts the column (⇧⌘B does)", app.browserItem?.isCollapsed == false)
        check("it is a command, in the menu", KeyCommands.byID["browser.focusAddress"] != nil && KeyCommands.byID["browser.focusAddress"]?.defaultKey == nil)

        let items = app.browserPaletteItems()
        guard let open = items.first(where: { $0.id == "a.openInBrowser" }) else { return check("⌘K offers Open in Browser…", false) }
        check("⌘K offers Open in Browser…, with a field for the address", open.placeholders == ["address"])
        open.perform(true, ["address": second.absoluteString])
        check(
            "…which opens what is typed in this tab's browser",
            await eventually(5) { self.app.browserWorkspaces[tab.id]?.pages.contains { $0.url?.lastPathComponent == second.lastPathComponent } == true },
            "\(app.browserWorkspaces[tab.id]?.pages.map { $0.url?.absoluteString ?? "-" } ?? [])")
    }
}
#endif
