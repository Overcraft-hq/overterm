import AppKit

/// View ▸ Presentation Mode (⇧⌃⌘P): the terminal alone and large, for a
/// screen share or a demo — and back as it was with the same keys.
///
/// Entering it notes what was open, shuts the columns beside the terminal
/// through their own toggles (so the sidebar's remembered visibility, the
/// right-hand slot and Overgit's reading stay right), hides the pane
/// headers and makes every terminal's font larger by `fontStep`. Leaving it
/// opens what it shut, and only that.
extension TerminalWindowController {
    /// What presenting shut, to open again on the way out.
    package struct Presentation {
        package var sidebar = false
        package var editor = false
        package var changes = false
        /// What the right-hand column showed — the browser or the
        /// simulator — to show again (BROW-U2).
        package var browser: BrowserColumnController.Mode?
        package var inbox = false
    }

    /// Points added to every terminal's font while presenting.
    package static let fontStep = 6

    package var isPresenting: Bool { presentation != nil }

    @objc package func togglePresentation(_ sender: Any?) {
        if presentation == nil { startPresenting() } else { stopPresenting() }
    }

    private func startPresenting() {
        var shut = Presentation()
        setEditorZoomed(false)
        if sidebarItem?.isCollapsed == false {
            shut.sidebar = true
            toggleFileTree(nil)
        }
        if let editorItem, !editorItem.isCollapsed {
            shut.editor = true
            Motion.shared.setAtOnce(editorItem, true)
        }
        if diffItem?.isCollapsed == false {
            shut.changes = true
            toggleDiff(nil)
        }
        // Shut whatever it shows, the simulator too — even with the
        // browser switched off — the slot kept for the way back.
        shut.browser = shutBrowserColumn()
        if inboxItem?.isCollapsed == false {
            shut.inbox = true
            toggleInbox(nil)
        }
        presentation = shut
        SplitHostView.presenting = true
        applyMetrics()
        resizeTerminalFonts(by: Self.fontStep)
        focusSelectedTerminal()
    }

    private func stopPresenting() {
        guard let shut = presentation else { return }
        presentation = nil
        SplitHostView.presenting = false
        applyMetrics()
        resizeTerminalFonts(by: -Self.fontStep)
        if shut.sidebar, sidebarItem?.isCollapsed == true { toggleFileTree(nil) }
        if shut.editor, let editorItem { Motion.shared.setAtOnce(editorItem, false) }
        if shut.changes, diffItem?.isCollapsed == true { toggleDiff(nil) }
        if let mode = shut.browser, browserItem?.isCollapsed == true { reopenBrowserColumn(mode) }
        if shut.inbox, inboxItem?.isCollapsed == true { toggleInbox(nil) }
        focusSelectedTerminal()
    }

    /// Every pane of every tab, larger or smaller by `points`.
    private func resizeTerminalFonts(by points: Int) {
        let action = points > 0 ? "increase_font_size:\(points)" : "decrease_font_size:\(-points)"
        for tab in store.liveTabs {
            for pane in tab.terminals { pane.perform(binding: action) }
        }
    }
}
