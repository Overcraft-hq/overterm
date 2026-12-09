import AppKit
import Combine

/// A `.base` file's tab: its page (`base.html`) over the text — the views
/// as tabs, each run over the vault (`BaseRendering`) — read only: the
/// file is never written by it; the eye shows its YAML, which is the
/// person's to edit like any file's.
@MainActor
package final class BaseModel {
    package let view: NoteReaderView
    /// The vault's index changing — a note's property edited — runs it again.
    package var indexObserver: AnyCancellable?

    package init() {
        view = NoteReaderView(page: "base.html")
        view.translatesAutoresizingMaskIntoConstraints = false
    }
}

extension EditorBuffer {
    /// A base of the vault: its views drawn over its YAML.
    package var base: BaseModel? { drawingPart as? BaseModel }
}

extension EditorViewController {
    /// The base on screen, if any — for checks.
    package var shownBase: NoteReaderView? {
        guard let view = shownDrawingStorage as? NoteReaderView, active?.base?.view === view else { return nil }
        return view
    }

    /// A `.base` inside the vault (or a checkout's docs) is drawn.
    package func attachBase(_ buffer: EditorBuffer) {
        guard Settings.shared.notesEnabled, let url = buffer.url, url.pathExtension.lowercased() == "base",
            buffer.document.unavailable == nil, let notes = NotesModel.owning(url)
        else { return }
        let model = BaseModel()
        let view = model.view
        view.onOpenFile = { [weak self] path, anchor, _ in self?.openVaultFile(path, anchor: anchor, in: notes) }
        view.onOpenLink = { [weak self] target, anchor, markdown, _ in self?.followNoteLink(target, anchor: anchor, markdown: markdown, from: .reader) }
        model.indexObserver = notes.$index
            .dropFirst()
            .receive(on: DispatchQueue.main)
            .sink { [weak self, weak buffer] _ in
                guard let self, let buffer, buffer === self.active, buffer.showsPreview else { return }
                // `@Published` sends before it changes: run once the new index is in.
                DispatchQueue.main.async { [weak self, weak buffer] in
                    guard let self, let buffer, buffer === self.active, buffer.showsPreview else { return }
                    self.renderBase(buffer)
                }
            }
        buffer.drawingPart = model
        buffer.isBase = true
        buffer.showsPreview = true
    }

    /// The base over the text and drawn, or taken away.
    package func showBase(of buffer: EditorBuffer) {
        guard let model = buffer.base else { return showOverText(nil) }
        showOverText(model.view)
        renderBase(buffer)
    }

    /// Runs the buffer's base from its text as it is now — `this` the base
    /// itself, as Obsidian has it for a base opened on its own.
    package func renderBase(_ buffer: EditorBuffer) {
        guard let model = buffer.base, let url = buffer.url, let notes = NotesModel.owning(url) else { return }
        notes.whenLoaded { [weak self, weak buffer] in
            guard let self, let buffer, buffer.base === model else { return }
            let path = notes.path(of: url)
            let rendering = BaseRendering.make(path: path, text: buffer.storage.string, index: notes.index, this: path)
            model.view.vaultRoot = notes.vault.root
            model.view.showBase(
                rendering.json(vaultBase: "\(NoteReaderView.scheme)://vault/", dark: self.theme.isDark, colors: NoteReaderView.colors(self.theme)))
        }
    }
}
