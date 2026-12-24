#if E2E
import AppKit
import WebKit
import GhosttyKit

/// Notes ▸ New Drawing: an Excalidraw canvas in the editor, written as
/// Obsidian Excalidraw writes it — elements drawn are in the file, the
/// file reopened shows them, and one changed on disk is redrawn.
extension E2ERunner {
    /// What the page's WebKit makes of a small canvas with nothing of
    /// Excalidraw's in it: "png", or "none".
    private func plainCanvasAsPNG(_ webView: WKWebView) async -> String {
        let script = """
            const canvas = document.createElement("canvas");
            canvas.width = canvas.height = 16;
            canvas.getContext("2d").fillRect(0, 0, 8, 8);
            const blob = await new Promise((done) => canvas.toBlob(done, "image/png"));
            return blob && blob.size > 0 ? "png" : "none";
            """
        return (try? await webView.callAsyncJavaScript(script, arguments: [:], in: nil, contentWorld: .page)) as? String ?? "no answer"
    }

    package func drawingScenario() async {
        let notes = app.notes
        let root = notes.vault.root
        check("an isolated run has a vault of its own", root.path.contains(AppEnvironment.supportDirectory.path), root.path)
        try? FileManager.default.removeItem(at: root)
        try? FileManager.default.createDirectory(at: root.appendingPathComponent(".obsidian/plugins/obsidian-excalidraw-plugin"), withIntermediateDirectories: true)
        try? #"{"folder": "Sketches", "drawingFilenamePrefix": "Sketch ", "compress": true}"#
            .write(to: root.appendingPathComponent(".obsidian/plugins/obsidian-excalidraw-plugin/data.json"), atomically: true, encoding: .utf8)
        notes.settingsChanged()
        app.showNotes(nil)
        _ = await eventually(5) { notes.tree != nil }

        app.newDrawing(in: nil)
        guard let editor = app.editor else { return check("editor exists", false) }
        check(
            "New Drawing makes one where the plugin's settings say, named as it names them",
            await eventually(3) {
                guard let url = editor.active?.url else { return false }
                return url.deletingLastPathComponent().lastPathComponent == "Sketches" && url.lastPathComponent.hasPrefix("Sketch ")
                    && url.lastPathComponent.hasSuffix(".excalidraw.md")
            }, editor.active?.url?.path ?? "nothing open")
        guard let buffer = editor.active, let url = buffer.url, let drawing = buffer.drawing else {
            return check("it opens as a drawing", false)
        }
        check("with the plugin's frontmatter", (try? String(contentsOf: url, encoding: .utf8))?.hasPrefix(DrawingFile.frontmatter) == true)
        check(
            "and shows as one in the tree",
            await eventually(3) { notes.tree?.allFiles.first { $0.url.standardizedFileURL == url.standardizedFileURL }?.kind == .drawing })
        check("its canvas is on screen", await eventually(3) { editor.shownDrawing === drawing.view && drawing.view.window != nil })

        var ready = false
        for _ in 0..<50 {
            if await drawing.view.state().ready {
                ready = true
                break
            }
            await pause(0.2)
        }
        let last = await drawing.view.state()
        check("Excalidraw runs in it", ready, "\(last) \(drawing.view.lastLog ?? "")")
        await checkDrawingFits(drawing.view, "as it opens")
        if let window = drawing.view.window {
            let frame = window.frame
            // As narrow as the columns go; then a path far longer than the pane.
            window.setFrame(NSRect(x: frame.minX, y: frame.minY, width: 600, height: frame.height), display: true)
            await pause(0.3)
            let narrowest = window.frame.width
            editor.breadcrumb.update(path: Array(repeating: "a folder with a long name", count: 30), symbol: nil)
            window.contentView?.layoutSubtreeIfNeeded()
            await pause(0.3)
            check("a long path in the breadcrumb doesn't widen the window", window.frame.width <= narrowest + 0.5, "\(narrowest) → \(window.frame.width)")
            await checkDrawingFits(drawing.view, "in a narrower window")
            window.setFrame(frame, display: true)
            await checkDrawingFits(drawing.view, "in a wider one again")
        }

        let skeletons: [[String: Any]] = [
            ["type": "rectangle", "x": 100, "y": 100, "width": 200, "height": 100, "label": ["text": "Login service"]],
            ["type": "ellipse", "x": 400, "y": 100, "width": 120, "height": 120],
        ]
        let added = await withCheckedContinuation { done in drawing.view.call("add", skeletons) { done.resume(returning: $0 as? Int ?? 0) } }
        check("elements can be added to it", added >= 2, "\(added)")
        check(
            "they are written into the file, saved, compressed as the plugin's settings say",
            await eventually(5) {
                guard let text = try? String(contentsOf: url, encoding: .utf8), let file = DrawingFile.parse(text, markdown: true) else { return false }
                return file.encoding == .compressed && file.texts.map(\.text) == ["Login service"] && !buffer.document.isDirty
            }, (try? String(contentsOf: url, encoding: .utf8)).map { String($0.suffix(300)) } ?? "")

        // Reopened: the canvas reads what was written.
        let index = editor.buffers.firstIndex { $0 === buffer } ?? 0
        editor.removeBuffer(at: index)
        app.openNote(url)
        guard let reopened = editor.active?.drawing else { return check("it reopens as a drawing", false) }
        var count = 0
        for _ in 0..<50 {
            count = await reopened.view.state().count
            if count >= 3 { break }
            await pause(0.2)
        }
        check("reopened, the canvas shows what was drawn", count >= 3, "\(count) elements")

        // NOTE-G12: the drawing as a picture — Export Drawing… and Copy as PNG.
        let svgFile = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-drawing-\(UUID().uuidString).svg")
        defer { try? FileManager.default.removeItem(at: svgFile) }
        var exported: Bool?
        app.exportDrawing(reopened, to: svgFile) { exported = $0 }
        _ = await eventually(10) { exported != nil }
        let svgText = (try? String(contentsOf: svgFile, encoding: .utf8)) ?? ""
        check("Export Drawing… writes a non-empty SVG", exported == true && svgText.hasPrefix("<svg") && svgText.contains("<path"), String(svgText.prefix(200)))
        var copied: Bool?
        app.copyDrawing(svg: false) { copied = $0 }
        _ = await eventually(10) { copied != nil }
        let png = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD)?.data(forType: .png)
        // CI's VM: its WebKit encodes no canvas at all, of any size — asked
        // of a plain one here, so only that is let through.
        let plain = copied == true ? "" : await plainCanvasAsPNG(reopened.view.webView)
        if plain == "none" {
            unverifiedHere("Copy Drawing as PNG puts a picture on the clipboard", "this Mac's WebKit makes no PNG of any canvas")
        } else {
            check(
                "Copy Drawing as PNG puts a picture on the clipboard", copied == true && png?.starts(with: [0x89, 0x50, 0x4E, 0x47]) == true,
                "\(png?.count ?? 0) bytes, copied \(copied.map { "\($0)" } ?? "never answered"), \(reopened.view.lastLog ?? "nothing logged"); a plain canvas: \(plain)")
        }

        // Somebody else's edit (Obsidian, an agent): the canvas follows it.
        if let text = try? String(contentsOf: url, encoding: .utf8), let file = DrawingFile.parse(text, markdown: true) {
            let plain = file.updated(scene: DrawingFile.emptyScene, encoding: .json, texts: [])
            try? plain.text.write(to: url, atomically: true, encoding: .utf8)
            editor.reloadIfChangedOnDisk()
            var after = -1
            for _ in 0..<30 {
                after = await reopened.view.state().count
                if after == 0 { break }
                await pause(0.2)
            }
            check("a change on disk is redrawn", after == 0, "\(after) elements")
        }

        // An agent's diagram (notes_draw): a new drawing, its labels in the file.
        let made = try? await NotesMCP.call(
            "notes_draw",
            [
                "title": "Architecture",
                "elements": [
                    ["type": "rectangle", "id": "api", "x": 0, "y": 0, "width": 200, "height": 80, "label": ["text": "API"]],
                    ["type": "rectangle", "id": "db", "x": 320, "y": 0, "width": 200, "height": 80, "label": ["text": "Postgres"]],
                    ["type": "arrow", "x": 200, "y": 40, "width": 120, "height": 0, "start": ["id": "api"], "end": ["id": "db"]],
                ] as [[String: Any]],
            ], notes: notes)
        let architecture = root.appendingPathComponent("Sketches/Architecture.excalidraw.md")
        let written = (try? String(contentsOf: architecture, encoding: .utf8)).flatMap { DrawingFile.parse($0, markdown: true) }
        check("notes_draw writes an agent's diagram as a new drawing", made != nil && written != nil, "\(made ?? [:])")
        check("with its labels as text elements", Set(written?.texts.map(\.text) ?? []) == ["API", "Postgres"], "\(written?.texts ?? [])")
        check("and opens it", await eventually(3) { editor.active?.url?.lastPathComponent == "Architecture.excalidraw.md" })
        // README's picture of a drawing: the agent's diagram, on its canvas.
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(2)
            app.captureWindow(to: png)
        }
        let again = try? await NotesMCP.call("notes_draw", ["title": "Architecture", "elements": [["type": "ellipse", "x": 0, "y": 0]]], notes: notes)
        check(
            "never over a drawing that is there",
            again != nil && FileManager.default.fileExists(atPath: root.appendingPathComponent("Sketches/Architecture 1.excalidraw.md").path)
                && (try? String(contentsOf: architecture, encoding: .utf8)).flatMap { DrawingFile.parse($0, markdown: true) } == written)

        await agentNoteChecks(notes: notes, root: root)

        // Embedded in a note: drawn as its picture in the reading view.
        let board = root.appendingPathComponent("Board.md")
        try? "# Board\n\n![[Architecture.excalidraw]]\n".write(to: board, atomically: true, encoding: .utf8)
        notes.reload()
        _ = await eventually(3) { notes.index.notes["Board.md"] != nil }
        app.openNote(board)
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Board.md" }
        if editor.active?.showsPreview == false { editor.toggleMarkdownPreview() }
        check(
            "a note embedding a drawing shows its picture",
            await eventually(10) { (editor.noteReader?.drawingsDrawn ?? 0) >= 1 }, "\(editor.noteReader?.drawingsDrawn ?? -1)")
    }

    /// The canvas is as wide as its pane — no wider (its tools went off the right), no narrower.
    private func checkDrawingFits(_ view: DrawingView, _ when: String) async {
        if let window = view.window, let content = window.contentView {
            // Once the column's opening has laid it out: mid-animation the
            // pane is still being given its width.
            let inside = await eventually(3) { view.convert(view.bounds, to: content).maxX <= content.bounds.width + 0.5 }
            check("the canvas is inside the window \(when)", inside, "canvas \(view.convert(view.bounds, to: content)), window \(content.bounds.width)")
        }
        // Against the pane's width as it is at each look, not as it was.
        var width = Int(view.bounds.width.rounded())
        var last = DrawingView.State()
        var fits = false
        for _ in 0..<15 {
            width = Int(view.bounds.width.rounded())
            last = await view.state()
            fits = abs(last.page - width) <= 1 && abs(last.width - width) <= 1 && abs(last.appWidth - width) <= 1
            if fits { break }
            await pause(0.2)
        }
        check("the canvas fits its pane \(when)", fits, "view \(width), page \(last.page), box \(last.width), Excalidraw \(last.appWidth)")
    }
}
#endif
