import AppKit

/// A Bruno request file in the editor: shown as a request (APIRequestView)
/// over its text, every edit made there written into the text — so it is
/// saved, undone and reloaded like any file.
extension EditorViewController {
    /// A `.bru` request gets its model; collection.bru and folder.bru the
    /// same tabs, where they apply, and an environment its table (API-U10)
    /// — each over its text, which the eye shows.
    package func attachRequest(_ buffer: EditorBuffer) {
        guard let url = buffer.url, url.pathExtension == "bru", buffer.document.unavailable == nil else { return }
        let kind = APIFileKind.of(url)
        if kind == .environment {
            let model = APIEnvironmentModel(url: url, text: buffer.storage.string, workspace: apiWorkspace)
            model.onEdit = { [weak self, weak buffer] text in
                guard let self, let buffer else { return }
                self.replaceText(of: buffer, with: text)
            }
            buffer.requestPart = model
            buffer.showsPreview = true
            return
        }
        let model = APIRequestModel(url: url, text: buffer.storage.string, workspace: apiWorkspace, kind: kind)
        guard kind != .request || model.file.isRequest else { return }
        model.onEdit = { [weak self, weak buffer] text in
            guard let self, let buffer else { return }
            self.replaceText(of: buffer, with: text)
        }
        buffer.request = model
        buffer.showsPreview = true
    }

    // MARK: Drafts

    /// A request started with New Request and not saved yet.
    package func isDraft(_ buffer: EditorBuffer) -> Bool {
        buffer.url.map { apiWorkspace?.isDraft($0) == true } ?? false
    }

    /// Saves a new request: asks its name, then puts it in the folder it was
    /// started from — its tab following it there. `done(false)` when
    /// cancelled.
    package func saveDraft(_ buffer: EditorBuffer, then done: ((Bool) -> Void)? = nil) {
        guard let window = view.window, let draft = buffer.url, let workspace = apiWorkspace else {
            done?(false)
            return
        }
        let folder = workspace.place(of: draft).deletingLastPathComponent()
        let collection = workspace.collection(containing: draft)
        let alert = NSAlert()
        alert.messageText = "Save Request"
        alert.informativeText =
            "In “\(collection?.name ?? folder.lastPathComponent)”"
            + (collection.map { folder.standardizedFileURL != $0.root.standardizedFileURL } == true ? ", in “\(folder.lastPathComponent)”" : "")
            + (collection?.isPersonal == true ? " — yours, on this Mac." : " — in the checkout.")
        let field = NSTextField(string: buffer.request?.file.name ?? "New Request")
        field.frame = NSRect(x: 0, y: 0, width: 260, height: 22)
        alert.accessoryView = field
        alert.addButton(withTitle: "Save")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard let self, response == .alertFirstButtonReturn else {
                done?(false)
                return
            }
            let name = field.stringValue.trimmingCharacters(in: .whitespaces)
            do {
                // What is in the editor, then moved in under its name.
                try buffer.document.save(buffer.storage.string, overwriting: true)
                let target = try workspace.saveDraft(draft, named: name.isEmpty ? "New Request" : name)
                self.filesMoved(from: draft, to: target)
                self.reloadIfChangedOnDisk()
                self.requestsMoved()
                self.onSaved?()
                done?(true)
            } catch {
                NSAlert(error: error).beginSheetModal(for: window)
                done?(false)
            }
        }
    }

    /// Files were renamed under open requests: each request's model is made
    /// again for its file's new path.
    package func requestsMoved() {
        var changed = false
        for buffer in buffers where buffer.apiPartURL != nil && buffer.apiPartURL?.standardizedFileURL != buffer.url?.standardizedFileURL {
            buffer.requestPart = nil
            attachRequest(buffer)
            changed = true
        }
        if changed { updatePreview() }
    }

    /// The window's API client arrived (or changed): open requests use it.
    package func apiWorkspaceChanged() {
        for buffer in buffers where buffer.apiPartURL != nil {
            buffer.requestPart = nil
            attachRequest(buffer)
        }
        updatePreview()
    }
}
