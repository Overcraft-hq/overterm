#if E2E
import AppKit

/// Browser Stage 4: the rail's Browser panel. Hidden, it builds nothing
/// however the pages change; shown, each section has its rows — the Browser
/// Page's, this tab's, the checkout's other tabs', the tab's servers (a
/// container's published port among them) and the simulator, pinned and
/// recently closed — and a press opens each one's own place: full size by
/// default (`browser.opensIn`), beside the terminal when set so or from a
/// row's Open Beside, and full size whenever the full size is in the strip. Pinned and closed addresses are kept in this run's
/// support folder and read back as the next launch would; a Private Page
/// is in neither. Pages are an echo server's on 127.0.0.1.
extension E2ERunner {
    package func browserPanelChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the panel's echo server starts", false, "\(error)") }
        defer { server.stop() }
        let base = server.baseURL
        let panel = app.browserPanel
        app.store.select(tab)
        guard let workspace = app.browserWorkspace(for: tab) else { return check("the tab has a browser", false) }

        // Hidden: nothing built, whatever changes.
        app.sidebarPanel.panel = .files
        check("on another panel, the Browser panel isn't on screen", await eventually(3) { !panel.panelVisible })
        let builtBefore = panel.builds
        app.openInBrowser(URL(string: base + "/cookie/get?panel=hidden")!, for: tab, newPage: true)
        _ = await eventually(5) { workspace.active?.isLoading == false && workspace.active?.url?.query == "panel=hidden" }
        await pause(0.3)
        check("hidden, it builds nothing while pages open and load", panel.builds == builtBefore, "\(builtBefore) → \(panel.builds)")

        // Shown: built, this tab's pages listed.
        app.showBrowserPanel(nil)
        check("View ▸ Browser Panel shows it", await eventually(3) { self.app.sidebarPanel.panel == .browser && panel.panelVisible })
        check("…and builds it at once", panel.builds > builtBefore)
        check("the rail's globe is its icon", SidebarPanel.shown.contains(.browser) && SidebarPanel.browser.symbol == "globe")
        check(
            "This Tab lists the tab's page", await eventually(3) { panel.rows(.thisTab).contains { $0.url?.query == "panel=hidden" } },
            "\(panel.rows(.thisTab).map(\.spoken))")

        // Browser UX: a page opened full size is the tab's, locked (🔒) —
        // listed with This Tab's, its press opening the browser on it.
        let docs = URL(string: base + "/cookie/get?panel=docs")!
        app.showBrowserPage(docs)
        guard let selected = app.store.selected, let pageWorkspace = app.browserWorkspace(for: selected) else { return check("full size has pages", false) }
        _ = await eventually(5) { pageWorkspace.active?.url == docs && pageWorkspace.active?.isLoading == false }
        let notes = URL(string: base + "/cookie/get?panel=notes")!
        pageWorkspace.newPage(notes)
        _ = await eventually(5) { pageWorkspace.active?.url == notes && pageWorkspace.active?.isLoading == false }
        app.hideOverlay()
        check(
            "This Tab lists the pages opened full size, the locked one marked",
            await eventually(3) {
                panel.rows(.thisTab).contains { $0.url == docs && $0.symbol == BrowserPanel.lockedSymbol } && panel.rows(.thisTab).contains { $0.url == notes }
            },
            "\(panel.rows(.thisTab).map(\.spoken))")
        if let row = panel.rows(.thisTab).first(where: { $0.url == docs }), case .tabPage(_, let index) = row.target {
            app.openBrowserPanelRow(row)
            check("a press on one shows the browser on it", await eventually(3) { pageWorkspace.activeIndex == index })
        } else {
            check("a This Tab row for the locked page", false)
        }

        // This tab's row: the terminal back, the column on the page.
        workspace.newPage(URL(string: base + "/cookie/get?panel=second")!)
        _ = await eventually(5) { workspace.active?.url?.query == "panel=second" && workspace.active?.isLoading == false }
        if let row = await rowWhen(.thisTab, { $0.url?.query == "panel=hidden" }), case .tabPage(_, let index) = row.target {
            check("a page row opens in either size", row.opensInEitherSize)
            app.openBrowserPanelRow(row)
            check(
                "by default a press opens it full size, in the strip's Browser tab, the column never popped open",
                await eventually(3) { self.app.isBrowserFullSize && workspace.activeIndex == index && self.app.browserItem?.isCollapsed != false })
            app.openBrowserPanelRow(row, size: .beside)
            check(
                "its menu's Open Beside opens the column on it, over the full size",
                await eventually(3) {
                    self.app.store.showingOverlay == nil && self.app.browserItem?.isCollapsed == false && workspace.activeIndex == index
                })
        } else {
            check("a This Tab row for the page", false, "\(panel.rows(.thisTab).map(\.spoken))")
        }
        // From here, beside the terminal, as someone who set it so.
        Settings.shared.set("browser.opensIn", .string("column"))
        defer { Settings.shared.set("browser.opensIn", nil) }

        // Another tab of this checkout: its pages, by tab; a press goes there.
        app.newTab(nil)
        guard let other = app.store.selected, other !== tab else { return check("a second tab", false) }
        _ = await eventually(5) { other.checkoutSource?.root.standardizedFileURL == tab.checkoutSource?.root.standardizedFileURL }
        let otherURL = URL(string: base + "/cookie/get?panel=other")!
        app.openInBrowser(otherURL, for: other, newPage: true)
        app.store.select(tab)
        if let row = await rowWhen(.otherTabs, { $0.url == otherURL }) {
            app.openBrowserPanelRow(row)
            check(
                "Other Tabs of This Checkout lists it, and a press selects that tab with its column",
                await eventually(3) { self.app.store.selected === other && self.app.browserItem?.isCollapsed == false && self.app.browser?.workspace?.active?.url == otherURL })
        } else {
            check("Other Tabs of This Checkout lists the other tab's page", false, "\(panel.sections.map(\.title))")
        }
        app.store.select(tab)

        // Servers: the tab's, a container's published one; beside the terminal by default.
        let port = Int(server.port)
        tab.containerPorts = [ListeningPort(pid: 0, process: "web", port: port, address: "127.0.0.1", container: "app-web-1", host: "127.0.0.1")]
        if let row = await rowWhen(.servers, { $0.title == "web" && $0.subtitle.contains("docker") }) {
            check("a container's published port is a server, named by its service", row.symbol == "shippingbox" && row.subtitle.hasPrefix(":\(port)"), row.spoken)
            let pagesBefore = workspace.pages.count
            app.openBrowserPanelRow(row)
            check(
                "…and opens beside the terminal, in the tab's browser",
                await eventually(5) { workspace.pages.count == pagesBefore + 1 && workspace.active?.url?.port == port && self.app.store.showingOverlay == nil })
            // Open in Safari: recorded in an isolated run, never the person's Safari.
            let recorded = BrowserOpenIn.recorded.count
            app.browserPanelActions.openInSafari(row.url!)
            check(
                "…Open in Safari hands Safari the address alone", await eventually(3) { BrowserOpenIn.recorded.count == recorded + 1 && BrowserOpenIn.recorded.last?.url == row.url })
            // Saved: beside, as set — but full size while the full size is in the strip.
            app.browserPanelActions.pin(row.url!, "Web", BrowserProfile.defaultID)
            if let pinned = await rowWhen(.pinned, { $0.url == row.url }) {
                app.showBrowserPage()
                app.hideOverlay()
                let pageCount = pageWorkspace.pages.count
                app.openBrowserPanelRow(pinned)
                check(
                    "with the full size in the strip, a saved address opens there and selects it, whatever the setting",
                    await eventually(5) {
                        self.app.store.showingOverlay == .browser && pageWorkspace.pages.count == pageCount + 1 && pageWorkspace.active?.url == row.url
                            && self.app.browserItem?.isCollapsed != false
                    })
                app.closeOverlay(.browser)
                _ = await eventually(3) { !self.app.isBrowserFullOpen }
                // Opened full size it started locked, in every tab's browser: closed for what follows.
                if let index = pageWorkspace.pages.lastIndex(where: { $0.url == row.url }) { pageWorkspace.close(index) }
            } else {
                check("Save Address puts it in Saved", false, "\(panel.rows(.pinned).map(\.spoken))")
            }
        } else {
            check("the tab's container port is in Servers", false, "\(panel.rows(.servers).map(\.spoken))")
        }
        tab.containerPorts = []
        if Settings.shared.simulatorEnabled {
            check("the simulator has its row", panel.rows(.servers).contains { $0.target == .simulator })
        }

        // Recently Closed: a closed page, reopened where it was; a Private Page never.
        if let index = workspace.pages.firstIndex(where: { $0.url?.query == "panel=second" }) { workspace.close(index) }
        let secret = workspace.newPrivatePage(URL(string: base + "/cookie/get?panel=secret")!)
        _ = await eventually(5) { secret.url?.query == "panel=secret" && !secret.isLoading }
        workspace.close(workspace.pages.firstIndex { $0 === secret } ?? workspace.activeIndex)
        if let row = await rowWhen(.recentlyClosed, { $0.url?.query == "panel=second" }) {
            check("a Private Page is never in Recently Closed", !panel.rows(.recentlyClosed).contains { $0.url?.query == "panel=secret" })
            let pagesBefore = workspace.pages.count
            app.openBrowserPanelRow(row)
            check(
                "a press reopens it beside the terminal, as set",
                await eventually(5) { workspace.pages.count == pagesBefore + 1 && workspace.active?.url?.query == "panel=second" })
            check("…and it leaves the list", await eventually(3) { !panel.rows(.recentlyClosed).contains { $0.url?.query == "panel=second" } })
        } else {
            check("a closed page is in Recently Closed", false, "\(panel.rows(.recentlyClosed).map(\.spoken))")
        }
        let book = BrowserAddressStore.shared.book
        check("nor ever a visited address", !book.recent.contains { $0.url.contains("panel=secret") })
        check("the address field suggests visited addresses", book.suggestions(for: "127.0.0.1").contains { $0.url.contains("panel=") }, "\(book.recent.map(\.url))")

        // Kept in this run's support folder, read back as the next launch would.
        for url in [notes, docs] { if let index = pageWorkspace.pages.firstIndex(where: { $0.url == url }) { pageWorkspace.close(index) } }
        BrowserAddressStore.shared.saveNow()
        let file = AppEnvironment.browserAddressesFile
        let real = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Overterm")
        check(
            "the address book is this run's support folder's, never the person's",
            file.path.hasPrefix(AppEnvironment.supportDirectory.path) && !file.path.hasPrefix(real.path), file.path)
        let relaunched = BrowserAddressStore(file: file)
        check(
            "after a relaunch, the pinned address is still pinned",
            relaunched.book.pinned.contains { $0.url.hasSuffix(":\(port)") || $0.url.hasSuffix(":\(port)/") }, "\(relaunched.book.pinned)")
        check(
            "…and the page closed full size is still in Recently Closed, as the tab's",
            relaunched.book.closed.contains { $0.url == notes.absoluteString && $0.place == .tab }, "\(relaunched.book.closed)")
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        check("…and the file holds nothing of the Private Page", !text.contains("panel=secret"))

        // The header's New Private Page: a private page in the tab, beside the terminal.
        app.browserPanelActions.newPrivatePage()
        check("New Private Page opens one beside the terminal", await eventually(3) { workspace.active?.isPrivate == true })
        if let index = workspace.pages.firstIndex(where: \.isPrivate) { workspace.close(index) }

        // The header's ⋯ ▸ Browser Opens: a ticked pair, the setting — and the browser showing moved with it.
        func opensIn() -> String? { Settings.shared.value("browser.opensIn")?.string }
        app.browserPanelActions.chooseSize(.full)
        check("⋯ ▸ Browser Opens ▸ Full Size sets where pages open", opensIn() == "page", "\(opensIn() ?? "nil")")
        check("…and moves the browser beside the terminal to full size", await eventually(3) { self.app.isBrowserFullSize })
        app.browserPanelActions.chooseSize(.beside)
        check("⋯ ▸ Browser Opens ▸ Beside the Terminal sets it back", opensIn() == "column", "\(opensIn() ?? "nil")")
        check(
            "…and puts the same browser beside the terminal, the full size's chip gone, not selected",
            await eventually(3) {
                self.app.store.showingOverlay == nil && self.app.browserItem?.isCollapsed == false && self.app.browserColumn?.isLent == false
                    && !self.app.isBrowserFullOpen && self.app.browser?.opensFullSize == false
            })
        // The owner's case: the full size in the strip but not on screen, nothing beside.
        app.closeBrowser()
        app.showBrowserPage()
        _ = await eventually(3) { self.app.isBrowserFullSize }
        app.hideOverlay()
        _ = await eventually(3) { self.app.store.showingOverlay == nil }
        check("(the full size in the strip, nothing shown)", app.isBrowserFullOpen && app.browserItem?.isCollapsed != false)
        app.browserPanelActions.chooseSize(.beside)
        check(
            "with no browser showing, Beside the Terminal only says where the next page opens — the hidden chip no longer forcing full size",
            opensIn() == "column" && !app.isBrowserFullOpen && app.browserItem?.isCollapsed != false
                && Settings.shared.browserOpenSize(for: .panel, fullOpen: app.isBrowserFullOpen) == .beside)
        app.browserPanelActions.chooseSize(.full)
        await pause(0.3)
        check(
            "…and Full Size likewise, nothing opened",
            opensIn() == "page" && app.store.showingOverlay == nil && app.browserItem?.isCollapsed != false)
        if let menu = app.browser?.developToolbarMenu() {
            let ticked = menu.items.filter { $0.identifier?.rawValue.hasPrefix("browserDevelopMenu.opens.") == true }
            check(
                "the browser's own ⋯ has the same pair, the setting ticked",
                ticked.map(\.title) == ["Full Size", "Beside the Terminal"] && ticked.map(\.state) == [.on, .off], "\(ticked.map(\.title))")
        }
        Settings.shared.set("browser.opensIn", .string("column"))

        // Hidden again: nothing built.
        app.sidebarPanel.panel = .files
        _ = await eventually(3) { !panel.panelVisible }
        let hiddenBuilds = panel.builds
        workspace.newPage(URL(string: base + "/cookie/get?panel=later")!)
        BrowserAddressStore.shared.pin(URL(string: base + "/later")!, title: "Later")
        await pause(0.3)
        check("hidden again, nothing is built", panel.builds == hiddenBuilds, "\(hiddenBuilds) → \(panel.builds)")
        BrowserAddressStore.shared.unpin(URL(string: base + "/later")!)
        app.closeTabsWithoutAsking([other])
        app.showBrowserPanel(nil)
    }

    /// The row of `section` that `matches`, once the panel has built it.
    private func rowWhen(_ section: BrowserPanel.SectionID, _ matches: @escaping (BrowserPanel.Row) -> Bool) async -> BrowserPanel.Row? {
        _ = await eventually(5) { self.app.browserPanel.rows(section).contains(where: matches) }
        return app.browserPanel.rows(section).first(where: matches)
    }

    /// Settings ▸ General ▸ Sidebar's check: the Browser panel reads nothing
    /// while another panel shows, and gives way with the browser off.
    package func sidebarBrowserPanelChecks() async {
        let panel = app.browserPanel
        check("the browser's globe is in the rail", SidebarPanel.shown.contains(.browser))
        app.sidebarPanel.panel = .files
        _ = await eventually(3) { !panel.panelVisible }
        let before = panel.builds
        app.newTab(nil)
        let added = app.store.selected
        await pause(0.3)
        defer { if let added { app.closeTabsWithoutAsking([added]) } }
        check("on Files, the Browser panel builds nothing as tabs come", panel.builds == before, "\(before) → \(panel.builds)")
        app.showBrowserPanel(nil)
        check("shown, it builds", await eventually(3) { panel.panelVisible && panel.builds > before })
        Settings.shared.set("browser.enabled", .bool(false))
        check("Browser off: its icon goes", await eventually(3) { !SidebarPanel.shown.contains(.browser) })
        check("…and the sidebar on it shows Files", await eventually(3) { self.app.sidebarPanel.panel == .files && !panel.panelVisible })
        Settings.shared.set("browser.enabled", nil)
        check("on again, it comes back", await eventually(3) { SidebarPanel.shown.contains(.browser) })
    }
}
#endif
