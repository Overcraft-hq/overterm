#if E2E
import AppKit
import WebKit

/// The element picker (BROW-N2): pick mode on from View ▸ Develop, the
/// element under the pointer outlined, a pick — made through the function
/// the picker's own world exposes, never a pointer — opening Ask an Agent
/// with its selector, role, source guess, HTML without what a field holds
/// and a picture cut to it; a frame's element, another origin's frame; the
/// page unable to reach the picker, a message outside pick mode dropped;
/// and the cut right in Device Mode's scaled view. A page of the
/// scenario's echo server on 127.0.0.1.
extension E2ERunner {
    func browserElementPickerChecks(tab: Tab) async {
        guard let browser = app.browser else { return check("a browser column", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let typed = "picker-typed-value-4471"
        let note = "picker-note-text-9920"
        server.serve(
            "/picker.html", type: "text/html",
            body: Data(
                """
                <html><head><meta name="viewport" content="width=device-width, initial-scale=1"><title>Picker</title>
                <style>body { margin: 0; font: 14px sans-serif } .at { position: absolute; left: 20px; box-sizing: border-box; margin: 0 }</style></head><body>
                <button id="save" class="at" style="top: 20px; width: 120px; height: 32px" data-insp-path="src/Save.tsx:9:2:button"
                  onclick="window.clicked = (window.clicked || 0) + 1">Save draft</button>
                <form data-testid="login-form" class="at" style="top: 70px; width: 220px; height: 160px">
                  <input name="email" value="\(typed)" style="width: 100px"><textarea style="display: block; width: 100px; height: 20px">\(note)</textarea></form>
                <iframe id="inner" class="at" style="top: 250px; width: 200px; height: 70px; border: 0"
                  srcdoc="<body style='margin:0'><button id='in' style='margin:10px;width:100px;height:30px'>Inside</button></body>"></iframe>
                <iframe id="other" class="at" sandbox style="top: 340px; width: 200px; height: 50px; border: 0" srcdoc="<p>other</p>"></iframe>
                </body></html>
                """.utf8))
        let page = URL(string: server.baseURL + "/picker.html")!
        if app.zoomedColumn == .browser { app.setZoomed(nil) }
        app.openInBrowser(page, for: tab)
        guard let session = app.browserWorkspaces[tab.id]?.active else { return check("the tab has a page", false) }
        check("the picker's page loads", await eventually(5) { session.url == page && !session.isLoading && browser.session === session })
        let responder = window.firstResponder
        defer { if let responder { window.makeFirstResponder(responder) } }

        /// In the picker's own world, as the app calls it.
        func picker(_ script: String) async -> String {
            let value = try? await session.webView.callAsyncJavaScript(script, arguments: [:], in: nil, contentWorld: BrowserElementPick.world)
            return value.map { "\($0)" } ?? "nil"
        }
        func read(_ script: String) async -> String { (try? await session.evaluate(script)) ?? "" }
        func closeSheet() async {
            app.askAgent.stop()
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }
        /// Pick mode on by the window's command, then the script's pick.
        func pick(_ label: String, _ script: String) async -> String {
            app.pickBrowserElement(nil)
            guard await eventually(5, { session.isPickingElement }),
                await eventuallyAsync(5, { await picker("return String(!!window.__overtermPicker)") == "true" })
            else {
                check("\(label): pick mode comes on", false)
                return ""
            }
            let made = await picker(script)
            let opened = await eventually(8) { self.app.askAgent.isOpen }
            check("\(label): the pick opens Ask an Agent", made == "true" && opened, "pick said \(made)")
            let layer = await read("String(!!document.querySelector('[data-overterm-picker]'))")
            check("\(label): …and pick mode ends, its layer gone", !session.isPickingElement && layer == "false")
            return app.askAgent.selection
        }
        /// The picture a brief names, as pixels.
        func picture(_ brief: String) -> NSBitmapImageRep? {
            guard let line = brief.components(separatedBy: "\n").first(where: { $0.hasPrefix("Picture of it") }), let colon = line.range(of: "): ") else { return nil }
            return (try? Data(contentsOf: URL(fileURLWithPath: String(line[colon.upperBound...])))).flatMap { NSBitmapImageRep(data: $0) }
        }

        // The command: a menu item and a ⌘K row, the toolbar's button.
        let item = menuItem("browser.pickElement")
        check("View ▸ Develop has Pick an Element for an Agent", item?.title == "Pick an Element for an Agent")
        if let item { check("…enabled with a page, off", app.validateMenuItem(item) && item.state == .off) }
        check("the toolbar has the picker's button, off", browser.pickButton.superview != nil && browser.pickButton.accessibilityValue() as? String == "off")
        app.showPalette(nil)
        app.palette.query = "Pick an Element"
        check(
            "…and a ⌘K row",
            await eventually(3) { self.app.palette.results.contains { $0.id == "menu.browser.pickElement" || $0.command == "browser.pickElement" } })
        app.hidePalette()

        // Outside pick mode nothing on the picker's handler counts.
        let forged = "window.webkit.messageHandlers.\(BrowserElementPicker.handler).postMessage({type: 'pick', token: 'x', payload: '{\"tag\":\"b\",\"path\":[],\"html\":\"\"}'}); return 'sent'"
        let ignoredBefore = session.pickMessagesIgnored
        _ = await picker(forged)
        check(
            "a pick message while pick mode is off is ignored",
            await eventually(3) { session.pickMessagesIgnored == ignoredBefore + 1 } && !app.askAgent.isOpen && window.attachedSheet == nil && !session.isPickingElement)

        // On: the layer over the page, the button lit, the item ticked.
        app.pickBrowserElement(nil)
        check(
            "pick mode on: the toolbar's button lit",
            await eventually(5) { session.isPickingElement && browser.pickButton.accessibilityValue() as? String == "on" })
        check("…its layer over the page", await eventuallyAsync(5) { await read("String(!!document.querySelector('[data-overterm-picker]'))") == "true" })
        if let item { check("…its menu item ticked", app.validateMenuItem(item) && item.state == .on) }
        check("…and said at the page's foot", browser.saying.contains("Click an element"), browser.saying)
        let hover = await picker("return window.__overtermPicker.hover('#save')")
        check(
            "the element under the pointer is outlined",
            hover.contains("\"tag\":\"button\"") && hover.contains("\"shown\":true") && hover.contains("\"width\":120") && hover.contains("\"height\":32"), hover)
        // The page's own scripts see neither the picker nor its handler.
        let seen = await read(
            "String(typeof window.__overtermPicker) + ' ' + String(!!(window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.\(BrowserElementPicker.handler)))")
        check("the page can reach neither the picker nor its handler", seen == "undefined false", seen)
        let ignoredOn = session.pickMessagesIgnored
        _ = await picker(forged)
        check(
            "…and a message without this pick mode's token is ignored",
            await eventually(3) { session.pickMessagesIgnored == ignoredOn + 1 } && session.isPickingElement && !app.askAgent.isOpen)
        // The toolbar's button again: off, the layer gone.
        browser.toggleElementPick()
        check(
            "the toolbar's button turns pick mode off",
            await eventually(3) { !session.isPickingElement && browser.pickButton.accessibilityValue() as? String == "off" })
        check("…its layer gone", await eventuallyAsync(3) { await read("String(!!document.querySelector('[data-overterm-picker]'))") == "false" })

        // A pick: the button, by its id, with what a dev build says of its source.
        let backing = window.backingScaleFactor
        var brief = await pick("the button", "return String(window.__overtermPicker.pick('#save'))")
        check("…with its selector", brief.contains("Selector: #save\n"), String(brief.prefix(500)))
        check("…its role and name", brief.contains("Role: button, named “Save draft”"), String(brief.prefix(500)))
        check("…its box", brief.contains("Box: x 20, y 20, 120 × 32"), String(brief.prefix(500)))
        check("…its source, said as a guess", brief.contains("Source (a guess, from `data-insp-path` on the element; check it): src/Save.tsx:9:2"), String(brief.prefix(700)))
        check("…its HTML", brief.contains("<button id=\"save\"") && brief.contains("Save draft</button>"), brief)
        let padded = 2 * BrowserElementPicker.padding
        if let image = picture(brief) {
            // The page is at the window's own scale: the box and its padding, in the screen's pixels.
            check(
                "…and a picture cut to it and its padding",
                abs(CGFloat(image.pixelsWide) - (120 + padded) * backing) <= 2 && abs(CGFloat(image.pixelsHigh) - (32 + padded) * backing) <= 2,
                "\(image.pixelsWide) × \(image.pixelsHigh) at \(backing)x")
        } else {
            check("…and a picture cut to it", false, brief)
        }
        check("…named for the element", app.askAgent.subject?.hasPrefix("<button>") == true, app.askAgent.subject ?? "none")
        await closeSheet()

        // A form by its test id: nothing a field holds leaves the page.
        brief = await pick("the form", "return String(window.__overtermPicker.pick('[data-testid=\"login-form\"]'))")
        check("…by its test id", brief.contains("Selector: [data-testid=\"login-form\"]\n"), String(brief.prefix(500)))
        check("…its HTML there, the input without its value", brief.contains("<input name=\"email\""), brief)
        check("…what was typed into its fields left out", !brief.contains(typed) && !brief.contains(note), brief)
        await closeSheet()

        // A frame of the page's own origin: the element inside it.
        brief = await pick("in a frame", "return String(window.__overtermPicker.pickAt(60, 275))")
        check("…the element inside, and the frame said", brief.contains("Inside a frame: #inner") && brief.contains("Selector: #in\n"), String(brief.prefix(500)))
        check("…its box in the page's viewport", brief.contains("Box: x 30, y 260, 100 × 30"), String(brief.prefix(500)))
        await closeSheet()

        // Another origin's frame: the frame element, said.
        brief = await pick("another origin's frame", "return String(window.__overtermPicker.pickAt(60, 360))")
        check(
            "…the frame element itself, said", brief.contains("Inside a frame from another origin") && brief.contains("Selector: #other\n") && !brief.contains("<p>other"),
            String(brief.prefix(500)))
        await closeSheet()

        // Device Mode: the page scaled or not, the cut is the element's.
        app.toggleBrowserDeviceMode(nil)
        check(
            "Device Mode on for the picker's page",
            await eventuallyAsync(5) {
                let width = await read("String(innerWidth)")
                return session.device != nil && width == "393"
            })
        browser.view.layoutSubtreeIfNeeded()
        // The picture has the device's pixels: its ratio a CSS pixel, whatever scale the view is drawn at.
        let ratio = CGFloat(Double(await read("String(devicePixelRatio)")) ?? 0)
        let scale = browser.pageContainer.deviceScale
        brief = await pick("in Device Mode", "return String(window.__overtermPicker.pick('#save'))")
        check("…its box still in the page's CSS pixels", brief.contains("Box: x 20, y 20, 120 × 32"), String(brief.prefix(500)))
        if let image = picture(brief) {
            check(
                "…the picture cut to the element, in the device's pixels",
                ratio > 0 && abs(CGFloat(image.pixelsWide) - (120 + padded) * ratio) <= 3 && abs(CGFloat(image.pixelsHigh) - (32 + padded) * ratio) <= 3,
                "\(image.pixelsWide) × \(image.pixelsHigh) at a ratio of \(ratio), view scale \(scale), screen \(backing)x")
        } else {
            check("…the picture cut to the element, in the device's pixels", false, brief)
        }
        await closeSheet()
        app.toggleBrowserDeviceMode(nil)
        _ = await eventually(3) { session.device == nil && session.webView.frame == browser.pageContainer.bounds }

        // A new page ends pick mode.
        app.pickBrowserElement(nil)
        _ = await eventually(5) { session.isPickingElement }
        session.reload()
        check("a reload ends pick mode", await eventually(5) { !session.isPickingElement && browser.pickButton.accessibilityValue() as? String == "off" })
    }
}
#endif
