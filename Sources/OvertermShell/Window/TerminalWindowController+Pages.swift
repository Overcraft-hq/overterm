import AppKit
import Combine

// MARK: The pages over the body, as declared (WorkspacePage)

extension TerminalWindowController {
    /// A page wired from its declaration: told when it shows and hides —
    /// the emitted value, since `showingOverlay` isn't set yet.
    package func declarePage(_ page: WorkspacePage) {
        pages.declare(page)
        guard let changed = page.visibilityChanged else { return }
        let overlay = page.overlay
        store.$showingOverlay
            .map { $0 == overlay }
            .removeDuplicates()
            .sink { visible in changed(visible) }
            .store(in: &cancellables)
    }

    /// Settings's tab: its view is made with the window; its ✕ asks about
    /// edits in the JSON view not saved — Save / Discard / Cancel, the
    /// page shown for the question (SET-U2) — then drops the draft.
    package func settingsWorkspacePage() -> WorkspacePage {
        settingsPage.hostWindow = { [weak self] in self?.window }
        // The JSON view's editor: the app's, embedded (SET-U11).
        settingsPage.makeJSONEditor = { [weak self] in
            guard let self, let theme = self.theme else { return nil }
            let runtime = GhosttyRuntime.shared
            let editor = EditorViewController(
                theme: theme, background: runtime.backgroundColor, foreground: runtime.foregroundColor, opener: self.opener, embedded: true)
            // ⌘W in it closes the Settings tab (`closeSelectedTab`), which
            // asks about the draft — never the page's buffer alone.
            editor.closeFilePassesOn = true
            return editor
        }
        // A file the page opens (Ghostty's config): the editor, uncovered.
        settingsPage.openFile = { [weak self] url in
            self?.hideOverlay(focus: false)
            self?.openInEditor(url)
        }
        var page = WorkspacePage(.settings)
        page.mayClose = { [weak self] close in
            guard let self else { return }
            if self.settingsPage.draftEdited { self.showOverlay(.settings) }
            self.settingsPage.settleDraft(settings: .shared, keybindings: .shared, then: close)
        }
        page.closed = { [weak self] in self?.settingsPage.dropDraft() }
        return page
    }

    /// A page from the menu: shown, its list given the keyboard — or, while
    /// it shows, back to the terminal.
    package func togglePage(_ overlay: WorkspaceOverlay) {
        if store.showingOverlay == overlay {
            hideOverlay()
        } else {
            showOverlay(overlay)
            if pages[overlay]?.hasList == true { focusPageList(overlay) }
        }
    }

    /// The keyboard to a showing page's list — AppKit's way, since SwiftUI's
    /// focus wouldn't take it back from a filter field. The table exists
    /// only once SwiftUI has laid the list out: a `ResourceTable`'s is given
    /// it when it comes into the window (`WorkspacePages.focusList`),
    /// however late; another page's table is tried again shortly.
    package func focusPageList(_ overlay: WorkspaceOverlay, attempts: Int = 10) {
        guard store.showingOverlay == overlay, pages[overlay]?.hasList == true, pages.view(overlay) != nil else {
            pages.cancelListFocus(overlay)
            return
        }
        guard !pages.focusList(overlay, in: window), pages.pendingListFocus == overlay, attempts > 0 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            guard self?.pages.pendingListFocus == overlay else { return }
            self?.focusPageList(overlay, attempts: attempts - 1)
        }
    }

    /// The page shows in this window and its list — the page's first table,
    /// the one `focusPageList` gives the keyboard, not a text field's editor
    /// — is the first responder. A table in a detail (a build's steps) is
    /// not the list: there ⌫ would remove the selected build.
    package func pageListHasKeyboard(_ overlay: WorkspaceOverlay, _ event: NSEvent? = nil) -> Bool {
        guard store.showingOverlay == overlay, event?.window ?? window === window, let page = pages.view(overlay),
            let table = window?.firstResponder as? NSTableView
        else { return false }
        return table.isDescendant(of: page) && pages.list(overlay) === table
    }

    /// Letters act on a page's list while its table has the keyboard; in a
    /// filter field they are text. SwiftUI's own key handling is macOS 14.
    package func installPageKeys() {
        pageKeys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            self?.noteKubernetesWindowInput(event)
            guard let self, !self.keySequenceTakes(event), self.handlePageKey(event) else { return event }
            return nil
        }
    }

    /// A key down: the showing page's when its list has the keyboard and the
    /// key means something there, with no ⌘, ⌃ or ⌥ — those are menus'.
    package func handlePageKey(_ event: NSEvent) -> Bool {
        if handleBrowserChipKey(event) { return true }
        if handleDockerSlotCommandKey(event) { return true }
        if handlePageCommandKey(event) { return true }
        if let overlay = store.showingOverlay, let press = pages[overlay]?.optionPress,
            event.modifierFlags.intersection([.command, .control, .option, .shift]) == .option, pageListHasKeyboard(overlay, event),
            let characters = event.charactersIgnoringModifiers
        {
            return press(characters)
        }
        guard let overlay = store.showingOverlay, let press = pages[overlay]?.press, pageListHasKeyboard(overlay, event),
            WorkspacePage.isListKey(event.modifierFlags), let characters = event.characters
        else { return false }
        return press(characters)
    }

    /// ⌘ and a key while a page shows (its `commandPress`), unless a text
    /// field is being typed in: there ⌘[ is the field's.
    package func handlePageCommandKey(_ event: NSEvent) -> Bool {
        guard let overlay = store.showingOverlay, let press = pages[overlay]?.commandPress, event.window ?? window === window,
            event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command, let characters = event.charactersIgnoringModifiers
        else { return false }
        if let editor = window?.firstResponder as? NSTextView, editor.isEditable { return false }
        return press(characters)
    }

    /// A switcher: the palette on one group, or closed when it already is.
    package func togglePalette(scope: PaletteItem.Group) {
        if paletteView?.isHidden == false, palette.scope == scope { return hidePalette() }
        // A switcher, not ⌘K: T3 neither counted nor shown.
        if paletteView?.isHidden != false { openPalette(countingTip: false) }
        palette.scope = scope
    }
}
