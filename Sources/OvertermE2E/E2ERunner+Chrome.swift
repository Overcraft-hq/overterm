#if E2E
import AppKit

/// The window's smaller ways in: the Dock icon's menu, `overterm://` links,
/// settings changed in ⌘K, the strip's buttons hidden, two-step shortcuts.
extension E2ERunner {
    func chromeScenario() async {
        await waitForPrompt()
        await dockMenuChecks()
        await linkChecks()
        await paletteChoiceChecks()
        await stripButtonChecks()
        await keySequenceChecks()
    }

    /// ⌘J then a key: held with its panel, done, given up.
    private func keySequenceChecks() async {
        let keys = Keybindings.shared
        let before = keys.fileText
        defer { keys.save(text: before) }
        keys.save(
            text: Keybindings.text(of: [
                .init(key: "cmd+j n", command: "tabs.new"), .init(key: "cmd+j cmd+b", command: "splits.bestFit"), .init(key: "cmd+k t", command: "tabs.new"),
            ]))
        check("⌘K stays the palette's, and it is said", keys.sequences.count == 2 && keys.sequenceProblems.count == 1, "\(keys.sequenceProblems)")
        func press(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) {
            guard
                let event = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                    context: nil, characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
            else { return }
            NSApp.sendEvent(event)
        }
        app.focusSelectedTerminal()
        let count = app.store.tabs.count
        press(38, "j", .command)
        check("the first key is held", app.keySequence.pending?.next.count == 2)
        await pause(0.3)
        await photo("key-sequence")
        Settings.shared.set("appearance.theme", .string(FreshInstall.lightTheme))
        await pause(0.6)
        await photo("key-sequence-light")
        Settings.shared.set("appearance.theme", nil)
        check("still held through a theme's change", app.keySequence.pending != nil)
        press(53, "\u{1b}")
        check("Esc gives it up", app.keySequence.pending == nil && app.store.tabs.count == count)
        press(38, "j", .command)
        press(45, "n")
        check("the second does the command", await eventually(5) { self.app.store.tabs.count == count + 1 })
        app.openSettings(.shortcuts)
        app.settingsPage.search = "new tab"
        await pause(0.5)
        await photo("key-sequence-settings")
        app.hideOverlay()
    }

    /// The strip's buttons: found where they are drawn, hidden and brought back.
    private func stripButtonChecks() async {
        func end(_ button: StripButton) -> StripEnd? {
            app.store.stripEndFrames[.button(button)].flatMap { app.store.stripEnd(at: CGPoint(x: $0.midX, y: $0.midY)) }
        }
        check("the browser's button is found where it is drawn", await eventually(3) { end(.browser) == .button(.browser) }, "\(app.store.stripEndFrames)")
        func choose(_ title: String, at place: StripEnd) -> Bool {
            guard let item = app.menu(for: place).items.first(where: { $0.title == title }), let action = item.action else { return false }
            return NSApp.sendAction(action, to: item.target, from: item)
        }
        await photo("strip-buttons")
        check("Hide Browser, by right-click", choose("Hide Browser", at: .button(.browser)))
        check("gone from the strip", await eventually(3) { self.app.store.stripEndFrames[.button(.browser)] == nil })
        await photo("strip-button-hidden")
        let titles = app.menu(for: .whole).items.map(\.title)
        check("the + offers it back, and Customize", titles.contains("Show Browser") && titles.contains("Customize Toolbar…"), titles.joined(separator: " | "))
        check("Show Browser", choose("Show Browser", at: .whole))
        check("back", await eventually(3) { end(.browser) == .button(.browser) })
        check("Customize opens Settings", choose("Customize Toolbar…", at: .whole))
        check("at the toolbar's rows", await eventually(3) { self.app.settingsPage.section == .appearance && self.app.store.showingOverlay != nil })
        await pause(0.4)
        await photo("strip-customize")
        app.hideOverlay()
    }

    /// ⌘K on a setting with a few values: listed in place, one picked.
    private func paletteChoiceChecks() async {
        app.showPalette(nil)
        guard await eventually(3, { self.app.paletteView?.isHidden == false }) else { return check("⌘K opens", false) }
        app.palette.query = "density"
        guard let row = app.palette.results.first(where: { $0.id == "setting.appearance.density" }) else { return check("the setting's row", false) }
        await pause(0.3)
        await photo("palette-setting")
        app.choosePaletteItem(row, run: true)
        check("its values, the palette still open", app.palette.choosing != nil && app.paletteView?.isHidden == false && app.palette.selected?.title == "Regular")
        await pause(0.3)
        await photo("palette-choices")
        if let compact = app.palette.results.first(where: { $0.title == "Compact" }) { app.choosePaletteItem(compact, run: true) }
        check("one picked: set, the palette gone", Settings.shared.string("appearance.density") == "compact" && app.paletteView?.isHidden == true)
        Settings.shared.set("appearance.density", nil)
    }

    private func dockMenuChecks() async {
        guard let first = app.store.selected else { return check("a tab", false) }
        check("nothing waits: the Dock's menu adds nothing", NSApp.delegate?.applicationDockMenu?(NSApp) == nil)
        first.customTitle = "asks"
        app.newTab(in: scratch)
        _ = await eventually(5) { self.app.store.selected !== first }
        first.activity.handle(.bell, visible: false)
        let menu = NSApp.delegate?.applicationDockMenu?(NSApp)
        check("the Dock's menu lists the tab that needs you", menu?.items.last?.title.hasPrefix("asks") == true, menu?.items.map(\.title).joined(separator: " | ") ?? "none")
        menu?.performActionForItem(at: (menu?.numberOfItems ?? 1) - 1)
        check("chosen: its tab", await eventually(3) { self.app.store.selected === first })
        // Shortcuts' action goes to the same one.
        guard let other = app.store.tabs.first(where: { $0 !== first }) else { return check("another tab", false) }
        app.store.select(other)
        first.activity.handle(.bell, visible: false)
        try? await ShortcutActions.goToWaitingTab()
        check("a shortcut goes to the tab that needs you", await eventually(3) { self.app.store.selected === first })
    }

    /// Links: a tab and a setting at once, a folder and a review asked first,
    /// anything else ignored and said.
    private func linkChecks() async {
        let count = app.store.tabs.count
        guard let first = app.store.tabs.first, let last = app.store.tabs.last, first !== last else { return check("two tabs for the links", false) }
        app.store.select(last)
        app.open(link: OvertermLink.toTab(id: first.id, name: "x"))
        check("a tab's link selects it", await eventually(3) { self.app.store.selected === first })
        app.store.select(last)
        app.open(link: "overterm://tab?name=ASKS")
        check("by its name too", await eventually(3) { self.app.store.selected === first })
        app.open(link: "overterm://settings/appearance.paneHeaders")
        check("a setting's link opens Settings there", await eventually(3) { self.app.settingsPage.section == .appearance && self.app.store.showingOverlay != nil })
        await photo("link-setting")
        app.hideOverlay()

        for bad in ["overterm://run?command=ls", "overterm://open?path=../x", "overterm://tab?name=nobody", "overterm://settings/no.such"] {
            app.inAppNotice.dismiss()
            app.open(link: bad)
            check("ignored, and said: \(bad)", app.inAppNotice.notice?.title == "A link was ignored" && window.attachedSheet == nil)
        }
        await photo("link-ignored")
        app.inAppNotice.dismiss()

        let folder = AppEnvironment.supportDirectory.appendingPathComponent("linked folder", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let path = folder.path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? ""
        app.open(link: "overterm://open?path=\(path)")
        check("a folder's link asks first", await eventually(3) { self.window.attachedSheet != nil })
        check("naming it, nothing opened yet", app.store.tabs.count == count)
        await photo("link-folder", of: window.attachedSheet?.contentView)
        app.open(link: "overterm://tab?name=asks")
        check("another link waits for no one: refused while asked", app.inAppNotice.notice != nil)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        _ = await eventually(3) { self.window.attachedSheet == nil }
        await pause(0.3)
        check("cancelled: no tab", app.store.tabs.count == count)
        app.open(link: "overterm://open?path=\(path)")
        _ = await eventually(3) { self.window.attachedSheet != nil }
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "Open Folder: a tab there",
            await eventually(8) { self.app.store.tabs.count == count + 1 && self.app.store.selected?.workingDirectory?.hasSuffix("linked folder") == true },
            app.store.selected?.workingDirectory ?? "nil")

        // Shortcuts' Open Checkout: the same question, in its own words.
        do {
            try await ShortcutActions.openCheckout(folder.path)
            check("a shortcut's folder is asked too", await eventually(3) { self.window.attachedSheet != nil })
            var busy = false
            do { try await ShortcutActions.newTask() } catch { busy = error as? ShortcutActions.Problem == .busy }
            check("a second one waits for no one: refused while asked", busy)
            if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
            await pause(0.3)
        } catch { check("a shortcut opens a checkout", false, "\(error)") }
        var refused = false
        do { try await ShortcutActions.openCheckout("src/../x") } catch { refused = true }
        check("a path that isn't one is refused", refused && window.attachedSheet == nil)

        app.inAppNotice.dismiss()
        app.open(link: "overterm://review?repo=acme/shop&number=12")
        check("no checkout of it open: said", await eventually(8) { self.app.inAppNotice.notice?.text.contains("acme/shop") == true })
        _ = try? await Git.run(["init", "-q"], in: folder)
        _ = try? await Git.run(["remote", "add", "origin", "https://github.com/acme/shop.git"], in: folder)
        app.inAppNotice.dismiss()
        app.open(link: "overterm://review?repo=acme/shop&number=12")
        check("a review's link asks first", await eventually(8) { self.window.attachedSheet != nil })
        await photo("link-review", of: window.attachedSheet?.contentView)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        await pause(0.3)
        check("cancelled: no review", app.store.reviews.isEmpty)
    }
}
#endif
