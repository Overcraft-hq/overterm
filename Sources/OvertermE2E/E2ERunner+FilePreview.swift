#if E2E
import AppKit

/// EDIT-N4: what agents leave in a checkout — a screenshot, a PDF, a CSV —
/// shown as what it is in the editor: the image and the PDF as previews
/// only (no "Binary file.", no Save), the CSV as rows with the eye between
/// them and its text, each read again when it is rewritten on disk.
extension E2ERunner {
    package func filePreviewScenario() async {
        let repo = scratch.appendingPathComponent("file-preview")
        try? FileManager.default.removeItem(at: repo)
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        let png = repo.appendingPathComponent("screenshot.png")
        let pdf = repo.appendingPathComponent("report.pdf")
        let csv = repo.appendingPathComponent("results.csv")
        Self.writePNG(width: 64, height: 32, to: png)
        Self.writePDF(pages: 2, to: pdf)
        try? "id,name,score\n1,alpha,0.5\n2,\"beta, two\",0.75\n".write(to: csv, atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        app.newTab(in: repo)
        _ = await eventually(8) { self.app.tree.root?.standardizedFileURL.path == repo.standardizedFileURL.path }

        app.openInEditor(png)
        guard let editor = app.editor else { return check("the editor exists", false) }
        check("the PNG opens in the editor", await eventually(3) { editor.active?.url == png })
        check(
            "as its image, read off the main thread",
            await eventually(4) { editor.active?.filePart?.summary == "image 64×32" }, editor.active?.filePart?.summary ?? "no preview")
        check("the preview shows, not \"Binary file.\"", !editor.fileHost.isHidden && editor.unshownView.isHidden && editor.scrollView.isHidden)
        check(
            "its size said under it", editor.active?.filePart?.footer?.hasPrefix("64 × 32 px") == true,
            editor.active?.filePart?.footer ?? "no footer")
        check("the preview fills the editor's body", editor.fileHost.frame.height > 100, "\(editor.fileHost.frame)")
        let save = NSMenuItem(title: "Save", action: #selector(EditorViewController.saveDocument(_:)), keyEquivalent: "")
        check("a preview offers no Save", !editor.validateMenuItem(save))
        check("and no eye: an image has no text", editor.header.previewAvailable == false)

        app.openInEditor(pdf)
        check("the PDF opens", await eventually(3) { editor.active?.url == pdf })
        check(
            "as its pages", await eventually(4) { editor.active?.filePart?.summary == "pdf 2 pages" },
            editor.active?.filePart?.summary ?? "no preview")
        check("in PDFKit's view", await eventually(2) { Self.descendants(of: editor.fileHost).contains { $0.accessibilityIdentifier() == "editorPDF" } })

        app.openInEditor(csv)
        check("the CSV opens", await eventually(3) { editor.active?.url == csv })
        check(
            "as rows in the results' grid", await eventually(4) { editor.active?.filePart?.summary == "table 2 rows 3 columns" },
            editor.active?.filePart?.summary ?? "no preview")
        check("the grid is there", await eventually(2) { Self.descendants(of: editor.fileHost).contains { $0.accessibilityIdentifier() == "resultGrid" } })
        check("the eye offered", editor.header.previewAvailable == true)
        check("the rows counted under the grid", editor.active?.filePart?.footer == "2 rows, 3 columns", editor.active?.filePart?.footer ?? "no footer")
        editor.toggleMarkdownPreview()
        check("the eye shows its text", editor.fileHost.isHidden && !editor.scrollView.isHidden && editor.textView.string.hasPrefix("id,name,score"))
        check("which is the file's buffer, saveable", editor.validateMenuItem(save))
        editor.toggleMarkdownPreview()
        check("and back to the rows", !editor.fileHost.isHidden && editor.scrollView.isHidden)

        // An agent rewrites it: the rows follow, as an open file's text does.
        try? "id,name,score\n1,alpha,0.5\n2,beta,0.75\n3,gamma,1\n".write(to: csv, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: csv.path)
        editor.reloadIfChangedOnDisk()
        check(
            "rewritten on disk, it is read again", await eventually(4) { editor.active?.filePart?.summary == "table 3 rows 3 columns" },
            editor.active?.filePart?.summary ?? "no preview")
        while !editor.buffers.isEmpty { editor.removeBuffer(at: editor.buffers.count - 1) }
        await officeDocumentChecks(editor, repo: repo)
    }

    /// A Word document (and Word 97's) shown as Quick Look draws it, read
    /// only, rewritten in place; one Quick Look can't read said as a binary
    /// file is. Made by AppKit's own writers, so they are real documents.
    private func officeDocumentChecks(_ editor: EditorViewController, repo: URL) async {
        let docx = repo.appendingPathComponent("Report.docx")
        let doc = repo.appendingPathComponent("Old.doc")
        let broken = repo.appendingPathComponent("Broken.docx")
        Self.writeWord("Quarterly report\nRevenue up.", type: .officeOpenXML, to: docx)
        Self.writeWord("A Word 97 file", type: .docFormat, to: doc)
        try? Data("PK\u{3}\u{4} not really a document".utf8).write(to: broken)
        let save = NSMenuItem(title: "Save", action: #selector(EditorViewController.saveDocument(_:)), keyEquivalent: "")

        app.openInEditor(docx)
        check("the .docx opens in the editor", await eventually(3) { editor.active?.url == docx })
        check("as a preview, not \"Binary file.\"", editor.document.isPreviewOnly, editor.document.unavailable ?? "text")
        check(
            "Quick Look draws it", await eventually(8) { editor.active?.filePart?.summary == "document" },
            editor.active?.filePart?.summary ?? "no preview")
        let quickLook = { Self.descendants(of: editor.fileHost).first { $0.accessibilityIdentifier() == "editorQuickLook" } }
        check("in Quick Look's view", await eventually(2) { quickLook() != nil })
        check("in the editor's body", !editor.fileHost.isHidden && editor.unshownView.isHidden && editor.scrollView.isHidden)
        check("which fills it", editor.fileHost.frame.height > 100, "\(editor.fileHost.frame)")
        check("read only: no Save", !editor.validateMenuItem(save))
        check("and no eye: there is no text to switch to", editor.header.previewAvailable == false)
        editor.saveDocument(nil)
        check("⌘S changes nothing", editor.active?.document.isDirty == false && FileManager.default.fileExists(atPath: docx.path))
        check("its line says it is read only", editor.active?.filePart?.footer == "Quick Look preview — read only")

        // Rewritten on disk: the same view, its item read again.
        let before = quickLook().map(ObjectIdentifier.init)
        Self.writeWord("Quarterly report\nRevenue up, again.", type: .officeOpenXML, to: docx)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: docx.path)
        editor.reloadIfChangedOnDisk()
        check("rewritten, it is still Quick Look's", await eventually(8) { editor.active?.filePart?.summary == "document" })
        check("refreshed in place, not built again", await eventually(2) { quickLook().map(ObjectIdentifier.init) == before })

        app.openInEditor(doc)
        check(
            "a Word 97 .doc too", await eventually(8) { editor.active?.url == doc && editor.active?.filePart?.summary == "document" },
            editor.active?.filePart?.summary ?? "no preview")

        app.openInEditor(broken)
        check(
            "one Quick Look can't read is said as a binary file", await eventually(10) { editor.active?.filePart?.summary == "unpreviewable" },
            editor.active?.filePart?.summary ?? "no preview")
        // SwiftUI's own elements: no view carries the name.
        Self.accessibilityTree(true)
        check(
            "with Open and Reveal under it",
            await eventually(3) { Self.accessibilityElement("editorDocumentUnpreviewable", in: editor.fileHost) != nil })
        Self.accessibilityTree(false)

        app.openInEditor(docx)
        check("back to the .docx, Quick Look's again", await eventually(4) { editor.active?.url == docx && quickLook() != nil })
        // The .doc first: next in line, it would show in Quick Look too.
        for url in [doc, docx] {
            if let index = editor.buffers.firstIndex(where: { $0.url == url }) { editor.removeBuffer(at: index) }
        }
        check("closed, Quick Look's view goes with it", await eventually(2) { quickLook() == nil })
        while !editor.buffers.isEmpty { editor.removeBuffer(at: editor.buffers.count - 1) }
    }

    private static func writeWord(_ text: String, type: NSAttributedString.DocumentType, to url: URL) {
        let string = NSAttributedString(string: text)
        let data = try? string.data(from: NSRange(location: 0, length: string.length), documentAttributes: [.documentType: type])
        try? data?.write(to: url)
    }

    private static func writePNG(width: Int, height: Int, to url: URL) {
        guard
            let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        else { return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        NSColor.systemTeal.setFill()
        NSRect(x: 0, y: 0, width: width, height: height).fill()
        NSGraphicsContext.restoreGraphicsState()
        try? rep.representation(using: .png, properties: [:])?.write(to: url)
    }

    private static func writePDF(pages: Int, to url: URL) {
        var box = CGRect(x: 0, y: 0, width: 200, height: 100)
        guard let context = CGContext(url as CFURL, mediaBox: &box, nil) else { return }
        for _ in 0..<pages {
            context.beginPDFPage(nil)
            context.setFillColor(NSColor.systemOrange.cgColor)
            context.fill(CGRect(x: 20, y: 20, width: 80, height: 40))
            context.endPDFPage()
        }
        context.closePDF()
    }

    private static func descendants(of view: NSView) -> [NSView] {
        view.subviews + view.subviews.flatMap { descendants(of: $0) }
    }
}
#endif
