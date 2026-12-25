#if E2E
import AppKit
import WebKit

/// View ▸ Develop (browser analysis, Stage 7): the items enabled with a
/// page; a user agent, JavaScript and images switched and read back by the
/// page and its server — the echo server on 127.0.0.1, nothing leaves the
/// machine; a web archive and a PDF written to the scenario's folder; Empty
/// Caches keeping cookies; Open in Safari and in the simulator recorded,
/// never opened.
extension E2ERunner {
    func browserDevelopChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let base = server.baseURL
        server.serve(
            "/develop.html", type: "text/html",
            body: Data(
                """
                <html><head><title>js-off</title></head><body><h1>Develop</h1>
                <img id="i" src="/pixel.png">
                <script>document.title = 'js-on'</script>
                </body></html>
                """.utf8))
        let pixel = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 4, pixelsHigh: 4, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        server.serve("/pixel.png", type: "image/png", body: pixel?.representation(using: .png, properties: [:]) ?? Data())

        // The menu's items, by the commands' ids: View ▸ Develop.
        let ids = [
            "browser.disableJavaScript", "browser.disableImages", "browser.emptyCaches", "browser.saveWebArchive", "browser.savePDF",
            "browser.print", "browser.openInSafari", "browser.userAgentOther",
        ]
        func items(_ menu: NSMenu?) -> [NSMenuItem] {
            (menu?.items ?? []).flatMap { [$0] + items($0.submenu) }
        }
        let all = items(NSApp.mainMenu)
        let develop = ids.compactMap { id in all.first { $0.identifier?.rawValue == id } }

        // Browser UX stage 2: one row — the menus at its end, no tool
        // shown as a button by default; a switch in Settings shows one.
        if let browser = app.browser {
            check("the toolbar shows no tool's button by default", browser.toolbarShown.isEmpty, "\(browser.toolbarShown)")
            check("…its ✦ and ⋯ menus are there", !browser.agentMenuButton.isHidden && !browser.developMenuButton.isHidden)
            let toolbarItems = items(browser.developToolbarMenu())
            check(
                "…⋯ holds View ▸ Develop's commands",
                ids.allSatisfy { id in toolbarItems.contains { $0.identifier?.rawValue == id } }, "\(toolbarItems.compactMap(\.identifier?.rawValue))")
            check(
                "…✦ holds the agent's hand-offs",
                browser.agentMenu().items.compactMap(\.identifier?.rawValue).starts(with: ["browserAgentMenu.ask", "browserAgentMenu.pick", "browserAgentMenu.askWhy"]))
            Settings.shared.set("browser.toolbarInspector", .bool(true))
            check("a switch shows Web Inspector as a button", await eventually(3) { browser.toolbarShown == [.inspector] }, "\(browser.toolbarShown)")
            Settings.shared.set("browser.toolbarInspector", nil)
            check("…and off again", await eventually(3) { browser.toolbarShown.isEmpty })
        }
        check("View ▸ Develop has its items", develop.count == ids.count, "\(develop.compactMap(\.identifier?.rawValue))")
        // Safari's inspector rows open Develop, each a command (and so a ⌘K row).
        let developMenu = all.first { $0.submenu?.title == "Develop" }?.submenu
        let inspectorRows = (developMenu?.items ?? []).prefix { !$0.isSeparatorItem }.compactMap(\.identifier?.rawValue)
        check(
            "Develop starts with the inspector's rows",
            inspectorRows == ["browser.inspector", "browser.console", "browser.pageSource", "browser.selectElement", "browser.timeline"], "\(inspectorRows)")
        let presets = all.filter { $0.action == #selector(TerminalWindowController.setBrowserUserAgent(_:)) }
        check("User Agent lists Default and Safari's nine", presets.count == 10, "\(presets.map(\.title))")

        let page = URL(string: base + "/develop.html")!
        app.openInBrowser(page, for: tab)
        guard let session = app.browserWorkspaces[tab.id]?.active else { return check("the tab has a page", false) }
        check(
            "the page loads, its script running", await eventually(5) { session.url == page && !session.isLoading && session.title == "js-on" },
            session.title)
        check("Develop acts on the tab's page", app.developPage === session)
        let enabled = develop.filter { app.validateMenuItem($0) }
        check("…and its items are enabled with a page", enabled.count == develop.count, "\(enabled.compactMap(\.identifier?.rawValue))")
        // ⌘K: each row found by its title, as the person types it.
        app.showPalette(nil)
        var missing: [String] = []
        for id in inspectorRows + ids {
            guard let title = all.first(where: { $0.identifier?.rawValue == id })?.title else {
                missing.append(id)
                continue
            }
            app.palette.query = title
            let found = await eventually(3) { self.app.palette.results.contains { $0.id == "menu.\(id)" || $0.command == id } }
            if !found { missing.append(id) }
        }
        app.hidePalette()
        check("every Develop row is a ⌘K row while a page shows", missing.isEmpty, "missing \(missing)")
        let preview = all.first { $0.identifier?.rawValue == "browser.openInTechnologyPreview" }
        if let preview { _ = app.validateMenuItem(preview) }
        check(
            "Technology Preview's row shows only when it is installed",
            preview?.isHidden == !BrowserOpenIn.installed().contains(.technologyPreview))

        // User agent: what the page and its server are told.
        guard let iPhone = presets.first(where: { $0.title == "Safari — iOS — iPhone" }), let agent = iPhone.representedObject as? String else {
            return check("an iPhone preset", false)
        }
        app.setBrowserUserAgent(iPhone)
        let echo = URL(string: base + "/echo-ua")!
        session.load(echo)
        _ = await eventually(5) { session.url == echo && !session.isLoading }
        var heard = ""
        var told = ""
        for _ in 0..<50 {
            heard = (try? await session.evaluate("document.body.innerText")) ?? ""
            told = (try? await session.evaluate("navigator.userAgent")) ?? ""
            if heard.contains("iPhone") { break }
            await pause(0.1)
        }
        check("the server hears the chosen user agent", heard.contains(agent.replacingOccurrences(of: "/", with: "\\/")) || heard.contains(agent), heard)
        check("…and the page reads it", told == agent, told)
        check("…its row ticked", app.validateMenuItem(iPhone) && iPhone.state == .on)
        if let byDefault = presets.first(where: { $0.representedObject == nil }) {
            app.setBrowserUserAgent(byDefault)
            _ = await eventually(5) { !session.isLoading }
            let back = (try? await session.evaluate("navigator.userAgent")) ?? ""
            check("Default gives WebKit's own back", session.develop.userAgent == nil && !back.contains("iPhone"), back)
        }

        // JavaScript off: the page's script doesn't run; Overterm's still do.
        session.load(page)
        _ = await eventually(5) { session.url == page && !session.isLoading && session.title == "js-on" }
        app.toggleBrowserJavaScript(nil)
        check(
            "Disable JavaScript: the page's script no longer runs",
            await eventually(5) { session.develop.javaScriptDisabled && !session.isLoading && session.title == "js-off" }, session.title)
        app.toggleBrowserJavaScript(nil)
        check("…and on again it does", await eventually(5) { !session.develop.javaScriptDisabled && session.title == "js-on" }, session.title)

        // Images off: the image never loads.
        func imageWidth() async -> String { (try? await session.evaluate("String(document.getElementById('i').naturalWidth)")) ?? "" }
        check("the image loads first", await eventuallyAsync(5) { await imageWidth() == "4" })
        app.toggleBrowserImages(nil)
        _ = await eventually(5) { session.develop.imagesDisabled }
        await pause(0.3)
        _ = await eventually(5) { !session.isLoading }
        check("Disable Images: the image is blocked", await eventuallyAsync(5) { await imageWidth() == "0" })
        app.toggleBrowserImages(nil)
        _ = await eventually(5) { !session.develop.imagesDisabled }
        check("…and on again it loads", await eventuallyAsync(5) { await imageWidth() == "4" })

        // Save as Web Archive and as PDF, to the scenario's folder.
        let archive = scratch.appendingPathComponent("develop.webarchive")
        try? (try? await session.webArchive())?.write(to: archive)
        let archived = (try? Data(contentsOf: archive)) ?? Data()
        let plist = (try? PropertyListSerialization.propertyList(from: archived, format: nil)) as? [String: Any]
        check("a web archive is written", plist?["WebMainResource"] != nil, "\(archived.count) bytes")
        let pdf = scratch.appendingPathComponent("develop.pdf")
        try? (try? await session.pdf())?.write(to: pdf)
        let pdfData = (try? Data(contentsOf: pdf)) ?? Data()
        check("a PDF is written", pdfData.starts(with: Data("%PDF".utf8)), "\(pdfData.count) bytes")

        // Empty Caches: caches go, cookies stay.
        let store = session.webView.configuration.websiteDataStore
        let setCookie = URL(string: base + "/cookie/set?develop=kept")!
        session.load(setCookie)
        _ = await eventually(5) { session.url == setCookie && !session.isLoading }
        await BrowserCaches.empty(store)
        let cached = await store.dataRecords(ofTypes: BrowserCaches.types)
        let cookies = await store.httpCookieStore.allCookies()
        check("Empty Caches empties the caches", cached.isEmpty, "\(cached.map(\.displayName))")
        check("…and keeps the cookies", cookies.contains { $0.name == "develop" && $0.value == "kept" }, "\(cookies.map(\.name))")

        // Open in Safari and in the simulator: recorded, never opened.
        session.load(page)
        _ = await eventually(5) { session.url == page && !session.isLoading }
        let before = BrowserOpenIn.recorded.count
        app.openBrowserPageInSafari(nil)
        check(
            "Open in Safari is recorded with the address only",
            await eventually(3) { BrowserOpenIn.recorded.count == before + 1 }
                && BrowserOpenIn.recorded.last?.target == "com.apple.Safari" && BrowserOpenIn.recorded.last?.url == page,
            "\(BrowserOpenIn.recorded.suffix(1))")
        if Settings.shared.simulatorEnabled {
            app.openBrowserPageInSimulator(nil)
            check(
                "Open in Simulator is recorded, simctl never run",
                BrowserOpenIn.recorded.last?.target == "simulator" && BrowserOpenIn.recorded.last?.url == page)
        }
    }
}
#endif
