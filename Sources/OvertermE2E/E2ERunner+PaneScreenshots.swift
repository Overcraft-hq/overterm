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

    /// Screenshot masking, stage 2: the simulator's camera masks by OCR.
    /// No device need be booted: a picture rendered here, with a token and
    /// the tab's secret env value in it, goes through the same function the
    /// camera hands the device's screen to (`keepScreenshot`).
    func simulatorMaskChecks(_ simulator: SimulatorViewController, tab: Tab) async {
        let secret = "sim-secret-value-5678"
        let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789"
        tab.terminal.kubePodEnv = [(key: "SIM_API_TOKEN", value: secret)]
        defer { tab.terminal.kubePodEnv = [] }
        let values = simulator.secretValues()
        check("the simulator's camera reads the selected tab's secret env values", values.contains(secret))
        check(
            "…and its help says it reads by OCR and ⌥-click takes it unmasked", simulator.cameraButton.toolTip?.contains("OCR") == true && simulator.cameraButton.toolTip?.contains("⌥-click") == true)

        let (png, parts) = Self.renderLines([["Token", token], ["Env", secret], ["Nothing", "secret", "here"]])
        let unmasked = simulator.lastScreenshot
        await simulator.keepScreenshot(png, source: "Rendered device", masking: values)
        if let why = await Self.screenshotOCRFailure() {
            // A Mac whose Vision can't build its accurate model (CI's):
            // the masking can't read, so the picture must not leave.
            check(
                "where this Mac's OCR can't read, no picture is kept and why is said",
                simulator.lastScreenshot == unmasked && simulator.lastScreenshotError == why, simulator.lastScreenshotError ?? "no error")
            unverifiedHere("the rendered picture is kept, masked", "this Mac's OCR can't read: \(why)")
        } else {
            guard let file = simulator.lastScreenshot, let shot = simulator.lastShot else {
                return check("the rendered picture is kept, masked", false, simulator.lastScreenshotError ?? "")
            }
            let image = (try? Data(contentsOf: file)).flatMap { NSBitmapImageRep(data: $0)?.cgImage }
            let bytes = image.map(ScreenshotMask.rgba) ?? []
            func boxed(_ rect: CGRect) -> Bool { ScreenshotMask.isBox(bytes, width: image?.width ?? 0, x: Int(rect.midX), y: Int(rect.midY)) }
            let seen = [boxed(parts[0][1]), boxed(parts[1][1]), boxed(parts[0][0]), parts[2].contains(where: boxed)]
            check(
                "the token and the env value are boxed by what OCR read — the words beside them and the plain line not", seen == [true, true, false, false],
                "\(seen)")
            check("…counted", shot.masked && shot.hidden == 2, shot.caption)
            let thumbnail = Self.find(ScreenshotThumbnailView.self, in: simulator.view) { _ in true }
            check(
                "…its thumbnail says how many and that OCR may miss some", thumbnail?.caption == "2 regions hidden · read by OCR, may miss some",
                thumbnail?.caption ?? "none")
            thumbnail?.removeFromSuperview()
        }

        await simulator.keepScreenshot(png, source: "Rendered device", masking: nil)
        check("⌥-click: the screen as it shows, nothing boxed", simulator.lastShot?.masked == false && simulator.lastShot?.png == png)
        Self.find(ScreenshotThumbnailView.self, in: simulator.view) { _ in true }?.removeFromSuperview()

        let before = simulator.lastScreenshot
        await simulator.keepScreenshot(Data("not a picture".utf8), source: "Rendered device", masking: values)
        check("a picture OCR can't read never leaves, and why is said", simulator.lastScreenshot == before && simulator.lastScreenshotError != nil)
    }

    /// Why the app's OCR masking (`ScreenshotOCR`) can't read on this Mac,
    /// or nil when it can: a rendered line through the same recognition.
    /// Only a recognition failure counts — Vision's accurate model can't be
    /// built on CI's virtual Mac (a nil error, `_GenericObjCError 0`), and
    /// the masking fails closed there, as designed.
    static func screenshotOCRFailure() async -> String? {
        let (png, _) = renderLines([["Overterm", "reads", "this"]])
        do {
            _ = try await ScreenshotOCR.masked(png, values: [])
            return nil
        } catch let failure as ScreenshotOCR.Failure {
            if case .recognition = failure { return failure.localizedDescription }
            return nil
        } catch {
            return nil
        }
    }

    /// Black text on white, a row each line; where each word is (pixels,
    /// top-left origin).
    static func renderLines(_ lines: [[String]], width: Int = 1400, rowHeight: Int = 120) -> (png: Data, parts: [[CGRect]]) {
        let height = rowHeight * (lines.count + 1)
        guard
            let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return (Data(), []) }
        context.setFillColor(.white)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedSystemFont(ofSize: 44, weight: .regular), .foregroundColor: NSColor.black]
        let space = NSAttributedString(string: " ", attributes: attributes).size().width
        var parts: [[CGRect]] = []
        for (row, words) in lines.enumerated() {
            var x: CGFloat = 40
            let baseline = CGFloat(height - rowHeight * (row + 1))
            var rects: [CGRect] = []
            for word in words {
                let text = NSAttributedString(string: word, attributes: attributes)
                let size = text.size()
                text.draw(at: CGPoint(x: x, y: baseline))
                rects.append(CGRect(x: x, y: CGFloat(height) - baseline - size.height, width: size.width, height: size.height))
                x += size.width + space
            }
            parts.append(rects)
        }
        NSGraphicsContext.restoreGraphicsState()
        return (context.makeImage().flatMap(ScreenshotMask.png) ?? Data(), parts)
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
