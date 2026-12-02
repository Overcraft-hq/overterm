import AppKit

// MARK: Save Snapshot… of an Ask Why brief (K8S-N8)

extension TerminalWindowController {
    /// The snapshot shown whole — scrubbed already, read-only, selectable —
    /// with Save as Note, Copy and Cancel: nothing is written or copied
    /// until one is pressed. An isolated run shows no sheet; its scenario
    /// reads `kubernetesSnapshotShown` and presses through
    /// `keepKubernetesSnapshot`.
    package func presentKubernetesSnapshot(_ snapshot: KubeBriefSnapshot) {
        kubernetesSnapshotShown = snapshot
        guard !AppEnvironment.isIsolated, let window else { return }
        guard window.attachedSheet == nil else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = "Save Snapshot of \(snapshot.name)"
        alert.informativeText =
            "What Ask Why read, values that look like credentials masked. Save as Note writes it as a new note in \(notes.vault.name); Copy puts it on the clipboard, for a pull request's comment."
            + (snapshot.production ? " It is about a production context." : "")
        let scroll = NSTextView.scrollableTextView()
        scroll.frame = NSRect(x: 0, y: 0, width: 620, height: 340)
        scroll.hasVerticalScroller = true
        if let text = scroll.documentView as? NSTextView {
            text.isEditable = false
            text.isSelectable = true
            text.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
            text.string = snapshot.text
            text.setAccessibilityIdentifier("kubernetes.snapshot.text")
        }
        alert.accessoryView = scroll
        alert.addButton(withTitle: "Save as Note")
        alert.addButton(withTitle: "Copy")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            switch response {
            case .alertFirstButtonReturn: self?.keepKubernetesSnapshot(snapshot, asNote: true)
            case .alertSecondButtonReturn: self?.keepKubernetesSnapshot(snapshot, asNote: false)
            default: break
            }
        }
    }

    /// A press on the snapshot's sheet: a new note in the vault — through
    /// `NoteFiles`, never over one, opened in the editor — or the clipboard.
    /// The note written, else nil.
    @discardableResult
    package func keepKubernetesSnapshot(_ snapshot: KubeBriefSnapshot, asNote: Bool) -> URL? {
        guard asNote else {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(snapshot.text, forType: .string)
            return nil
        }
        do {
            let url = try notes.newNote(base: snapshot.name, text: snapshot.text)
            if !AppEnvironment.isIsolated { openNote(url) }
            return url
        } catch {
            alert("Snapshot not saved", "Couldn't write the note in \(notes.vault.name): \(error.localizedDescription)")
            return nil
        }
    }
}
