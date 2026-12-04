import AppKit

/// The editor's open files with the session (EDIT-G2): what the window
/// saves — paths, caret, scroll, the file showing — and what it reopens.
/// Only the file showing is read at launch; the others are named in their
/// tabs and read when first shown (`EditorDocument.isPending`). A file gone
/// from disk is left out and said over the editor, never an error.
extension EditorViewController {
    /// The open files as the session keeps them; nil when none is a file.
    /// `shown`: whether the editor's column is open.
    package func sessionFiles(shown: Bool) -> EditorSession? {
        guard !embedded else { return nil }
        var files: [EditorSession.File] = []
        var selected: Int?
        for (index, buffer) in buffers.enumerated() {
            guard let url = keptFile(buffer) else { continue }
            let isActive = index == activeIndex && isViewLoaded
            let selection = isActive ? textView.selectedRange() : buffer.selection.first ?? NSRange(location: 0, length: 0)
            let scroll = isActive ? scrollView.contentView.bounds.origin : buffer.scroll
            if index == activeIndex { selected = files.count }
            files.append(
                .init(
                    path: url.path, caret: selection.location, selectionLength: selection.length == 0 ? nil : selection.length,
                    scrollX: scroll.map { Double($0.x) }, scrollY: scroll.map { Double($0.y) }))
        }
        guard !files.isEmpty else { return nil }
        return EditorSession(files: files, selected: selected, shown: shown)
    }

    /// A buffer's file, when the session keeps it: a file on disk — never
    /// a pane's output, a comparison, a cluster object's YAML or Overterm's
    /// copy of one, a new request not saved yet. Its edits are not kept:
    /// only the path.
    private func keptFile(_ buffer: EditorBuffer) -> URL? {
        guard let url = fileURL(of: buffer), url.isFileURL, buffer.document.unsaveable == nil, !buffer.isReadOnly else { return nil }
        if Self.hooks.ephemeral.contains(where: { $0(self, buffer) }) { return nil }
        return url
    }

    /// The saved files back in their tabs, the one that showed read and
    /// shown — the rest read when first shown. The names of those gone.
    @discardableResult
    package func restoreSession(_ session: EditorSession, exists: (String) -> Bool = EditorSession.fileExists) -> [String] {
        _ = view
        let (files, selected, gone) = session.restorable(exists: exists)
        restoredNote = EditorSession.goneSentence(gone)
        let open = Set(buffers.compactMap { $0.url?.standardizedFileURL.path })
        var made: [EditorBuffer] = []
        for file in files {
            let url = URL(fileURLWithPath: file.path)
            guard !open.contains(url.standardizedFileURL.path) else { continue }
            let buffer = EditorBuffer()
            buffer.relay.editors.add(self)
            buffer.document.loadPending(url)
            if let selection = file.selection { buffer.selection = [selection] }
            buffer.scroll = file.scroll
            made.append(buffer)
        }
        guard !made.isEmpty else {
            updateDiskBar()
            return gone
        }
        let shownBuffer = selected.flatMap { made.indices.contains($0) ? made[$0] : nil } ?? made[0]
        appendRestored(made)
        activate(buffers.firstIndex { $0 === shownBuffer } ?? 0)
        return gone
    }

    /// A restored file read the first time its tab shows: then it is
    /// opened as any file is (its parts, the language server).
    func readPending(_ buffer: EditorBuffer) -> Bool {
        guard buffer.document.isPending, let url = buffer.url else { return false }
        buffer.load(url, attributes: baseAttributes)
        Self.notes?.attach(buffer, in: self)
        for hook in Self.hooks.attach { hook(self, buffer) }
        return true
    }

    /// The note over the editor put away (its OK). With no file open the
    /// editor has nothing left to show, and closes.
    package func dismissRestoredNote() {
        restoredNote = nil
        updateDiskBar()
        if buffers.isEmpty { onClose?() }
    }
}
