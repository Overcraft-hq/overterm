#if E2E
import AppKit

/// Notes: an Obsidian canvas drawn read only, its note card opening the
/// note, its link card going where Settings ▸ Browser says; a note's PDF
/// and video embeds shown from the vault.
extension E2ERunner {
    func notesCanvasChecks(notes: NotesModel, root: URL) async {
        guard let editor = app.editor else { return check("editor exists", false) }
        let made = ["Boards/Release.canvas", "Media.md", "media/spec.pdf", "media/clip.mp4"].map { root.appendingPathComponent($0) }
        defer {
            for url in made { try? FileManager.default.removeItem(at: url) }
            try? FileManager.default.removeItem(at: root.appendingPathComponent("Boards"))
            try? FileManager.default.removeItem(at: root.appendingPathComponent("media"))
            notes.reload()
        }
        for url in made { try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true) }
        // A PDF of two pages, drawn by AppKit.
        let page = NSTextView(frame: NSRect(x: 0, y: 0, width: 300, height: 400))
        page.string = "The spec's first page."
        try? page.dataWithPDF(inside: page.bounds).write(to: made[2])
        try? Data(repeating: 0, count: 64).write(to: made[3])
        let canvasText = """
            {
            \t"nodes":[
            \t\t{"id":"group","type":"group","x":-40,"y":-60,"width":760,"height":420,"label":"Release","color":"6"},
            \t\t{"id":"card","type":"text","text":"# Ship it\\n\\nAsk [[Welcome]] first.","x":0,"y":0,"width":260,"height":160},
            \t\t{"id":"plan","type":"file","file":"Projects/Plan.md","x":320,"y":0,"width":360,"height":300,"color":"4"},
            \t\t{"id":"site","type":"link","url":"https://example.test/release","x":0,"y":200,"width":260,"height":100}
            \t],
            \t"edges":[
            \t\t{"id":"e1","fromNode":"card","fromSide":"right","toNode":"plan","toSide":"left","label":"then"},
            \t\t{"id":"e2","fromNode":"card","toNode":"site","color":"1"}
            \t]
            }
            """
        try? canvasText.write(to: made[0], atomically: true, encoding: .utf8)
        try? "# Media\n\n![[spec.pdf#page=2]]\n\n![[clip.mp4]]\n".write(to: made[1], atomically: true, encoding: .utf8)
        notes.reload()
        check(
            "a canvas's cards are backlinks of its notes",
            await eventually(5) {
                notes.index.backlinks(of: "Projects/Plan.md").contains { $0.source == "Boards/Release.canvas" }
            })

        // The canvas opens drawn: its cards, its edges, the note's text in its card.
        app.openNote(made[0])
        check("a canvas opens in the editor", await eventually(3) { editor.active?.url?.lastPathComponent == "Release.canvas" })
        let buffer = editor.active
        check("drawn over its text", await eventually(3) { editor.shownCanvas != nil && editor.shownCanvas?.window != nil && editor.scrollView.isHidden })
        guard let canvas = editor.shownCanvas else { return }
        check("its cards are drawn", await eventually(8) { canvas.canvasCardsDrawn == 4 }, "\(canvas.canvasCardsDrawn)")
        var info: [String: Any] = [:]
        func readInfo() async {
            info = (try? await canvas.webView.evaluateJavaScript("OT.canvasInfo()")) as? [String: Any] ?? [:]
        }
        _ = await eventuallyAsync(5) {
            await readInfo()
            return (info["edges"] as? Int) == 2
        }
        check("its edges are drawn", (info["edges"] as? Int) == 2, "\(info)")
        let text = info["text"] as? String ?? ""
        check("a text card is Markdown, its link by name", text.contains("Ship it") && text.contains("Ask Welcome first."), text)
        check("a note card shows the note", text.contains("Back to Welcome."), text)
        check("a link card shows its address, not the page", text.contains("https://example.test/release"), text)
        var frames = -1
        _ = await eventuallyAsync(2) {
            frames = (try? await canvas.webView.evaluateJavaScript("document.querySelectorAll('iframe:not(.pdf), webview, object, embed').length")) as? Int ?? -1
            return frames == 0
        }
        check("nothing of the link is loaded in the canvas", frames == 0, "\(frames)")
        check("the eye says it is a canvas", editor.header.previewKind == .canvas, "\(editor.header.previewKind)")
        check("the canvas file is never written", (try? String(contentsOf: made[0], encoding: .utf8)) == canvasText)

        // The link card: where Settings ▸ Browser says, never fetched by the canvas.
        var opened: [(URL, Bool)] = []
        app.linkRecorder = { opened.append(($0, $1)) }
        _ = try? await canvas.webView.evaluateJavaScript("document.querySelector('[data-id=\"site\"]').click()")
        check("a link card opens where links go", await eventually(3) { opened.first?.0.absoluteString == "https://example.test/release" }, "\(opened)")
        app.linkRecorder = nil

        // The note card: pressed, the note opens in its reading view.
        _ = try? await canvas.webView.evaluateJavaScript("document.querySelector('[data-id=\"plan\"]').click()")
        check("pressing a note card opens the note", await eventually(3) { editor.active?.url?.lastPathComponent == "Plan.md" })
        check("in its reading view", await eventually(3) { editor.active?.showsPreview == true && editor.shownCanvas == nil })
        if let buffer { editor.closeBuffers([buffer], showing: editor.active) }

        // A note's PDF and video embeds: WebKit's viewer and a player, from the vault.
        app.openNote(made[1])
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Media.md" }
        if editor.active?.showsPreview != true { editor.toggleMarkdownPreview() }
        guard let reader = editor.noteReader else { return check("the reading view is made", false) }
        check("a PDF embed shows in a frame", await eventually(8) { reader.pdfsShown >= 1 }, "\(reader.pdfsShown)")
        var sources: [String: String] = [:]
        _ = await eventuallyAsync(3) {
            sources =
                (try? await reader.webView.evaluateJavaScript(
                    "({ pdf: document.querySelector('iframe.pdf')?.getAttribute('src') ?? '', video: document.querySelector('video[controls]')?.getAttribute('src') ?? '', height: String(document.querySelector('iframe.pdf')?.getBoundingClientRect().height ?? 0) })"
                )) as? [String: String] ?? [:]
            return !(sources["video"] ?? "").isEmpty
        }
        check("at its page, from the vault", sources["pdf"] == "overterm-note://vault/media/spec.pdf#page=2", "\(sources)")
        check("with room to read it", (Double(sources["height"] ?? "") ?? 0) >= 300, "\(sources)")
        check("an embedded video is a player, from the vault", sources["video"] == "overterm-note://vault/media/clip.mp4", "\(sources)")
        editor.closeBuffers(editor.buffers.filter { $0.url?.lastPathComponent == "Media.md" }, showing: editor.active)
    }
}
#endif
