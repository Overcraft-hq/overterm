import AppKit
import GhosttyKit

/// A file tab's right-click menu (EDIT-U7): the closes — each through the
/// tab's own unsaved-changes question, `closeBuffer` — then the file's path,
/// Finder and its apps. A pane's output or a comparison has no file: its
/// path items are greyed. And the buttons under a file the editor can't
/// show (EDIT-U13): Open in its app, Reveal in Finder.
extension EditorViewController {
    /// Reveal in Finder, here and under a file the editor can't show
    /// (EDIT-U13). A test records it: an isolated run never moves Finder.
    package static var revealInFinder: @MainActor (URL) -> Void = { url in
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    /// The file a buffer is, for Finder, the clipboard and other apps: none
    /// for a pane's output, a comparison or a cluster object's YAML.
    package func fileURL(of buffer: EditorBuffer) -> URL? {
        guard let url = buffer.url, !buffer.document.isVirtual, buffer.resourcePart == nil else { return nil }
        return url
    }

    /// The button under a file the editor can't show names the app it
    /// opens in now: at activation, and again when Open With's pick changes.
    package func updateUnshownOpenTitle() {
        guard let unshownOpen, let buffer = active, buffer.document.unavailable != nil, let file = fileURL(of: buffer) else { return }
        unshownOpen.title = OpenWith.openTitle(opener.unshownApp(for: file))
    }

    /// Under a file the editor can't show (EDIT-U13): Open in its app.
    @objc package func openUnshownFile() {
        guard let buffer = active, buffer.document.unavailable != nil, let file = fileURL(of: buffer) else { return NSSound.beep() }
        opener.openUnshown(file)
    }

    /// …and Reveal in Finder.
    @objc package func revealUnshownFile() {
        guard let buffer = active, buffer.document.unavailable != nil, let file = fileURL(of: buffer) else { return NSSound.beep() }
        Self.revealInFinder(file)
    }

    /// Edits closing would lose — what `confirmDiscard` asks about.
    package func hasUnsavedEdits(_ buffer: EditorBuffer) -> Bool {
        (buffer.document.isDirty && buffer.document.unsaveable == nil) || buffer.resourcePart?.isEdited == true
            || (buffer.consolePart?.unsavedEdits() ?? 0) > 0 || buffer.consolePart?.closeQuestion() != nil
    }

    /// `url`'s path under the checkout (the window's, else its git root);
    /// nil outside it.
    package func relativePath(of url: URL) -> String? {
        guard let root = workspaceRoot?() ?? Self.gitRoot(of: url) else { return nil }
        return FileTreeMarks.relative(url.standardizedFileURL.path, to: root.standardizedFileURL.path)
    }

    package func tabMenu(at index: Int) -> NSMenu? {
        guard buffers.indices.contains(index) else { return nil }
        let buffer = buffers[index]
        let menu = NSMenu()
        menu.addItem(
            ClosureMenuItem("Close") { [weak self] in
                guard let self, let at = self.buffers.firstIndex(where: { $0 === buffer }) else { return }
                self.closeBuffer(at: at)
            })
        let others = buffers.filter { $0 !== buffer }
        menu.addItem(ClosureMenuItem("Close Others", enabled: !others.isEmpty) { [weak self] in self?.closeBuffers(others, showing: buffer) })
        let right = Array(buffers[(index + 1)...])
        menu.addItem(
            ClosureMenuItem("Close to the Right", enabled: !right.isEmpty) { [weak self] in
                guard let self else { return }
                let shown = self.active
                self.closeBuffers(right, showing: right.contains { $0 === shown } ? buffer : shown)
            })
        let saved = buffers.filter { !hasUnsavedEdits($0) }
        menu.addItem(
            ClosureMenuItem("Close Saved", enabled: !saved.isEmpty) { [weak self] in
                guard let self else { return }
                self.closeBuffers(saved, showing: self.active)
            })
        menu.addItem(.separator())
        let file = fileURL(of: buffer)
        let relative = file.flatMap { relativePath(of: $0) }
        menu.addItem(
            ClosureMenuItem("Copy Path", enabled: file != nil) {
                if let file { Self.copyToClipboard(file.path) }
            })
        menu.addItem(
            ClosureMenuItem("Copy Relative Path", enabled: relative != nil) {
                if let relative { Self.copyToClipboard(relative) }
            })
        menu.addItem(.separator())
        menu.addItem(
            ClosureMenuItem("Reveal in Finder", enabled: file != nil) {
                if let file { Self.revealInFinder(file) }
            })
        let openWith = NSMenuItem(title: OpenWith.submenuTitle, action: nil, keyEquivalent: "")
        if let file {
            openWith.submenu = opener.menu(for: file)
        } else {
            openWith.isEnabled = false
        }
        menu.addItem(openWith)
        return menu
    }

    /// `targets` closed one after another, each through `closeBuffer` and
    /// so its question; the first Cancel stops the rest. Then `shown` is
    /// the tab showing, if it is still open.
    package func closeBuffers(_ targets: [EditorBuffer], showing shown: EditorBuffer?, then done: @escaping (Bool) -> Void = { _ in }) {
        guard let first = targets.first else {
            if let shown, let index = buffers.firstIndex(where: { $0 === shown }), index != activeIndex { activate(index) }
            return done(true)
        }
        let rest = Array(targets.dropFirst())
        guard let index = buffers.firstIndex(where: { $0 === first }) else { return closeBuffers(rest, showing: shown, then: done) }
        closeBuffer(at: index) { [weak self] closed in
            guard closed, let self else { return done(false) }
            self.closeBuffers(rest, showing: shown, then: done)
        }
    }

    /// The app's clipboard — an isolated run's own, never the user's.
    private static func copyToClipboard(_ text: String) {
        guard let board = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) else { return }
        board.clearContents()
        board.setString(text, forType: .string)
    }
}
