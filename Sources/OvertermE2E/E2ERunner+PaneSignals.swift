#if E2E
import AppKit

extension E2ERunner {
    /// TERM-G9: libghostty's three signals the app used to drop — a
    /// selection made without the mouse, the renderer's health, a key
    /// sequence waiting for its next key.
    package func paneSignalChecks() async {
        app.newTab(in: scratch)
        guard let pane = app.store.selected?.terminal, let content = app.window?.contentView else {
            return check("a tab for libghostty's signals", false)
        }
        check("its shell is up", await eventually(15) { pane.shellReported })
        pane.insertText("echo selected-by-keys")
        pane.pressReturn()
        check("something to select", await eventually(5) { (pane.visibleText ?? "").contains("selected-by-keys") })

        // ⌘A is Ghostty's select_all: no mouse, so only SELECTION_CHANGED
        // can tell the selection bar.
        app.hideSelectionBar()
        pane.perform(binding: "select_all")
        check("a selection made by a binding shows the selection bar", await eventually(5) { self.app.selectionBarShown })
        app.hideSelectionBar()

        let blocks = app.blocks(of: pane)
        // SwiftUI builds its accessibility tree only when asked.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        blocks.rendererHealth(healthy: false)
        check("an unhealthy renderer is said in the header", await eventually(5) { Self.accessibilityPress("pane.rendererUnhealthy", in: content, press: false) })
        blocks.rendererHealth(healthy: true)
        check("and goes once it recovers", await eventually(5) { !Self.accessibilityPress("pane.rendererUnhealthy", in: content, press: false) })

        blocks.keySequence(active: true, key: "⌃A")
        check("a key sequence's first key is said", await eventually(5) { Self.accessibilityPress("pane.keySequence", in: content, press: false) })
        check("in words", blocks.pendingKeys.map(PaneBlocks.waiting(for:)) == "⌃A … waiting for the next key", blocks.pendingKeys ?? "none")
        blocks.keySequence(active: false, key: nil)
        check("and goes when the sequence ends", await eventually(5) { !Self.accessibilityPress("pane.keySequence", in: content, press: false) })
    }
}
#endif
