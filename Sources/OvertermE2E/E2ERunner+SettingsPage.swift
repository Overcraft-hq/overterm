#if E2E
import AppKit

/// #86's checks of the Settings page: the JSON view's edits never dropped
/// unasked. Models and the window's sheets are read; nothing is typed.
extension E2ERunner {
    func settingsPageChecks() async {
        await unsavedDraftChecks()
    }

    /// SET-U2: edits in the JSON view are marked by the JSON button, and
    /// switching section or closing the tab asks Save / Discard / Cancel.
    private func unsavedDraftChecks() async {
        let settings = Settings.shared
        let keys = Keybindings.shared
        let page = app.settingsPage
        let before = settings.fileText
        app.openSettings(.general)
        page.mode = .json
        page.follow(saved: settings.fileText)
        check("an untouched JSON view isn't marked", !page.draftEdited)
        page.draft = settings.fileText + "// typed in the JSON view\n"
        check("an edit marks it", page.draftEdited)
        if let view = app.settingsView {
            Self.accessibilityTree(true)
            check(
                "a dot beside JSON says so", await eventually(3) { Self.accessibilityPress("settings.json.unsaved", in: view, press: false) })
            Self.accessibilityTree(false)
        }
        page.select(.agents, settings: settings, keybindings: keys)
        check("another section asks first", await eventually(2) { self.window.attachedSheet != nil })
        check(
            "Save / Discard / Cancel, about settings.json",
            sheetTexts().contains("Save your changes to settings.json?") && clickSheetButton("Cancel"), "\(sheetTexts())")
        let cancelled = await eventually(2) { self.window.attachedSheet == nil }
        check("Cancel stays, the edits kept", cancelled && page.section == .general && page.draftEdited)
        page.select(.agents, settings: settings, keybindings: keys)
        _ = await eventually(2) { self.window.attachedSheet != nil }
        let discarded = clickSheetButton("Discard")
        check("Discard goes on", await eventually(2) { discarded && page.section == .agents && page.draft == nil })
        check("and the file is as it was", settings.fileText == before)

        // Closing the tab asks too; Save writes the edits, then it closes.
        app.openSettings(.general)
        page.mode = .json
        page.follow(saved: settings.fileText)
        page.draft = settings.fileText + "// saved on close\n"
        app.closeOverlay(.settings)
        let asked = await eventually(2) { self.window.attachedSheet != nil }
        check("closing the Settings tab asks", asked && app.store.settingsOpen)
        let saved = clickSheetButton("Save")
        check(
            "Save writes them, then it closes",
            await eventually(3) { saved && !self.app.store.settingsOpen && settings.fileText.contains("// saved on close") }, settings.fileText)
        settings.save(text: before)
        _ = await eventually(3) { settings.fileText == before }
    }
}
#endif
