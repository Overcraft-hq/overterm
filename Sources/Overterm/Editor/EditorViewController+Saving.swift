import AppKit

/// File ▸ Save All and Save As… (EDIT-G8): every edited file at once — vim's
/// `:wa` was the only way — and the file showing written under another name.
/// Text that is no file's (a cluster object's YAML, a pane's output, a
/// comparison) and a file read as Latin-1 are never written by either.
extension EditorViewController {
    /// A scenario's answer to Save As…'s panel: the file it names, or nil
    /// for Cancel. Nil: the real panel.
    package static var saveAsPicker: ((EditorBuffer) -> URL?)?

    /// The files Save All writes: edited, and saveable.
    package var editedFiles: [EditorBuffer] {
        buffers.filter { buffer in
            let document = buffer.document
            return document.isDirty && document.unsaveable == nil && document.encodingRefusal == nil && !document.isVirtual
                && !document.isPending && document.url != nil
        }
    }

    /// Save All: each edited file as its own Save would — a format on save,
    /// a file changed on disk asked about.
    package func saveAll() {
        for buffer in editedFiles { save(buffer, overwriting: false) }
    }

    /// Whether Save As… can write the file showing.
    package var canSaveAs: Bool { active?.document.saveAsRefusal == nil && active != nil }

    /// Save As…: the save panel at the file's folder, then the file.
    @objc package func saveDocumentAs(_ sender: Any?) {
        guard let buffer = active else { return }
        if let refusal = buffer.document.saveAsRefusal {
            if let window = view.window { NSAlert(error: EditorDocument.Unsaveable(reason: refusal)).beginSheetModal(for: window) }
            return
        }
        if let picker = Self.saveAsPicker {
            if let url = picker(buffer) { save(buffer, as: url) }
            return
        }
        guard let window = view.window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = buffer.name
        panel.directoryURL = buffer.url?.deletingLastPathComponent()
        panel.canCreateDirectories = true
        panel.allowsOtherFileTypes = true
        panel.beginSheetModal(for: window) { [weak self, weak buffer] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                guard let self, let buffer else { return }
                self.save(buffer, as: url)
            }
        }
    }

    /// `buffer` written to `url`, which its tab names from now on: the
    /// language server hears the old file closed and the new one opened,
    /// and a new extension colours it as its language.
    package func save(_ buffer: EditorBuffer, as url: URL) {
        let oldExtension = buffer.url?.pathExtension
        bufferWillClose(buffer)
        do {
            try buffer.document.save(buffer.storage.string, as: url.standardizedFileURL)
        } catch {
            bufferDidOpen(buffer)
            view.window.map { NSAlert(error: error).beginSheetModal(for: $0) }
            return
        }
        buffer.keptDiskVersion = nil
        if url.pathExtension != oldExtension {
            buffer.relanguage()
            if buffer === active { paintVisible() }
        }
        bufferDidOpen(buffer)
        bufferDidSave(buffer)
        lastSaved = buffer.url
        onSaved?()
        refreshChrome()
        updateDiskBar()
    }
}
