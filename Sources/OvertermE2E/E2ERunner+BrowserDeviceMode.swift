#if E2E
import AppKit
import WebKit

/// Device Mode (#149): on from View ▸ Develop with an iPhone at 3x, read by
/// the page itself — `innerWidth`, `devicePixelRatio`, `matchMedia` —
/// rotated, another device chosen from the bar, colour scheme, print media
/// and the device's user agent, then the Web Inspector docked with the
/// device keeping its size, and off giving the column's width back. A page
/// of the scenario's echo server on 127.0.0.1: nothing leaves the machine.
extension E2ERunner {
    func browserDeviceModeChecks(tab: Tab) async {
        guard let browser = app.browser else { return check("a browser column", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve(
            "/device.html", type: "text/html",
            body: Data(
                """
                <html><head><meta name="viewport" content="width=device-width, initial-scale=1"><title>device</title></head>
                <body><h1>Device</h1></body></html>
                """.utf8))
        let page = URL(string: server.baseURL + "/device.html")!
        if app.zoomedColumn == .browser { app.setZoomed(nil) }
        app.openInBrowser(page, for: tab)
        guard let session = app.browserWorkspaces[tab.id]?.active else { return check("the tab has a page", false) }
        check("the device page loads", await eventually(5) { session.url == page && !session.isLoading && browser.session === session })
        let web = session.webView

        func read(_ script: String) async -> String { (try? await session.evaluate(script)) ?? "" }
        func size() async -> String { await read("innerWidth + 'x' + innerHeight") }
        func ratio() async -> Double { Double(await read("String(devicePixelRatio)")) ?? 0 }
        func width() async -> Int { Int(await read("String(innerWidth)")) ?? 0 }
        func media(_ query: String) async -> Bool { await read("String(matchMedia('\(query)').matches)") == "true" }
        /// The page read after `condition` holds (or times out): what it says, for the record.
        func expect(_ label: String, _ timeout: TimeInterval = 5, _ condition: () async -> Bool) async {
            let ok = await eventuallyAsync(timeout, condition)
            let said = "\(await size()) at \(await ratio()), container \(browser.pageContainer.frame), web \(web.frame)"
            check(label, ok, said)
        }
        let screenRatio = Double(web.window?.backingScaleFactor ?? 2)

        // The menu item, a command and a ⌘K row; enabled with a page.
        let item = menuItem("browser.deviceMode")
        check("View ▸ Develop has Device Mode", item != nil && item?.title == "Device Mode")
        if let item { check("…enabled with a page, off", app.validateMenuItem(item) && item.state == .off) }
        app.showPalette(nil)
        app.palette.query = "Device Mode"
        check(
            "…and a ⌘K row",
            await eventually(3) { self.app.palette.results.contains { $0.id == "menu.browser.deviceMode" || $0.command == "browser.deviceMode" } })
        app.hidePalette()

        // On: an iPhone at 3x by default.
        app.toggleBrowserDeviceMode(nil)
        check("Device Mode on: an iPhone", session.device?.presetID == "iPhone" && session.device?.pixelRatio == 3)
        check(
            "…its bar over the page, the toolbar's phone lit",
            await eventually(3) {
                browser.view.layoutSubtreeIfNeeded()
                return !browser.deviceBar.isHidden && browser.deviceBar.frame.height > 40 && browser.deviceButton.accessibilityValue() as? String == "on"
            }, "bar \(browser.deviceBar.frame), hidden \(browser.deviceBar.isHidden)")
        if let item { check("…its menu item ticked", app.validateMenuItem(item) && item.state == .on) }
        await expect("the page reads the iPhone's width", 5) { await width() == 393 }
        await expect("…and a pixel ratio of 3", 5) { abs(await ratio() - 3) < 0.01 }
        check(
            "…its frame the device's, centred in the column (or scaled to fit, said)",
            abs(web.frame.width / browser.pageContainer.deviceScale - 393) < 0.01 && abs(web.frame.midX - browser.pageContainer.bounds.midX) < 1
                && (browser.pageContainer.deviceScale == 1) == (browser.deviceBar.scaleLabel.stringValue == "100%"),
            "frame \(web.frame), container \(browser.pageContainer.bounds), scale \(browser.pageContainer.deviceScale), said \(browser.deviceBar.scaleLabel.stringValue)")

        // Rotated, then another device from the bar.
        browser.deviceBar.rotatePressed()
        await expect("rotated, the page reads the iPhone's height as its width", 5) { await width() == 852 }
        await expect("…still at 3x") { abs(await ratio() - 3) < 0.01 }
        browser.deviceBar.rotatePressed()
        browser.deviceBar.choose("iPhoneSE")
        await expect("iPhone SE from the bar: 375 wide", 5) { await width() == 375 }
        await expect("…at its own 2x", 5) { abs(await ratio() - 2) < 0.01 }
        check("…the bar says so", browser.deviceBar.widthField.stringValue == "375" && browser.deviceBar.presetButton.titleOfSelectedItem == "iPhone SE")
        browser.deviceBar.choose("iPhone")

        // Colour scheme and print media.
        guard var mode = session.device else { return check("still on", false) }
        mode.colorScheme = .dark
        session.setDeviceMode(mode)
        await expect("Dark: prefers-color-scheme is dark", 3) { await media("(prefers-color-scheme: dark)") }
        mode.colorScheme = .light
        session.setDeviceMode(mode)
        await expect("Light: it is light", 3) { await media("(prefers-color-scheme: light)") }
        mode.colorScheme = .auto
        mode.printMedia = true
        session.setDeviceMode(mode)
        await expect("Print: print media", 3) { await media("print") }
        mode.printMedia = false
        session.setDeviceMode(mode)
        await expect("…and screen again", 3) { await media("screen") }

        // The device's user agent, and what User Agent had back.
        let before = await read("navigator.userAgent")
        mode.deviceUserAgent = true
        session.setDeviceMode(mode)
        await expect("Device user agent: the page loads again as iPhone's Safari", 5) {
            let agent = await read("navigator.userAgent")
            return !session.isLoading && agent.contains("iPhone")
        }
        mode.deviceUserAgent = false
        session.setDeviceMode(mode)
        await expect("…off, what User Agent had", 5) {
            let agent = await read("navigator.userAgent")
            return !session.isLoading && agent == before
        }
        await expect("…still the iPhone's width after the reload", 5) { await width() == 393 }

        // The Web Inspector docked: the device keeps its size.
        let inspector = BrowserInspector(web)
        if inspector.isAvailable {
            browser.showInspector()
            let docked = await eventually(8) { inspector.isOpen && browser.inspectorDocked?.page != nil }
            check("the inspector opens docked beside the page", docked, "\(browser.inspectorDocked.map { "\($0)" } ?? "nothing read")")
            await expect("…and the page still reads the iPhone's width and ratio") {
                let width = await width()
                let ratio = await ratio()
                return width == 393 && abs(ratio - 3) < 0.01
            }
            check(
                "…the device inside what the inspector left, scaled to fit when it must",
                browser.pageContainer.bounds.insetBy(dx: -1, dy: -1).contains(web.frame) || browser.pageContainer.deviceScale == 1,
                "web \(web.frame), container \(browser.pageContainer.bounds)")
            browser.toggleInspector()
            _ = await eventually(5) { !inspector.isOpen }
            if app.zoomedColumn == .browser { app.setZoomed(nil) }
            _ = await columnsSettled()
        }

        // Off from the toolbar: everything as it was.
        browser.toggleDeviceMode()
        check("Device Mode off from the toolbar", await eventually(3) { session.device == nil && browser.deviceBar.isHidden })
        check("…the page fills the column again", await eventually(3) { web.frame == browser.pageContainer.bounds }, "\(web.frame)")
        await expect("…and reads the column's width back", 5) { await width() == Int(browser.pageContainer.bounds.width) }
        await expect("…at the screen's own ratio", 5) { abs(await ratio() - screenRatio) < 0.01 }
        let screen = await media("screen")
        check("…in screen media, the column's scheme", screen && web.appearance == nil && web.mediaType == nil)
        if let item { check("…its menu item unticked", app.validateMenuItem(item) && item.state == .off) }

        // Without the private pixel-ratio call: the control greyed, with why.
        let kept = BrowserDeviceEmulation.scaleFactorSelector
        BrowserDeviceEmulation.scaleFactorSelector = "_overtermNoSuchSelector:"
        app.toggleBrowserDeviceMode(nil)
        check(
            "without WebKit's pixel-ratio call, 1x/2x/3x greyed and why said",
            await eventually(3) { !browser.deviceBar.ratioControl.isEnabled && browser.deviceBar.noteLabel.stringValue.contains("Pixel ratio") },
            browser.deviceBar.noteLabel.stringValue)
        app.toggleBrowserDeviceMode(nil)
        check("…and off again", await eventually(3) { session.device == nil && web.frame == browser.pageContainer.bounds })
        BrowserDeviceEmulation.scaleFactorSelector = kept
    }
}
#endif
