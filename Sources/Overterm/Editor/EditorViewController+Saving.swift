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
        if let why = saveAsRefusal(of: buffer) {
            if let window = view.window { NSAlert(error: EditorDocument.Unsaveable(reason: why)).beginSheetModal(for: window) }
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

    /// Why `buffer` isn't Saved As… now, beyond its document's own refusal:
    /// a console holding a transaction or row edits, which a console made
    /// again for the new file would let go of. Nil when it may be.
    package func saveAsRefusal(of buffer: EditorBuffer) -> String? {
        guard let console = buffer.consolePart else { return nil }
        if console.closeQuestion() != nil { return "A transaction is open in the console: Commit or Roll Back it before Save As…" }
        if console.unsavedEdits() > 0 { return "The console has row edits not saved: save or discard them before Save As…" }
        return nil
    }

    /// Why `buffer` isn't written to `url`: another tab has that file open —
    /// two tabs on one file would each overwrite the other. Nil when none.
    package func saveAsConflict(_ buffer: EditorBuffer, to url: URL) -> String? {
        let target = url.standardizedFileURL.resolvingSymlinksInPath()
        guard let other = buffers.first(where: { $0 !== buffer && $0.url?.standardizedFileURL.resolvingSymlinksInPath() == target }) else {
            return nil
        }
        return "“\(other.name)” is open in another tab: close it there first, or save it there."
    }

    /// `buffer` written to `url`, which its tab names from now on: the
    /// language server hears the old file closed and the new one opened,
    /// a new extension colours it as its language, and its features' parts
    /// — a request, a console, a manifest's bar, Terraform's folder, a
    /// note — are made again for the new path, as an open makes them.
    package func save(_ buffer: EditorBuffer, as url: URL) {
        if let conflict = saveAsConflict(buffer, to: url) {
            view.window.map { NSAlert(error: EditorDocument.Unsaveable(reason: conflict)).beginSheetModal(for: $0) }
            return
        }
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
        reattachParts(buffer)
        bufferDidOpen(buffer)
        bufferDidSave(buffer)
        lastSaved = buffer.url
        onSaved?()
        filesChanged.send()
        refreshChrome()
        updateDiskBar()
    }

    /// The parts an open attached for the old path let go, then attached
    /// again for the buffer's path now: the API workspace and the console
    /// learn the new file as a fresh open would tell them.
    private func reattachParts(_ buffer: EditorBuffer) {
        Self.notes?.closing(buffer, in: self)
        buffer.manifestPart?.close()
        if buffer.requestPart != nil || buffer.drawingPart != nil { buffer.showsPreview = false }
        buffer.requestPart = nil
        buffer.consolePart = nil
        buffer.manifestPart = nil
        buffer.terraformPart = nil
        buffer.drawingPart = nil
        buffer.isCanvas = false
        buffer.isBase = false
        buffer.isNote = false
        buffer.terraformDiagnostics = []
        Self.notes?.attach(buffer, in: self)
        for hook in Self.hooks.attach { hook(self, buffer) }
        guard buffer === active else { return }
        for hook in Self.hooks.show { hook(self, buffer) }
        updatePreview()
    }
}
