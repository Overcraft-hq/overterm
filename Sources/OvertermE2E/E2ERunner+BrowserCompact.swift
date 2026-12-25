#if E2E
import AppKit

/// Compact tabs (browser UX, Safari's): the pages fill the toolbar's row
/// and the one showing is the address — its domain at rest, the whole
/// address to edit on ⌘L or a click. Run inside the `browser` scenario,
/// asking the views — never the system's input.
extension E2ERunner {
    func browserCompactRowChecks(tab: Tab, page: URL) async {
        Settings.shared.set("browser.tabRow", nil)
        Settings.shared.set("browser.opensIn", .string("column"))
        defer { Settings.shared.set("browser.opensIn", nil) }
        app.openInBrowser(page, for: tab, newPage: true)
        guard let browser = app.browser, let workspace = app.browserWorkspaces[tab.id] else { return check("a browser for the compact row", false) }
        _ = await eventually(5) { browser.session?.url?.lastPathComponent == page.lastPathComponent }
        window.makeFirstResponder(browser.session?.webView)
        let compact = await eventually(3) { browser.tabLayout == .compact || browser.tabLayout == .compactFolded }
        check("compact is the default: the page showing is the address", compact, "\(browser.tabLayout)")
        check(
            "…the address's well is the page showing's tab, in the strip",
            browser.address.superview.map { $0.isDescendant(of: browser.strip) } == true
                && browser.address.superview?.identifier?.rawValue == "browserTab-\(workspace.activeIndex)")
        check("…the editable field is still `browserAddress`", browser.address.identifier?.rawValue == "browserAddress")
        // The keyboard on the page (once its web view is in the window): the address lets go.
        let resting = await eventually(3) {
            if browser.address.currentEditor() != nil { self.window.makeFirstResponder(browser.session?.webView) }
            return !browser.addressRest.isHidden && browser.address.isHidden
        }
        check(
            "at rest it says the domain, not the address", resting && browser.addressRest.domain == page.lastPathComponent,
            "rest hidden \(browser.addressRest.isHidden), editing \(browser.address.currentEditor() != nil), \(browser.addressRest.domain)")
        check(
            "…its one mark is the site menu's button, beside the domain",
            browser.siteButton.isDescendant(of: browser.addressRest) && Self.views(in: browser.addressRest).filter { $0 is NSImageView && !$0.isHidden }.isEmpty,
            "site button in \(browser.siteButton.superview.map { String(describing: type(of: $0)) } ?? "nothing")")
        let active = workspace.activeIndex
        check(
            "…and the page's title is never said twice: no other tab for the page showing",
            browser.strip.compactStyles.indices.contains(active) && browser.strip.compactStyles[active] == .address
                && Self.views(in: browser.strip).filter { $0.identifier?.rawValue == "browserTab-\(active)" }.count == 1,
            "\(browser.strip.compactStyles)")

        // ⌘L (Focus the Browser's Address): the whole address, selected, to edit.
        browser.focusAddress()
        let editing = await eventually(2) { browser.address.currentEditor() != nil && !browser.address.isHidden && browser.addressRest.isHidden }
        check("⌘L turns it into the whole address to edit", editing && browser.address.stringValue == browser.session?.url?.absoluteString)
        let selected = (browser.address.currentEditor() as? NSTextView).map { $0.selectedRange().length == ($0.string as NSString).length } ?? false
        check("…its text selected", selected)
        check(
            "…the site button at the field's start while it is edited",
            browser.siteButton.superview === browser.address.superview && browser.siteButton.frame.maxX <= browser.address.frame.minX + 1,
            "\(browser.siteButton.frame) / \(browser.address.frame)")
        window.makeFirstResponder(browser.session?.webView)
        check("let go, the domain again", await eventually(2) { !browser.addressRest.isHidden && browser.address.isHidden })

        // The pages fill the row: one spans it; with three, the one showing is the widest.
        let pagesBefore = workspace.pages.count
        if browser.tabLayout == .compact, let field = browser.address.superview {
            if pagesBefore == 1 {
                await pause(0.3)
                check(
                    "one page: the address spans the row", abs(field.frame.width - (browser.strip.bounds.width - 34)) < 3,
                    "\(field.frame.width) of \(browser.strip.bounds.width)")
            }
            for query in ["a", "b"] { workspace.newPage(URL(string: page.absoluteString + "?compact=\(query)")) }
            workspace.select(workspace.pages.count - 1)
            _ = await eventually(3) { browser.strip.compactStyles.count == workspace.pages.count }
            await pause(0.3)
            let tabs = Self.views(in: browser.strip).filter { $0.identifier?.rawValue.hasPrefix("browserTab-") == true && $0 !== field }
            check(
                "several: the others share the row, the page showing gets more",
                !tabs.isEmpty && tabs.allSatisfy { $0.frame.width < field.frame.width },
                "\(tabs.map(\.frame.width)) / \(field.frame.width)")
            for _ in 0..<2 { workspace.close(workspace.pages.count - 1) }
        } else {
            note("compact row: the browser is narrow here, the others folded — the widths are the unit tests'")
        }

        // The other arrangement stays: the address, then the pages beside it.
        Settings.shared.set("browser.tabRow", .string("split"))
        let split = await eventually(3) { browser.tabLayout == .inline || browser.tabLayout == .folded }
        check(
            "`split`: the address back in the toolbar, always the address",
            split && browser.address.superview?.isDescendant(of: browser.strip) == false
                && !browser.address.isHidden && browser.addressRest.isHidden, "\(browser.tabLayout)")
        Settings.shared.set("browser.tabRow", nil)
        check("compact again: in the row", await eventually(3) { browser.address.superview?.isDescendant(of: browser.strip) == true })
    }

    private static func views(in view: NSView) -> [NSView] { view.subviews + view.subviews.flatMap(views(in:)) }
}
#endif
