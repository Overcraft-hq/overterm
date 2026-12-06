#if E2E
import AppKit
import PDFKit

/// API-U6, in the `api` scenario: the response's body found in with Edit ▸
/// Find…, saved byte for byte, and shown by what it is — an image, a PDF, a
/// note for bytes that aren't text.
extension E2ERunner {
    /// The response text view showing a request's body.
    private func responseBodyView(in editor: EditorViewController) -> NSTextView? {
        Self.find(NSTextView.self, in: editor.requestHost, where: { $0.accessibilityIdentifier() == "apiResponseBody" })
    }

    /// After Echo's JSON answer: ⌘F's menu item opens the find bar over it, and
    /// Save Body As… writes the bytes that came, not the indented text shown.
    func apiResponseBodyChecks(_ model: APIRequestModel, editor: EditorViewController) async {
        model.responseTab = .body
        let shown = await eventually(3) { self.responseBodyView(in: editor) != nil }
        check("the response's body is a text view", shown)
        if let body = responseBodyView(in: editor), let find = menuItem("Edit", "Find…") {
            window.makeFirstResponder(body)
            check("Edit ▸ Find… reaches the response's body", perform(find))
            check(
                "…and opens its find bar", await eventually(2) { body.enclosingScrollView?.isFindBarVisible == true },
                "usesFindBar \(body.usesFindBar)")
            body.enclosingScrollView?.isFindBarVisible = false
        }
        guard let response = model.result?.response else { return check("a response to save", false) }
        let target = out("echo-body.json")
        do {
            try model.writeBody(to: target)
            check("Save Body As… writes the bytes as they came", (try? Data(contentsOf: target)) == response.body)
            check("…not the indented text the pane shows", response.display != response.text)
        } catch {
            check("Save Body As… writes the body", false, "\(error)")
        }
        check("the server's JSON gets a .json name", response.suggestedFileName.hasSuffix(".json"), response.suggestedFileName)
    }

    /// An image, a PDF and bytes of no kind, each answered to a request: shown
    /// as a picture, by PDFKit, and as a note — never as decoded text.
    func apiResponsePreviewChecks(_ server: E2EEchoServer, root: URL, editor: EditorViewController) async {
        let image = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 8, pixelsHigh: 8, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        let png = image?.representation(using: .png, properties: [:]) ?? Data()
        let page = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
        let pdf = page.dataWithPDF(inside: page.bounds)
        server.serve("/e2e/picture", type: "image/png", body: png)
        server.serve("/e2e/document", type: "application/pdf", body: pdf)
        server.serve("/e2e/blob", type: "application/octet-stream", body: Data([0x00, 0x9F, 0x92, 0x96, 0x00, 0x01]))

        guard let draft = try? app.apiWorkspace.newDraft(in: root, url: "{{baseUrl}}/e2e/picture") else {
            return check("a draft for the previews", false)
        }
        app.openInEditor(draft)
        check("the previews' request opens", await eventually(3) { editor.active?.url == draft && editor.active?.request != nil })
        guard let model = editor.active?.request else { return }
        model.responseTab = .body
        func send(_ path: String) async -> APIResponse? {
            model.setURL("{{baseUrl}}\(path)")
            model.send()
            _ = await eventually(5) { model.result?.response?.url?.path == path && !model.isSending }
            await pause(0.3)
            return model.result?.response
        }

        let picture = await send("/e2e/picture")
        check("an image/png body is an image", picture?.bodyKind == .image, "\(String(describing: picture?.bodyKind))")
        check("…shown as one, not as text", responseBodyView(in: editor) == nil)

        let document = await send("/e2e/document")
        check("a PDF body is a PDF", document?.bodyKind == .pdf)
        check(
            "…laid out by PDFKit", await eventually(2) { Self.find(PDFView.self, in: editor.requestHost, where: { $0.document != nil }) != nil })

        let blob = await send("/e2e/blob")
        check("bytes of no kind are binary", blob?.bodyKind == .binary)
        check("…said with their size, never decoded as text", responseBodyView(in: editor) == nil)
        if let blob {
            let target = out("blob.bin")
            check("…and saved as they came", (try? model.writeBody(to: target)) != nil && (try? Data(contentsOf: target)) == blob.body)
        }
        // Nothing left dirty for what follows: the draft closed unsaved, and gone.
        if let index = editor.buffers.firstIndex(where: { $0.url == draft }) { editor.removeBuffer(at: index) }
        app.apiWorkspace.discardDraft(draft)
        check(
            "the previews' draft is discarded",
            !editor.buffers.contains { $0.url == draft } && !FileManager.default.fileExists(atPath: draft.path) && !app.apiWorkspace.isDraft(draft))
    }
}
#endif
