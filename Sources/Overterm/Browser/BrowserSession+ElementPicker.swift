import AppKit
import WebKit

/// Pick mode on a page (`BrowserElementPicker`): started and stopped here,
/// its answers taken only while it is on.
extension BrowserSession {
    /// Pick mode on: the script's layer over the page, a token only it
    /// knows. False when the page has nothing to pick from or the script
    /// didn't start.
    @discardableResult
    package func startElementPick() async -> Bool {
        guard webView.url != nil, !isSuspended else { return false }
        let token = UUID().uuidString
        pickToken = token
        isPickingElement = true
        do {
            _ = try await webView.callAsyncJavaScript(
                BrowserElementPicker.startScript, arguments: ["token": token], in: nil, contentWorld: BrowserElementPick.world)
        } catch {
            if pickToken == token { endElementPick() }
            return false
        }
        // Stopped, or the page left, while the script started.
        return pickToken == token
    }

    /// Pick mode off, the layer taken off the page.
    package func stopElementPick() {
        guard isPickingElement || pickToken != nil else { return }
        endElementPick()
        webView.callAsyncJavaScript(BrowserElementPicker.stopScript, arguments: [:], in: nil, in: BrowserElementPick.world, completionHandler: nil)
    }

    /// Pick mode is over on this side: nothing the handler hears counts.
    func endElementPick() {
        pickToken = nil
        if isPickingElement { isPickingElement = false }
    }

    /// A message on the picker's handler. Dropped unless pick mode is on,
    /// it comes from the page's own frame in the picker's world, and it
    /// carries this pick mode's token: the page can't reach the handler,
    /// and nothing left over from an earlier pick mode opens a sheet.
    func pickMessage(_ body: [String: Any], mainFrame: Bool, world: WKContentWorld) {
        guard isPickingElement, mainFrame, world == BrowserElementPick.world, let token = pickToken, body["token"] as? String == token else {
            pickMessagesIgnored += 1
            return
        }
        switch body["type"] as? String {
        case "cancel": endElementPick()
        case "pick":
            guard let json = body["payload"] as? String, let data = json.data(using: .utf8),
                let pick = try? JSONDecoder().decode(BrowserElementPicker.Pick.self, from: data)
            else {
                pickMessagesIgnored += 1
                return
            }
            endElementPick()
            onElementPicked?(self, pick)
        default: pickMessagesIgnored += 1
        }
    }

    /// The scale the page is drawn at in its column: Device Mode's, else 1.
    package var viewScale: CGFloat { (webView.superview as? BrowserPageContainer)?.deviceScale ?? 1 }

    /// The page's viewport in CSS pixels: what the pick's script read, else
    /// the view's size over its scale.
    package func viewport(of pick: BrowserElementPicker.Pick) -> CGSize {
        if pick.vw > 0, pick.vh > 0 { return CGSize(width: pick.vw, height: pick.vh) }
        return BrowserElementPicker.viewport(viewSize: webView.bounds.size, scale: viewScale)
    }
}
