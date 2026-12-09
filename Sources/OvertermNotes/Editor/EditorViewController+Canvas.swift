import AppKit
import Combine

/// A `.canvas` file's tab: its page (`canvas.html`) over the text, read
/// only — the file is never written by it; the eye shows its JSON, which
/// is the person's to edit like any file's.
@MainActor
package final class CanvasModel {
    package let view: NoteReaderView
    /// The vault's index changing — a note a card shows edited — draws it again.
    package var indexObserver: AnyCancellable?

    package init() {
        view = NoteReaderView(page: "canvas.html")
        view.translatesAutoresizingMaskIntoConstraints = false
    }
}

extension EditorBuffer {
    /// A canvas of the vault: its cards drawn over its text.
    package var canvas: CanvasModel? { drawingPart as? CanvasModel }
}

extension EditorViewController {
    /// The canvas on screen, if any — for checks.
    package var shownCanvas: NoteReaderView? { shownDrawingStorage as? NoteReaderView }

    /// A `.canvas` inside the vault (or a checkout's docs) is drawn.
    package func attachCanvas(_ buffer: EditorBuffer) {
        guard Settings.shared.notesEnabled, let url = buffer.url, url.pathExtension.lowercased() == "canvas",
            buffer.document.unavailable == nil, let notes = NotesModel.owning(url)
        else { return }
        let model = CanvasModel()
        let view = model.view
        view.onOpenFile = { [weak self] path, anchor, _ in self?.openVaultFile(path, anchor: anchor, in: notes) }
        view.onOpenLink = { [weak self] target, anchor, markdown, _ in self?.followNoteLink(target, anchor: anchor, markdown: markdown, from: .reader) }
        view.onOpenURL = { [weak self] url in self?.openCanvasURL(url) }
        view.onCodeText = { [weak self] in self?.openNoteCodeText($0) }
        view.onTag = { [weak self] tag in self?.onNoteTag?(tag) }
        model.indexObserver = notes.$index
            .dropFirst()
            .receive(on: DispatchQueue.main)
            .sink { [weak self, weak buffer] _ in
                guard let self, let buffer, buffer === self.active, buffer.showsPreview else { return }
                self.renderCanvas(buffer)
            }
        buffer.drawingPart = model
        buffer.isCanvas = true
        buffer.showsPreview = true
    }

    /// The canvas over the text and drawn, or taken away.
    package func showCanvas(of buffer: EditorBuffer) {
        guard let model = buffer.canvas else { return showOverText(nil) }
        showOverText(model.view)
        renderCanvas(buffer)
    }

    /// Draws the buffer's canvas from its text as it is now — once the
    /// index can say what its cards' files and links are.
    package func renderCanvas(_ buffer: EditorBuffer) {
        guard let model = buffer.canvas, let url = buffer.url, let notes = NotesModel.owning(url) else { return }
        model.view.loadsRemoteImages = Settings.shared.notesRemoteImages
        notes.whenLoaded { [weak self, weak buffer] in
            guard let self, let buffer, buffer.canvas === model else { return }
            guard let canvas = CanvasFile.parse(buffer.storage.string) else {
                // Not JSON Canvas: its text, rather than an empty plane.
                buffer.showsPreview = false
                if buffer === self.active { self.updatePreview() }
                return
            }
            let open = Dictionary(
                self.buffers.compactMap { other in other.url.map { (notes.path(of: $0), other.storage.string) } },
                uniquingKeysWith: { first, _ in first })
            let object = CanvasRendering.object(
                path: notes.path(of: url), canvas: canvas, index: notes.index,
                read: { path in
                    if let text = open[path] { return text }
                    let file = notes.url(of: path)
                    // One iCloud still has: its card shows the name until it comes.
                    if NoteFiles.isEvicted(file) { return nil }
                    return try? NoteFiles.read(file)
                }, vaultBase: "\(NoteReaderView.scheme)://vault/", dark: self.theme.isDark, colors: NoteReaderView.colors(self.theme))
            model.view.vaultRoot = notes.vault.root
            model.view.showCanvas(CanvasRendering.json(object))
        }
    }

    /// A file card or a base's row pressed: the file in the editor — a note
    /// in its reading view at the card's heading or block, as a link
    /// followed from there.
    package func openVaultFile(_ path: String, anchor: String?, in notes: NotesModel) {
        let url = notes.url(of: path)
        guard notes.vault.contains(url) else { return }
        open(url) { [weak self] opened in
            guard opened, let self, let buffer = self.active, buffer.isNote, buffer.drawing == nil else { return }
            if !buffer.showsPreview {
                buffer.showsPreview = true
                self.updatePreview()
            }
            if let anchor, CanvasRendering.page(anchor) == nil { self.renderNote(buffer, scrollTo: anchor) }
        }
    }

    /// A link card, or a link in a card: a web address where Settings ▸
    /// Browser says links go (the browser column, or the system's), never
    /// loaded in the canvas; anything else as a note's link out.
    private func openCanvasURL(_ url: URL) {
        if ["http", "https"].contains(url.scheme?.lowercased() ?? ""), let onOpenWebLink {
            onOpenWebLink(url)
            return
        }
        openNoteURL(url)
    }
}
