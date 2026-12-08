#if E2E
import AppKit
import WebKit

/// The page in light or dark, and Capture All Sizes (BROW-N4): View ▸
/// Develop ▸ Appearance read back by the page's own `matchMedia`; then the
/// page pictured at Device Mode's iPhone, iPad, Laptop and Desktop, light
/// and dark — each PNG at its size in CSS pixels, the dark ones dark —,
/// offered to an agent, with the page a person looks at untouched: its
/// frame, scroll place, what was typed into it, its console, its history.
/// The device bar's button does the same; a page that never finishes
/// loading is pictured within the limit and said. Pages of the scenario's
/// echo server on 127.0.0.1.
extension E2ERunner {
    func browserSizeCaptureChecks(tab: Tab) async {
        guard let browser = app.browser else { return check("a browser column", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve(
            "/sizes.html", type: "text/html",
            body: Data(
                """
                <html><head><meta name="viewport" content="width=device-width, initial-scale=1"><title>Sizes</title>
                <style>html, body { margin: 0; background: #ffffff; color: #000 }
                @media (prefers-color-scheme: dark) { html, body { background: #000000; color: #fff } }
                .tall { height: 3000px }</style></head>
                <body><h1>Sizes</h1><input id="typed"><div class="tall"></div></body></html>
                """.utf8))
        server.serve(
            "/hang.html", type: "text/html",
            body: Data("<html><body><p>Never done</p><img src=\"/events?open&n=1&gap=10\"></body></html>".utf8))
        let page = URL(string: server.baseURL + "/sizes.html")!
        if app.zoomedColumn == .browser { app.setZoomed(nil) }
        app.openInBrowser(page, for: tab)
        guard let session = app.browserWorkspaces[tab.id]?.active else { return check("the tab has a page", false) }
        check("the sizes page loads", await eventually(5) { session.url == page && !session.isLoading && browser.session === session })
        let web = session.webView
        func read(_ script: String) async -> String { (try? await session.evaluate(script)) ?? "" }
        func dark() async -> Bool { await read("String(matchMedia('(prefers-color-scheme: dark)').matches)") == "true" }
        func closeSheet() async {
            app.askAgent.stop()
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }

        // View ▸ Develop ▸ Appearance: three rows, ticked as the page is.
        let follow = menuItem("browser.appearance.auto")
        let light = menuItem("browser.appearance.light")
        let darkItem = menuItem("browser.appearance.dark")
        check(
            "View ▸ Develop ▸ Appearance: Follow Overterm, Light, Dark",
            follow?.title == "Follow Overterm" && light?.title == "Light" && darkItem?.title == "Dark")
        if let follow { check("…Follow Overterm ticked by default", app.validateMenuItem(follow) && follow.state == .on) }
        let initiallyDark = await dark()
        if let darkItem {
            app.setBrowserColorScheme(darkItem)
            check("Dark: the page's prefers-color-scheme is dark", await eventuallyAsync(3) { await dark() })
            check("…ticked, the page's own, Device Mode off", app.validateMenuItem(darkItem) && darkItem.state == .on && session.device == nil)
        }
        if let light {
            app.setBrowserColorScheme(light)
            check("Light: it is light", await eventuallyAsync(3) { !(await dark()) })
        }
        if let follow {
            app.setBrowserColorScheme(follow)
            check("Follow Overterm: as it was", await eventuallyAsync(3) { await dark() == initiallyDark } && web.appearance == nil)
        }

        // The command: a menu item and a ⌘K row.
        let item = menuItem("browser.captureSizes")
        check("View ▸ Develop has Capture All Sizes for an Agent", item?.title == "Capture All Sizes for an Agent")
        if let item { check("…enabled with a page", app.validateMenuItem(item)) }
        app.showPalette(nil)
        app.palette.query = "Capture All Sizes"
        check(
            "…and a ⌘K row",
            await eventually(3) { self.app.palette.results.contains { $0.id == "menu.browser.captureSizes" || $0.command == "browser.captureSizes" } })
        app.hidePalette()

        // What a person sees, before.
        _ = await read("document.getElementById('typed').value = 'typed-not-saved'; window.scrollTo(0, 400); 'ok'")
        _ = await eventuallyAsync(3) { await self.readScroll(session) == 400 }
        let frame = web.frame
        let console = session.console.count
        let history = web.backForwardList.backList.count
        let width = await read("String(innerWidth)")
        let requests = server.connections

        let report = await app.captureSizes(of: session)
        guard let report else { return check("Capture All Sizes runs", false) }
        check("it ran without a problem", report.problem == nil && report.loaded, report.problem ?? "not loaded")
        check("…eight pictures, four sizes each light and dark", report.files.count == 8, "\(report.outcomes.map { $0.problem ?? $0.file?.lastPathComponent ?? "?" })")
        check(
            "…in a folder of the run's screenshots folder",
            report.folder.path.hasPrefix(AppEnvironment.screenshotsDirectory.path) && report.folder.lastPathComponent.hasPrefix("Sizes "))
        check("…each laid out at its size and settled", report.outcomes.allSatisfy { $0.settled && $0.laidOut == nil }, "\(report.outcomes.map { "\($0.settled) \($0.laidOut ?? [])" })")
        check(
            "…masked as an agent's screenshot is",
            report.outcomes.allSatisfy { ($0.hidden != nil) == Settings.shared.browserAgentScreenshotMasking })
        var sizes: [String] = []
        var shades: [String] = []
        for outcome in report.outcomes {
            guard let file = outcome.file, let data = try? Data(contentsOf: file), let image = NSBitmapImageRep(data: data) else {
                sizes.append("missing")
                continue
            }
            let right = image.pixelsWide == outcome.shot.preset.width && image.pixelsHigh == outcome.shot.preset.height
            sizes.append(right ? "ok" : "\(image.pixelsWide)x\(image.pixelsHigh)")
            let brightness = image.colorAt(x: image.pixelsWide - 4, y: image.pixelsHigh - 4)?.usingColorSpace(.sRGB)?.brightnessComponent ?? -1
            let expected = outcome.shot.scheme == .dark ? brightness < 0.2 : brightness > 0.8
            shades.append(expected ? "ok" : "\(outcome.shot.scheme.rawValue) \(brightness)")
        }
        check("…every PNG exactly its size in CSS pixels", sizes.allSatisfy { $0 == "ok" }, sizes.joined(separator: ", "))
        check("…the dark ones dark, the light ones light", shades.allSatisfy { $0 == "ok" }, shades.joined(separator: ", "))
        check("…the page loaded once more, off screen", server.connections > requests)

        check("Ask an Agent opens with the brief", await eventually(5) { self.app.askAgent.isOpen })
        let brief = app.askAgent.selection
        check(
            "…naming every picture and the sizes",
            report.files.allSatisfy { brief.contains($0.path) } && brief.contains("Laptop, 1280 × 800, dark") && brief.contains("light and dark"), brief)
        await closeSheet()

        // The page a person looks at: as it was.
        check("the visible page's frame unchanged", web.frame == frame, "\(web.frame) vs \(frame)")
        check("…its scroll place", await readScroll(session) == 400)
        check("…what was typed into it", await read("document.getElementById('typed').value") == "typed-not-saved")
        check("…its width and scheme", await read("String(innerWidth)") == width && web.appearance == nil && session.device == nil)
        check("…not loaded again, nothing new in its console", web.backForwardList.backList.count == history && session.console.count == console && web.url == page)
        check(
            "…and the offscreen view gone",
            BrowserSizeCapture.isRunning == false && !NSApp.windows.contains { $0.contentView?.subviews.contains { $0.accessibilityIdentifier() == "browserSizeCapture" } == true })

        // Device Mode's bar: its button does the same.
        app.toggleBrowserDeviceMode(nil)
        check("Device Mode's bar has Capture All Sizes", await eventually(3) { !browser.deviceBar.isHidden && browser.deviceBar.captureButton.superview != nil })
        browser.deviceBar.capturePressed()
        check("…which pictures the page and opens Ask an Agent", await eventually(30) { self.app.askAgent.isOpen })
        await closeSheet()
        check("…the device still the iPhone", session.device?.presetID == "iPhone" && abs(web.frame.width / browser.pageContainer.deviceScale - 393) < 0.01)
        app.toggleBrowserDeviceMode(nil)
        _ = await eventually(3) { session.device == nil }

        // A page that never finishes loading: pictured within the limit, said.
        let limits = (BrowserSizeCapture.loadLimit, BrowserSizeCapture.settleLimit)
        BrowserSizeCapture.loadLimit = 1
        BrowserSizeCapture.settleLimit = 2
        defer { (BrowserSizeCapture.loadLimit, BrowserSizeCapture.settleLimit) = limits }
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-sizes-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let started = Date()
        let hung = await BrowserSizeCapture.capture(
            url: URL(string: server.baseURL + "/hang.html")!, store: web.configuration.websiteDataStore, userAgent: nil, javaScriptDisabled: false,
            masking: [], shots: Array(BrowserSizeCapture.shots.prefix(1)), into: scratch)
        let took = Date().timeIntervalSince(started)
        check("a page that never finishes loading isn't waited on", took < 8 && !hung.loaded && hung.problem == nil, "\(took) s, loaded \(hung.loaded)")
        check("…its picture taken all the same", hung.files.count == 1 && FileManager.default.fileExists(atPath: hung.files.first?.path ?? ""))
        let said = BrowserAgentBrief.sizes(hung, page: URL(string: server.baseURL + "/hang.html"), title: "", masked: true)
        check("…and the brief says it was still loading", said.text.contains("still loading after 1 s"), said.text)
    }

    private func readScroll(_ session: BrowserSession) async -> Int {
        Int((try? await session.evaluate("String(Math.round(scrollY))")) ?? "") ?? -1
    }
}
#endif
