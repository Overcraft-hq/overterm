import AppKit

/// A note's links shown where the mouse rests (NOTE-N5), and the code a
/// note names — `Sources/App/Main.swift:42` — opened at its line (NOTE-N6):
/// a click in Live Preview, F12 in the text, the reading view's inline code.
extension EditorViewController {
    /// The checkout a note's code references are read against: its own
    /// `checkout:` property (a branch note has one) when that is a checkout
    /// the app's windows know, else the window's.
    package func noteCheckout(of buffer: EditorBuffer) -> URL? {
        let properties = NoteParser.parse(buffer.storage.string).properties
        let window = workspaceRoot?()
        let known = BranchNotes.shared.repos.keys.map { URL(fileURLWithPath: $0, isDirectory: true) } + (window.map { [$0] } ?? [])
        return NoteCodeReference.checkout(fromProperty: properties["checkout"]?.display, known: known) ?? window
    }

    /// The code reference at `index` of the note, resolved to its file; nil
    /// when there is none, or it names no file of the checkout.
    package func noteCodeReference(at index: Int, in buffer: EditorBuffer) -> (reference: NoteCodeReference, url: URL)? {
        guard buffer.isNote, index < buffer.storage.length else { return nil }
        let text = buffer.storage.string as NSString
        let line = text.lineRange(for: NSRange(location: index, length: 0))
        guard let reference = NoteCodeReference.at(index - line.location, in: text.substring(with: line)),
            let root = noteCheckout(of: buffer), let url = reference.resolve(in: root)
        else { return nil }
        return (reference, url)
    }

    /// Opens a note's code reference at its line — or says why it can't.
    package func openNoteCodeReference(_ reference: NoteCodeReference, from buffer: EditorBuffer?) {
        guard let root = buffer.flatMap(noteCheckout(of:)) ?? workspaceRoot?() else {
            return sayNoteProblem("“\(reference.text)” names a file of a checkout, and this note names none — open a tab in it first.")
        }
        guard let url = reference.resolve(in: root) else {
            return sayNoteProblem("There is no file “\(reference.path)” in \((root.path as NSString).abbreviatingWithTildeInPath).")
        }
        open(url) { [weak self] opened in
            guard opened, let self, let line = reference.line else { return }
            self.go(toLine: line, column: reference.column ?? 1)
        }
    }

    /// The reading view's inline code clicked: a reference opens; anything else is code.
    package func openNoteCodeText(_ text: String) {
        guard let reference = NoteCodeReference.parse(text) else { return }
        openNoteCodeReference(reference, from: active)
    }

    /// F12 in a note's text on a code reference: its file at its line.
    package func noteDefinition(_ buffer: EditorBuffer, at index: Int) -> Bool {
        guard let found = noteCodeReference(at: index, in: buffer) else { return false }
        openNoteCodeReference(found.reference, from: buffer)
        return true
    }

    /// The mouse resting on a link in a note: the note it names, its first
    /// lines — or a code reference's lines. From the index already read,
    /// and the text of an open tab, else the file (a note iCloud keeps is
    /// said, not fetched). False: not a link, the editor's own hover goes on.
    package func noteHover(_ buffer: EditorBuffer, at index: Int, still: @escaping @MainActor () -> Bool, present: @escaping (String) -> Void) -> Bool {
        guard buffer.isNote, buffer.drawing == nil, let current = buffer.url, index < buffer.storage.length else { return false }
        let storage = buffer.storage
        let text = storage.string as NSString
        let lineRange = text.lineRange(for: NSRange(location: index, length: 0))
        var link: NoteLinkPeek.Link?
        if let value = storage.attribute(.noteLink, at: index, effectiveRange: nil) as? String {
            link = NoteLinkPeek.split(value)
        } else {
            link = NoteLinkPeek.wikilink(in: text.substring(with: lineRange), at: index - lineRange.location)
        }
        guard let link else {
            guard let found = noteCodeReference(at: index, in: buffer) else { return false }
            // A regular file of a size to glance at, here and not in iCloud
            // only — a megabyte's log is no hover —, read off the main thread.
            let url = found.url
            let reference = found.reference
            Task { @MainActor in
                let code = await Task.detached(priority: .userInitiated) { NoteCodeReference.glanceText(url) }.value
                guard let code, still() else { return }
                let excerpt = NoteCodeReference.excerpt(of: code, line: reference.line, endLine: reference.endLine)
                present(reference.text + " — Go to Definition, or a click in Live Preview, opens it\n\n```\n" + excerpt + "\n```")
            }
            return true
        }
        let notes = self.notes
        guard notes.isLoaded else { return false }
        let source = notes.path(of: current)
        let resolved: String?
        if link.target.isEmpty {
            resolved = source
        } else if link.markdown {
            let folder = (source as NSString).deletingLastPathComponent
            resolved =
                LinkResolver.standardized(folder.isEmpty ? link.target : folder + "/" + link.target).flatMap { notes.index.resolver.resolve($0, from: "") }
                ?? notes.index.resolver.resolve(link.target, from: source)
        } else {
            resolved = notes.index.resolver.resolve(link.target, from: source)
        }
        guard let resolved else {
            present(NoteLinkPeek.unwritten(link.target))
            return true
        }
        let lowered = resolved.lowercased()
        guard lowered.hasSuffix(".md") else { return false }
        let url = notes.url(of: resolved)
        let title = NotePalette.title(of: resolved)
        if DrawingFile.isDrawing(url) {
            present(title + "\n\nAn Excalidraw drawing.")
            return true
        }
        let key = url.standardizedFileURL.resolvingSymlinksInPath()
        let body: String?
        if let open = buffers.first(where: { $0.url?.standardizedFileURL.resolvingSymlinksInPath() == key }) {
            body = open.storage.string
        } else if NoteFiles.isEvicted(url) {
            present(title + "\n\nIn iCloud, not downloaded to this Mac yet.")
            return true
        } else {
            body = try? NoteFiles.read(url)
        }
        guard let body, still() else { return true }
        // A drawing named plain `.md`: its scene is no preview.
        if DrawingFile.isDrawing(url, text: body) {
            present(title + "\n\nAn Excalidraw drawing.")
            return true
        }
        present(NoteLinkPeek.preview(title: title, text: body, anchor: link.anchor))
        return true
    }
}
