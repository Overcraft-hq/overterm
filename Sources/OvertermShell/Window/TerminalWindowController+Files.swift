import AppKit

/// The file tree's New File…, New Folder…, Rename…, Duplicate, a drop on
/// a folder and Move to Trash…: each asks in a sheet where it must, then
/// does it, and the tree and the editor follow.
extension TerminalWindowController {
    /// Asks for a name and creates an empty file (then opens it) or a folder.
    package func createItem(in folder: URL, folder isFolder: Bool) {
        askForName(
            title: isFolder ? "New Folder" : "New File", detail: "In \(folder.lastPathComponent)", initial: "",
            action: "Create"
        ) { [weak self] name in
            guard let self else { return nil }
            let url = folder.appendingPathComponent(name)
            if let problem = Self.nameProblem(name, at: url) { return problem }
            do {
                if isFolder {
                    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
                } else {
                    // A name with folders in it ("pkg/a.go") makes them too.
                    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                    guard FileManager.default.createFile(atPath: url.path, contents: Data()) else { return "Couldn't create it." }
                }
            } catch {
                return error.localizedDescription
            }
            self.tree.reload()
            if !isFolder { self.openInEditor(url) }
            return nil
        }
    }

    package func renameItem(_ url: URL) {
        let name = url.lastPathComponent
        askForName(title: "Rename", detail: name, initial: name, action: "Rename") { [weak self] newName in
            guard let self, newName != name else { return nil }
            let target = url.deletingLastPathComponent().appendingPathComponent(newName)
            // A change of case only is the same file to a case-insensitive disk.
            if newName.lowercased() != name.lowercased(), let problem = Self.nameProblem(newName, at: target) { return problem }
            // Resolved before the move, for the API client's requests and results.
            let resolved = url.resolvingSymlinksInPath().path
            do {
                try FileManager.default.moveItem(at: url, to: target)
            } catch {
                return error.localizedDescription
            }
            self.followMove(from: url, resolved: resolved, to: target)
            self.tree.reload()
            return nil
        }
    }

    /// What follows a file or folder that moved: its tabs in the editor
    /// (and the language server, closed and opened under the new name), an
    /// open .bru's request and what it last got. `resolved`: its path
    /// through symlinks, read before the move.
    package func followMove(from url: URL, resolved: String, to target: URL) {
        editor?.filesMoved(from: url, to: target)
        apiWorkspace.moveResults(from: url, resolved: resolved, to: target)
        editor?.requestsMoved()
        if apiWorkspace.visible { apiWorkspace.reload() }
    }

    /// A row dropped on a folder's (EDIT-G7): moved into it, or with
    /// `copy` (⌥ at the drop) copied. Only inside the tree's checkout, and
    /// never a folder into itself — said in a sheet. A name already there
    /// is asked about first: Keep Both names the new one as Finder names a
    /// duplicate; nothing is ever replaced.
    package func transferItem(_ source: URL, into folder: URL, copy: Bool) {
        if let refusal = FileTreeTransfer.refusal(moving: source, into: folder, root: tree.root, copy: copy) {
            if let message = refusal.message, let window {
                let alert = NSAlert()
                alert.messageText = copy ? "Can't copy “\(source.lastPathComponent)” there" : "Can't move “\(source.lastPathComponent)” there"
                alert.informativeText = message
                alert.beginSheetModal(for: window)
            }
            return
        }
        let target = FileTreeTransfer.target(for: source, in: folder)
        guard Self.itemExists(target) else { return performTransfer(source, to: target, copy: copy) }
        guard let window else { return }
        let isFolder = (try? source.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
        let kept = folder.appendingPathComponent(
            FileTreeTransfer.duplicateName(source.lastPathComponent, isDirectory: isFolder) { Self.itemExists(folder.appendingPathComponent($0)) })
        let asked = WriteConfirmation(
            title: "“\(source.lastPathComponent)” is already in “\(folder.lastPathComponent)”",
            scope: "In \((folder.path as NSString).abbreviatingWithTildeInPath)",
            detail: "Keep Both \(copy ? "copies" : "moves") it there as “\(kept.lastPathComponent)”. Nothing is replaced.", button: "Keep Both")
        asked.present(on: window) { [weak self] _ in self?.performTransfer(source, to: kept, copy: copy) }
    }

    /// Duplicate: a copy beside it, "name copy.ext" (then "copy 2"…).
    package func duplicateItem(_ url: URL) {
        let folder = url.deletingLastPathComponent()
        let isFolder = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
        let name = FileTreeTransfer.duplicateName(url.lastPathComponent, isDirectory: isFolder) {
            Self.itemExists(folder.appendingPathComponent($0))
        }
        performTransfer(url, to: folder.appendingPathComponent(name), copy: true)
    }

    /// The move or copy itself, to a path nothing holds; a failure said.
    private func performTransfer(_ source: URL, to target: URL, copy: Bool) {
        do {
            if copy {
                try FileManager.default.copyItem(at: source, to: target)
            } else {
                let resolved = source.resolvingSymlinksInPath().path
                try FileManager.default.moveItem(at: source, to: target)
                followMove(from: source, resolved: resolved, to: target)
            }
        } catch {
            if let window { NSAlert(error: error).beginSheetModal(for: window) }
            return
        }
        tree.reload()
    }

    /// Something is at `url` — a broken symlink too (lstat, not stat).
    package nonisolated static func itemExists(_ url: URL) -> Bool {
        (try? FileManager.default.attributesOfItem(atPath: url.path)) != nil
    }

    /// Asks, then moves it to the Trash (so it can come back). Its tabs in
    /// the editor close — said in the question when one has unsaved edits.
    /// `said`: more the question says — what a note's links lose (NOTE-U7).
    package func trashItem(_ url: URL, said extra: String? = nil) {
        guard let window else { return }
        let isFolder = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
        let path = url.standardizedFileURL.path
        let unsaved =
            editor?.buffers.filter {
                guard let open = $0.url?.standardizedFileURL.path, $0.document.isDirty else { return false }
                return open == path || open.hasPrefix(path + "/")
            }.map(\.name) ?? []
        var detail = isFolder ? "The folder and everything in it." : "You can put it back from the Trash."
        if !unsaved.isEmpty { detail += " Unsaved changes to \(unsaved.joined(separator: ", ")) will be lost." }
        if let extra { detail += " " + extra }
        // The shared sheet, where it is as its scope, Return on Cancel (D-1).
        let asked = WriteConfirmation(
            title: "Move “\(url.lastPathComponent)” to the Trash?",
            scope: "In \((url.deletingLastPathComponent().path as NSString).abbreviatingWithTildeInPath)", detail: detail, button: "Move to Trash",
            destroys: true)
        asked.present(on: window) { [weak self] _ in
            guard let self else { return }
            do {
                try FileManager.default.trashItem(at: url, resultingItemURL: nil)
            } catch {
                NSAlert(error: error).beginSheetModal(for: window)
                return
            }
            self.editor?.filesRemoved(at: url)
            self.tree.reload()
            // A request or folder of the API panel's: it follows.
            if self.apiWorkspace.visible { self.apiWorkspace.reload() }
        }
    }

    /// Why `name` can't be used, or nil.
    package nonisolated static func nameProblem(_ name: String, at url: URL) -> String? {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty { return "A name, please." }
        if trimmed.hasPrefix("/") || trimmed.split(separator: "/").contains(where: { $0 == ".." || $0 == "." }) {
            return "The name can't leave this folder."
        }
        if FileManager.default.fileExists(atPath: url.path) { return "“\(trimmed)” is already there." }
        return nil
    }

    /// A sheet with a name field. `submit` answers nil when done, or why not
    /// — the sheet stays up with that said, the field as typed.
    package func askForName(title: String, detail: String, initial: String, action: String, submit: @escaping (String) -> String?) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.addButton(withTitle: action)
        alert.addButton(withTitle: "Cancel")
        let field = NSTextField(string: initial)
        field.frame = NSRect(x: 0, y: 0, width: 280, height: 24)
        field.identifier = NSUserInterfaceItemIdentifier("fileNameField")
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        // The name without its extension selected, as Finder does.
        if let dot = initial.lastIndex(of: "."), dot != initial.startIndex {
            field.currentEditor()?.selectedRange = NSRange(initial.startIndex..<dot, in: initial)
        }
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn, let self else { return }
            let name = field.stringValue.trimmingCharacters(in: .whitespaces)
            if let problem = submit(name) {
                // Again, with what was wrong.
                self.askForName(title: title, detail: problem, initial: name, action: action, submit: submit)
            }
        }
    }
}
