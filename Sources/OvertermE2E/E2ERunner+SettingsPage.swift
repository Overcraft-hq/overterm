#if E2E
import AppKit

/// #86's checks of the Settings page: the JSON view's edits never dropped
/// unasked. Models and the window's sheets are read; nothing is typed.
extension E2ERunner {
    func settingsPageChecks() async {
        await unsavedDraftChecks()
        await shortcutClashChecks()
        await searchResultsChecks()
        valueFieldChecks()
        await ghosttyConfigChecks()
        await jsonEditorChecks()
        await sectionResetChecks()
        await pageKeysChecks()
        await helpKeyChecks()
    }

    /// SET-N4: a setting's help that names a command says the key bound
    /// now — rebound, the help follows; unbound, the command's name alone.
    private func helpKeyChecks() async {
        let keys = Keybindings.shared
        let page = app.settingsPage
        guard let zoom = KeyCommands.byID["editor.toggleZoom"] else { return check("Zoom Editor's command", false) }
        app.openSettings(.editor)
        page.mode = .ui
        page.search = "open files zoomed"
        defer {
            keys.reset(zoom)
            page.search = ""
        }
        guard let view = app.settingsView else { return check("the settings view", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        func says(_ words: String) -> Bool { Self.accessibilityElementTexts(view).contains { $0.contains(words) } }
        let now = KeyHints.help("Zoom Editor", command: "editor.toggleZoom")
        check("Open files zoomed's help says Zoom Editor's key", await eventually(3) { says("and \(now) or the header") }, now)
        keys.set(zoom, to: KeyCombo("ctrl+alt+cmd+z"))
        check("rebound, the help follows", await eventually(3) { says("and Zoom Editor (⌃⌥⌘Z) or the header") })
        keys.set(zoom, to: nil)
        check("unbound, it names the command alone", await eventually(3) { says("and Zoom Editor or the header") })
    }

    /// SET-G4: Keyboard Shortcuts lists the pages' own keys, read only,
    /// under each page's heading; a search for one finds it there.
    private func pageKeysChecks() async {
        let page = app.settingsPage
        app.openSettings(.shortcuts)
        page.mode = .ui
        guard let view = app.settingsView else { return check("the settings view", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        // Searched, so the rows are near the top rather than below every command.
        page.search = "docker page"
        check(
            "the pages' keys are listed, said to be read only",
            await eventually(3) { Self.accessibilityPress("settings.pageKeys.note", in: view, press: false) })
        check(
            "Docker's selection keys under its heading",
            await eventually(3) { Self.accessibilityPress("settings.pageKeys.Docker page · The selection", in: view, press: false) })
        page.search = "cordon"
        check(
            "a search finds Kubernetes' cordon key",
            SettingsSection.shortcuts.matches("cordon") && SettingsSection.pageKeyRows("cordon").contains { $0.heading.hasPrefix("Kubernetes page") })
        page.search = ""
    }

    /// SET-G7: a section's Reset Section… names every setting it takes
    /// back, asked first; Reset writes them out of the file in one go,
    /// the other sections' settings left.
    private func sectionResetChecks() async {
        let settings = Settings.shared
        let page = app.settingsPage
        let before = settings.fileText
        defer { settings.save(text: before) }
        settings.set("general.confirmClose", .string("whenRunning"))
        settings.set("general.restoreScrollback", .bool(false))
        settings.set("editor.fontSize", .int(15))
        app.openSettings(.general)
        page.mode = .ui
        if let view = app.settingsView {
            Self.accessibilityTree(true)
            check(
                "General's header offers Reset Section…",
                await eventually(3) { Self.accessibilityPress("settings.resetSection", in: view, press: false) })
            Self.accessibilityTree(false)
        }
        check(
            "it would take back General's two, not the editor's",
            page.resettable(in: .general, settings: settings).map(\.key).sorted() == ["general.confirmClose", "general.restoreScrollback"])
        page.askSectionReset(.general, settings: settings)
        check("Reset Section… asks first", await eventually(3) { self.window.attachedSheet != nil })
        let texts = sheetTexts().joined(separator: "\n")
        check(
            "naming each setting by its key",
            texts.contains("Reset General to Its Defaults?") && texts.contains("general.confirmClose") && texts.contains("general.restoreScrollback"), texts)
        check("Cancel writes nothing", clickSheetButton("Cancel") && settings.isSet("general.confirmClose"))
        _ = await eventually(2) { self.window.attachedSheet == nil }
        page.askSectionReset(.general, settings: settings)
        _ = await eventually(3) { self.window.attachedSheet != nil }
        let reset = clickSheetButton("Reset")
        check(
            "Reset takes them back, the editor's kept",
            await eventually(3) {
                reset && !settings.isSet("general.confirmClose") && !settings.isSet("general.restoreScrollback") && settings.isSet("editor.fontSize")
            }, settings.fileText)
    }

    /// SET-U11: the JSON view is the app's embedded editor — JSON's grammar,
    /// the draft both ways, the schema's keys completed, ⌘S the page's Save.
    private func jsonEditorChecks() async {
        let settings = Settings.shared
        let page = app.settingsPage
        let before = settings.fileText
        app.openSettings(.general)
        page.mode = .json
        check(
            "the JSON view is the app's editor, showing the page's buffer",
            // In the window too: the editor is made before the view that
            // shows it, and completion asks its window where to draw.
            await eventually(3) {
                page.madeJSONEditor?.active === page.jsonBuffer && page.jsonBuffer.storage.string == settings.fileText && page.madeJSONEditor?.view.window != nil
            })
        guard let editor = page.madeJSONEditor else { return }
        check("coloured as JSON", page.jsonBuffer.language?.id == "json", page.jsonBuffer.language?.id ?? "nil")
        let typed = "{\n  \"general.confirmClose\": \"whenRunning\",\n  \"appearance.font"
        EditorViewController.replaceWhole(page.jsonBuffer, with: typed)
        check("what the editor holds is the draft", page.draft == typed && page.draftEdited)
        editor.textView.setSelectedRange(NSRange(location: (typed as NSString).length, length: 0))
        let offered = editor.updateSettingsJSONCompletion(keybindings: false)
        check(
            "a key completes from the schema", offered && editor.completion?.candidates.contains { $0.label == "appearance.fontSize" } == true,
            (editor.completion?.candidates.prefix(5).map(\.label).joined(separator: ", ") ?? "nil")
                + " offered \(offered), in a window \(editor.view.window != nil), selection \(editor.textView.selectedRange()), text \(editor.textView.string.suffix(30))")
        editor.dismissCompletion()
        page.reload(saved: settings.fileText)
        check("a reload reaches the editor", page.jsonBuffer.storage.string == settings.fileText && !page.draftEdited)
        // ⌘W in the JSON editor is the Settings tab's Close, which asks:
        // the editor lets the key go on to the menu, its buffer kept.
        check(
            "⌘W in the JSON editor passes on to the tab's Close",
            !editor.perform("editor.closeFile") && editor.active === page.jsonBuffer)
        let saved = settings.fileText + "// saved with ⌘S\n"
        EditorViewController.replaceWhole(page.jsonBuffer, with: saved)
        editor.saveDocument(nil)
        check("⌘S in the editor is the page's Save", await eventually(3) { settings.fileText == saved && !page.draftEdited }, settings.fileText)
        settings.save(text: before)
        _ = await eventually(3) { settings.fileText == before }
        page.show(.general)
    }

    /// SET-U13: Ghostty's config opens in Overterm's editor; missing, it is
    /// said and made only on Create. A scratch path, never the user's.
    private func ghosttyConfigChecks() async {
        let page = app.settingsPage
        let real = page.ghosttyConfig
        defer { page.ghosttyConfig = real }
        page.ghosttyConfig = scratch.appendingPathComponent("ghostty-config-86/config")
        app.openSettings(.appearance)
        page.openGhosttyConfig()
        check(
            "a missing Ghostty config is said, not made",
            page.ghosttyConfigMissing && !FileManager.default.fileExists(atPath: page.ghosttyConfig.path) && app.store.settingsShowing)
        guard let view = app.settingsView else { return check("the Settings page", false) }
        Self.accessibilityTree(true)
        check(
            "with Create offered",
            await eventually(3) { Self.accessibilityElement("settings.ghosttyConfig.missing", in: view)?.text.contains("doesn't exist yet") == true })
        // Create pressed as a person would, never the model's call: a prompt
        // that lost its button would still say the file is missing.
        let offered = await eventually(3) { Self.accessibilityPress("settings.ghosttyConfig.create", in: view, press: false) }
        check("its Create presses", offered && Self.accessibilityPress("settings.ghosttyConfig.create", in: view))
        Self.accessibilityTree(false)
        let path = page.ghosttyConfig.standardizedFileURL.path
        check(
            "Create makes it and opens it in Overterm's editor",
            await eventually(3) { self.app.editor?.active?.url?.standardizedFileURL.path == path } && !app.store.settingsShowing,
            app.editor?.active?.url?.path ?? "nil")
    }

    /// SET-U10: a number typed is checked against its setting's range, and
    /// a font typed against this Mac's fonts.
    private func valueFieldChecks() {
        guard let size = SettingsSchema.all.first(where: { $0.key == "editor.fontSize" }), case .integer(let range, _, _) = size.kind else {
            return check("editor.fontSize is an integer", false)
        }
        check("a font size typed inside the range is taken", SettingsPageModel.integer("\(range.upperBound)", in: range) == .success(range.upperBound))
        check("one outside it is refused, said", (try? SettingsPageModel.integer("\(range.upperBound + 1)", in: range).get()) == nil)
        let installed = NSFontManager.shared.availableFontFamilies
        check("an installed font typed in any case is found", (try? SettingsPageModel.fontFamily("menlo", installed: installed).get()) == "Menlo")
        check("a missing one is said", (try? SettingsPageModel.fontFamily("No Such Font 86", installed: installed).get()) == nil)
    }

    /// SET-U5: a search shows every match under its section in one list,
    /// and each section in the list says how many.
    private func searchResultsChecks() async {
        let page = app.settingsPage
        app.openSettings(.general)
        page.search = "theme"
        check("searching leaves the section where it was", page.section == .general && page.searching)
        guard let view = app.settingsView else { return check("the settings view", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        check(
            "every matching section's rows show under its header, together",
            await eventually(3) {
                Self.accessibilityPress(SettingsPageModel.resultsAnchor(.themes), in: view, press: false)
                    && Self.accessibilityPress(SettingsPageModel.resultsAnchor(.editor), in: view, press: false)
            })
        let count = Self.accessibilityElement("settings.matchCount.editor", in: view)?.text ?? ""
        check("the list counts each section's matches", count == "\(SettingsSection.editor.matchCount("theme"))", count)
        page.reveal(.editor)
        check("a section picked while searching is scrolled to, not opened", page.section == .general && page.searching)
        page.search = ""
    }

    /// SET-U8: a key another command has is asked about in the row —
    /// Reassign / Keep Both / Cancel — before anything is written.
    private func shortcutClashChecks() async {
        let keys = Keybindings.shared
        let page = app.settingsPage
        keys.resetAll()
        guard let split = KeyCommands.byID["splits.right"], let newTab = KeyCommands.byID["tabs.new"], let taken = keys.key(for: newTab)
        else { return check("the commands", false) }
        app.openSettings(.shortcuts)
        let before = keys.fileText
        page.record(split, taken, keybindings: keys)
        check("a taken key asks in its row", page.shortcutClash?.holders == ["tabs.new"] && keys.fileText == before, keys.fileText)
        if let view = app.settingsView {
            Self.accessibilityTree(true)
            check(
                "the row says whose it is, with Reassign, Keep Both and Cancel",
                await eventually(3) { Self.accessibilityElement("settings.shortcut.clash.splits.right", in: view)?.text.contains("is already New Tab") == true },
                Self.accessibilityElement("settings.shortcut.clash.splits.right", in: view)?.text ?? "nil")
            Self.accessibilityTree(false)
        }
        page.answerClash(.cancel, keybindings: keys)
        check("Cancel writes nothing", page.shortcutClash == nil && keys.fileText == before)
        page.record(split, taken, keybindings: keys)
        page.answerClash(.keepBoth, keybindings: keys)
        check("Keep Both binds it beside the other", keys.key(for: split) == taken && keys.key(for: newTab) == taken)
        if let view = app.settingsView {
            Self.accessibilityTree(true)
            check(
                "and the row says the conflict in words",
                await eventually(3) { Self.accessibilityPress("settings.shortcut.conflict.splits.right", in: view, press: false) })
            Self.accessibilityTree(false)
        }
        page.record(split, taken, keybindings: keys)
        check("recording the key it has asks nothing", page.shortcutClash == nil)
        keys.resetAll()
        page.record(split, taken, keybindings: keys)
        page.answerClash(.reassign, keybindings: keys)
        let menus = await eventually(3) {
            self.menuItem("tabs.new")?.keyEquivalent == "" && self.menuItem("splits.right")?.keyEquivalent.lowercased() == "t"
        }
        check(
            "Reassign moves it: the menu item loses its key", keys.key(for: split) == taken && keys.key(for: newTab) == nil && menus,
            "\(menuItem("tabs.new")?.keyEquivalent ?? "nil") \(menuItem("splits.right")?.keyEquivalent ?? "nil")")
        keys.resetAll()
        _ = await eventually(3) { self.menuItem("tabs.new")?.keyEquivalent.lowercased() == "t" }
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
        // Typed once the view shows its editor, as a person types. The
        // section's change reaches the view on that update: it used to load
        // the file again then, over what was typed (`sectionShown`).
        check(
            "the JSON view shows its editor", await eventually(3) { page.madeJSONEditor?.active === page.jsonBuffer && page.madeJSONEditor?.view.window != nil })
        page.draft = settings.fileText + "// typed in the JSON view\n"
        check("an edit marks it", page.draftEdited)
        if let view = app.settingsView {
            Self.accessibilityTree(true)
            check(
                "a dot beside JSON says so", await eventually(3) { Self.accessibilityPress("settings.json.unsaved", in: view, press: false) },
                "edited \(page.draftEdited), draft \(page.draft == nil ? "none" : "kept"), mode \(page.mode), section \(page.section)")
            Self.accessibilityTree(false)
        }
        page.select(.agents, settings: settings, keybindings: keys)
        check(
            "another section asks first", await eventually(2) { self.window.attachedSheet != nil },
            "edited \(page.draftEdited), section \(page.section), a window to ask on \(page.hostWindow?() != nil)")
        check(
            "Save / Discard / Cancel, about settings.json",
            sheetTexts().contains("Save your changes to settings.json?") && clickSheetButton("Cancel"), "\(sheetTexts())")
        // Answered once the page has heard it, not when the sheet goes: a
        // question asked before then is the one still open, and ignored.
        let cancelled = await eventually(2) { self.window.attachedSheet == nil && !page.draftQuestionOpen }
        check("Cancel stays, the edits kept", cancelled && page.section == .general && page.draftEdited)
        page.select(.agents, settings: settings, keybindings: keys)
        _ = await eventually(2) { self.window.attachedSheet != nil }
        let discarded = clickSheetButton("Discard")
        check(
            "Discard goes on", await eventually(2) { discarded && page.section == .agents && page.draft == nil },
            "pressed \(discarded), section \(page.section), draft \(page.draft == nil ? "none" : "kept"), mode \(page.mode)")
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
            await eventually(3) { saved && !self.app.store.settingsOpen && settings.fileText.contains("// saved on close") },
            "saved \(saved), open \(app.store.settingsOpen), sheet \(sheetTexts()), edited \(page.draftEdited): \(settings.fileText)")
        settings.save(text: before)
        _ = await eventually(3) { settings.fileText == before }
    }
}
#endif
