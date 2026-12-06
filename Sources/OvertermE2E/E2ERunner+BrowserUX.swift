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

    /// BROW-U4: a server started while the empty column shows is offered
    /// at once, not after a tab switch — and ⌘K has a row for it (U3).
    func browserPortsChecks() async {
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab for a server", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        if app.browserItem?.isCollapsed != false { app.focusBrowserAddress(nil) }
        check(
            "the new tab's column is the empty one", await eventually(3) { self.app.browser?.workspace == nil && self.app.browser?.offeredPorts.isEmpty == true },
            "\(app.browser?.offeredPorts ?? [])")
        let port = Self.freePort()
        await runAndExpect(
            "nc -l 127.0.0.1 \(port) >/dev/null 2>&1 & echo up > \(out("browser-port").path)", file: out("browser-port"), content: "up",
            "a server starts with the column open")
        check(
            "its port is offered without a tab switch", await eventually(15) { self.app.browser?.offeredPorts.contains(port) == true },
            "offered \(app.browser?.offeredPorts ?? []), the tab's \(tab.ports.map(\.port))")
        check(
            "…and ⌘K has a row to open it", app.browserPaletteItems().contains { $0.title.hasSuffix(":\(port) in Browser") },
            app.browserPaletteItems().map(\.title).joined(separator: ", "))
    }
}
#endif
