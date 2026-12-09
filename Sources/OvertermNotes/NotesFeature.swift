import AppKit

extension EditorBuffer {
    /// An Excalidraw drawing (`DrawingModel`): its canvas beside the text.
    package var drawing: DrawingModel? {
        get { drawingPart as? DrawingModel }
        set { drawingPart = newValue }
    }
}

extension EditorViewController {
    /// A note's reading view, made the first time one shows.
    package var noteReader: NoteReaderView? {
        get { noteReaderStorage as? NoteReaderView }
        set { noteReaderStorage = newValue }
    }

    /// The drawing's canvas on screen, if any.
    package var shownDrawing: DrawingView? {
        get { shownDrawingStorage as? DrawingView }
        set { shownDrawingStorage = newValue }
    }
}

/// The notes' part in the editor (`EditorNotes`): what the editor asks, said
/// by the extensions that did it when it was the editor's own.
@MainActor
package final class NotesEditor: EditorNotes {
    package nonisolated init() {}

    package func opensLater(_ url: URL, in editor: EditorViewController, then done: @escaping (Bool) -> Void) -> Bool {
        // Only iCloud's placeholder is here: fetched first, then opened.
        guard NoteFiles.isEvicted(url) else { return false }
        NoteFiles.whenDownloaded(url) { [weak editor] arrived in
            guard arrived, let editor else { return done(false) }
            editor.open(url, then: done)
        }
        return true
    }

    package func attach(_ buffer: EditorBuffer, in editor: EditorViewController) {
        editor.attachNote(buffer)
        editor.attachDrawing(buffer)
        editor.attachCanvas(buffer)
        editor.attachBase(buffer)
    }

    package func activated(_ buffer: EditorBuffer, in editor: EditorViewController) { editor.setLiveLayout(buffer.livePreview) }
    package func closing(_ buffer: EditorBuffer, in editor: EditorViewController) {
        editor.closeDrawing(buffer)
        if let canvas = buffer.canvas, editor.shownDrawingStorage === canvas.view { editor.showOverText(nil) }
        if let base = buffer.base, editor.shownDrawingStorage === base.view { editor.showOverText(nil) }
    }

    package func textChanged(_ buffer: EditorBuffer, in editor: EditorViewController) {
        editor.drawingTextChanged(buffer)
        // A canvas rewritten on disk (Obsidian, an agent), or its JSON typed: drawn again.
        if let canvas = buffer.canvas, editor.shownDrawingStorage === canvas.view { editor.renderCanvas(buffer) }
        // A base rewritten on disk, or its YAML typed: run again.
        if let base = buffer.base, editor.shownDrawingStorage === base.view { editor.renderBase(buffer) }
    }
    package func selectionChanged(in editor: EditorViewController) { editor.updateLivePreviewEditing() }

    package func themeChanged(dark: Bool, in editor: EditorViewController) {
        for buffer in editor.buffers { buffer.drawing?.view.setDark(dark) }
        if let buffer = editor.active, let canvas = buffer.canvas, editor.shownDrawingStorage === canvas.view { editor.renderCanvas(buffer) }
        if let buffer = editor.active, let base = buffer.base, editor.shownDrawingStorage === base.view { editor.renderBase(buffer) }
    }

    package func invalidateReader(in editor: EditorViewController) -> Bool {
        guard let reader = editor.noteReader else { return false }
        reader.invalidate()
        return true
    }

    package func hideReader(in editor: EditorViewController) { editor.noteReader?.isHidden = true }
    package func showDrawing(of buffer: EditorBuffer?, in editor: EditorViewController) {
        if let buffer, buffer.canvas != nil {
            editor.showCanvas(of: buffer)
        } else if let buffer, buffer.base != nil {
            editor.showBase(of: buffer)
        } else {
            editor.showDrawing(buffer?.drawing)
        }
    }
    package func showNote(_ buffer: EditorBuffer, in editor: EditorViewController) { editor.showNote(buffer) }
    package func toggleLivePreview(in editor: EditorViewController) { editor.toggleLivePreview() }

    package func styleLive(_ target: NSMutableAttributedString, at location: Int, in buffer: EditorBuffer, editor: EditorViewController) {
        editor.styleLive(target, at: location, in: buffer)
    }

    package func liveTypingAttributes(in editor: EditorViewController) -> [NSAttributedString.Key: Any] { editor.liveTypingAttributes }
    package func liveClick(at index: Int, in editor: EditorViewController) -> Bool { editor.liveClick(at: index) }
    package func paste(_ pasteboard: NSPasteboard, in editor: EditorViewController) -> Bool { editor.pasteIntoNote(from: pasteboard) }
    package func addTemplateItems(to menu: NSMenu, in editor: EditorViewController) { editor.addTemplateItems(to: menu) }
    package func updateCompletion(in editor: EditorViewController) -> Bool { editor.updateNoteCompletion() }
    package func caretPastFolds(from old: NSRange, to new: NSRange, in editor: EditorViewController) -> NSRange {
        editor.caretPastFolds(from: old, to: new)
    }

    package func acceptCompletion(_ candidate: CompletionState.Candidate, anchor: Int, in editor: EditorViewController) {
        editor.acceptNoteCompletion(candidate, anchor: anchor)
    }
}

/// The vault as ⌘F searches it.
package struct VaultSearch: SpotlightNotes {
    package let vault: NotesVault
    package let index: NotesIndex

    package init(vault: NotesVault, index: NotesIndex) {
        self.vault = vault
        self.index = index
    }

    package func names(matching query: String, limit: Int) -> [String] { index.notes(matching: query, limit: limit) }

    package func lines(_ query: String, limit: Int) async -> [ContentMatch] { await search(query, limit: limit).lines }

    package func search(_ query: String, limit: Int) async -> (lines: [ContentMatch], notDownloaded: Int) {
        let paths = index.notes(matching: "", limit: .max)
        let vault = vault
        let found = await Task.detached(priority: .userInitiated) { NotesSearch.search(query, in: vault, paths: paths, limit: limit) }.value
        return (found.lines, found.notDownloaded)
    }
}

/// The notes' part in the shell under them, set once (`OvertermFeatures`).
package enum NotesFeature {
    package static func install() {
        EditorViewController.notesStorage = NotesEditor()
        // A note's link under the mouse: the note it names (NOTE-N5), or the code (NOTE-N6).
        EditorViewController.hooksStorage.hover.append { editor, buffer, index, _, _, still, present in
            editor.noteHover(buffer, at: index, still: still, present: present)
        }
        // F12 on a note's code reference: the file at its line (NOTE-N6).
        EditorViewController.hooksStorage.definition.append { editor, buffer, index in editor.noteDefinition(buffer, at: index) }
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { $0.hasPrefix("notes_") }, enabled: { $0.notesAgentAccess },
                unavailable: "The notes aren't available to agents — Settings ▸ Notes.",
                tools: { NotesMCP.tools },
                instructions: { settings in
                    "The user's notes (an Obsidian vault): notes_search finds notes by name, #tag or what they say, notes_read reads one with its links, notes_base_query runs a view of one of their Obsidian bases as rows, notes_branch reads the note the user keeps for your checkout's branch — your task's context, with its open tasks. Read-only."
                        + (settings.notesAgentDrawings
                            ? " notes_draw makes a new Excalidraw drawing from boxes, arrows and text — a diagram the user asked for, opened beside the terminal."
                            : "")
                        + (settings.notesAgentWrites
                            ? " notes_add asks the user to add a new Markdown note — a summary of your work — never over one that is there."
                            : "")
                },
                call: { name, arguments, context in try await NotesMCP.call(name, arguments, notes: NotesModel.shared, pane: context.pane) }))
    }
}
