#if E2E
import AppKit
import GhosttyKit

/// BROW-G4: the camera buttons of the browser's and the simulator's
/// toolbars. The picture goes to the clipboard (an isolated run's own) and
/// stays as a file in this run's screenshots folder, shown small in the
/// pane's corner to be dragged out.
extension E2ERunner {
    func browserCameraChecks() async {
        guard let browser = app.browser else { return check("the window has a browser", false) }
        check("the browser's toolbar has a camera", browser.cameraButton.identifier?.rawValue == "browserScreenshot")
        check("…lit while a page shows", browser.cameraButton.isEnabled)
        browser.takeScreenshot()
        await shotChecks("browser", taken: { browser.lastScreenshot }, pane: browser.view)
    }

    /// Screenshot masking, stage 1: a page with a password field, a token
    /// in its text and the tab's secret env value — boxed in the camera's
    /// picture and in `browser_screenshot`'s, the plain text not, and the
    /// count said by both. `tool`: an MCP call from the tab's pane.
    func browserMaskChecks(tab: Tab, tool: (String) async -> [String: Any]?) async {
        guard let browser = app.browser, let workspace = app.browserWorkspaces[tab.id] else { return check("the tab has a browser", false) }
        let secret = "shot-secret-value-1234"
        tab.terminal.kubePodEnv = [(key: "SHOT_API_TOKEN", value: secret)]
        defer { tab.terminal.kubePodEnv = [] }
        let page = scratch.appendingPathComponent("secrets.html")
        try? """
        <html><head><title>Secrets</title><style>body{font:28px -apple-system,sans-serif;margin:20px} span{display:inline-block}</style></head><body>
        <p>Password <input id="pw" type="password" value="hunter2hunter2" style="width:220px;height:36px;font-size:24px"></p>
        <p>Token: <span id="tok">ghp_abcdefghijklmnopqrstuvwxyz0123456789</span> ok</p>
        <p>Env: <span id="env">\(secret)</span> end</p>
        <p><span id="plain">Nothing secret here at all</span></p>
        </body></html>
        """.write(to: page, atomically: true, encoding: .utf8)
        app.openInBrowser(page, for: tab, newPage: true)
        guard let session = workspace.active,
            await eventually(5, { session.url?.lastPathComponent == "secrets.html" && !session.isLoading && browser.session === session })
        else { return check("the secrets page loads", false) }
        await pause(0.3)
        // Where each element is, in the viewport, as the page lays it out.
        let placed =
            (try? await session.evaluate(
                "JSON.stringify([innerWidth].concat(['pw','tok','env','plain'].map(id => { const r = document.getElementById(id).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })))"
            )).flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [Any] } ?? []
        let width = placed.first as? Double ?? 0
        let centres = placed.dropFirst().compactMap { $0 as? [Double] }
        guard width > 0, centres.count == 4 else { return check("the secrets page says where its elements are", false, "\(placed)") }
        func boxes(_ png: Data?) -> [Bool]? {
            guard let png, let image = NSBitmapImageRep(data: png)?.cgImage else { return nil }
            let bytes = ScreenshotMask.rgba(image)
            let scale = Double(image.width) / width
            return centres.map { ScreenshotMask.isBox(bytes, width: image.width, x: Int($0[0] * scale), y: Int($0[1] * scale)) }
        }

        let before = browser.lastScreenshot
        browser.takeScreenshot(masked: true)
        guard await eventually(5, { browser.lastScreenshot != before || browser.lastScreenshotError != nil }), let file = browser.lastScreenshot
        else { return check("the camera takes the secrets page", false, browser.lastScreenshotError ?? "") }
        let camera = boxes(try? Data(contentsOf: file))
        check(
            "the camera's picture boxes the password field, the token and the env value — the plain text not",
            camera == [true, true, true, false], "\(camera ?? [])")
        check("…and counts them", browser.lastShot?.hidden == 3 && browser.lastShot?.masked == true, "\(browser.lastShot?.hidden ?? -1)")
        let thumbnail = Self.find(ScreenshotThumbnailView.self, in: browser.view) { _ in true }
        check("…its thumbnail says so", thumbnail?.caption == "3 regions hidden", thumbnail?.caption ?? "none")
        thumbnail?.removeFromSuperview()
        check("…and the camera's help says ⌥-click takes it unmasked", browser.cameraButton.toolTip?.contains("⌥-click") == true)

        browser.takeScreenshot(masked: false)
        check("⌥-click: the page as it shows", await eventually(5) { browser.lastShot?.masked == false })
        check("…nothing boxed", boxes(browser.lastScreenshot.flatMap { try? Data(contentsOf: $0) }) == [false, false, false, false])
        Self.find(ScreenshotThumbnailView.self, in: browser.view) { _ in true }?.removeFromSuperview()

        let content = (await tool("browser_screenshot"))?["content"] as? [[String: Any]] ?? []
        let agent = boxes((content.first?["data"] as? String).flatMap { Data(base64Encoded: $0) })
        check("browser_screenshot's picture is boxed the same", agent == [true, true, true, false], "\(agent ?? [])")
        let said = content.last?["text"] as? String ?? ""
        check("…and its reply says how many, never that it is all", said.hasPrefix("3 regions hidden") && said.contains("may miss some"), said)
        if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
    }

    func simulatorCameraChecks(_ simulator: SimulatorViewController) async {
        check(
            "the simulator's camera is lit while its screen shows",
            await eventually(3) { simulator.cameraButton.isEnabled }, "\(simulator.mirrorStatus)")
        simulator.takeScreenshot()
        await shotChecks("simulator", taken: { simulator.lastScreenshot }, pane: simulator.view, wait: 25)
    }

    private func shotChecks(_ name: String, taken: @escaping () -> URL?, pane: NSView, wait: Double = 5) async {
        let arrived = await eventually(wait) { taken() != nil }
        guard arrived, let file = taken() else { return check("the \(name)'s camera takes a picture", false) }
        let data = (try? Data(contentsOf: file)) ?? Data()
        check(
            "the \(name)'s picture is a PNG file in this run's screenshots folder",
            file.path.hasPrefix(AppEnvironment.screenshotsDirectory.path) && data.starts(with: [0x89, 0x50, 0x4E, 0x47]) && data.count > 1000,
            file.path)
        let clipboard = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD)
        check(
            "…on the run's clipboard, as the image and as the file",
            clipboard?.data(forType: .png) == data && clipboard?.string(forType: .fileURL) == file.absoluteString)
        let thumbnail = Self.find(ScreenshotThumbnailView.self, in: pane) { _ in true }
        check("…and shown small in the pane's corner, to drag out", thumbnail?.file == file)
        thumbnail?.removeFromSuperview()
    }
}
#endif
