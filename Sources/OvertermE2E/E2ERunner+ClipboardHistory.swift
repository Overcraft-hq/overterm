#if E2E
import AppKit
import Carbon.HIToolbox

/// The clipboard history in the real app (Settings ▸ Clipboard): off by
/// default, its key a recorder's (never the person's), the run's own
/// clipboard watched — never the person's —, Overterm's own secrets never
/// kept, a pick pasted through a pane's own paste or recorded where it
/// would have posted the paste key (never posted: CLAUDE.md's first rule).
extension E2ERunner {
    package func clipboardHistoryScenario() async {
        let history = ClipboardHistory.shared
        guard let board = history.pasteboard(), board != .general else { return check("an isolated run's history watches its own clipboard", false) }
        guard let keys = history.hotKeys as? RecordedHotKey else { return check("an isolated run's key is a recorder, never the system's", false) }
        check("off by default: nothing watched, no key taken", !history.active && keys.registrations.isEmpty && history.hotKeyState == .off)
        check("and no file made", !FileManager.default.fileExists(atPath: history.storeURL.path))

        Settings.shared.set("clipboard.history", .bool(true))
        check("on: watched, its key taken", await eventually(5) { history.active && keys.registered == KeyCombo("alt+space") }, "\(keys.registrations)")
        check("its file is made", await eventually(5) { FileManager.default.fileExists(atPath: history.storeURL.path) })
        let mode = (try? FileManager.default.attributesOfItem(atPath: history.storeURL.path))?[.posixPermissions] as? NSNumber
        check("0600: no other user reads it", (mode?.intValue ?? 0) & 0o777 == 0o600, String(mode?.intValue ?? 0, radix: 8))

        board.clearContents()
        board.setString("e2e-clipboard-history-1", forType: .string)
        check("a copy is kept", await eventually(5) { history.items.first?.text == "e2e-clipboard-history-1" }, "\(history.items.map(\.text))")

        // Each copy left on the clipboard for a few looks, so each is read.
        PasteboardMarks.writeSecret("e2e-overterm-secret", to: board)
        await pause(ClipboardHistory.pollInterval * 3)
        check("Overterm's own secret isn't kept", !history.items.contains { $0.text.contains("e2e-overterm-secret") }, "\(history.items.map(\.text))")
        board.clearContents()
        board.setString("ghp_" + String(repeating: "a1B2", count: 6), forType: .string)
        check("a token's copy is said not kept", await eventually(5) { history.note == ClipboardCapture.secretNote }, history.note ?? "nothing said")
        check("nor kept", !history.items.contains { $0.text.hasPrefix("ghp_") })

        // With copies that look secret kept: a password manager's is, marked;
        // Overterm's own still never is.
        Settings.shared.set("clipboard.recordSecrets", .bool(true))
        _ = await eventually(5) { history.options.recordSecrets }
        board.clearContents()
        board.setString("e2e-concealed-copy", forType: .string)
        board.setString("", forType: .init(PasteboardMarks.concealed))
        check("a concealed copy is kept, marked", await eventually(5) { history.items.first { $0.text == "e2e-concealed-copy" }?.secret == true })
        PasteboardMarks.writeSecret("e2e-overterm-secret-2", to: board)
        await pause(ClipboardHistory.pollInterval * 3)
        check("Overterm's own secret still isn't", !history.items.contains { $0.text.contains("e2e-overterm-secret") }, "\(history.items.map(\.text))")
        Settings.shared.set("clipboard.recordSecrets", nil)
        check("turning it off offers to delete those kept", await eventually(5) { history.questions.contains { $0.title.contains("password") } })
        for question in history.questions where question.title.contains("password") { history.answer(question, yes: true) }
        check("and deletes them", await eventually(5) { !history.items.contains { $0.secret } })

        await terminalCopyChecks(history)
        await panelChecks(history, keys: keys)

        // Another app holds the key: said once, and in Settings.
        keys.answer = .taken(OSStatus(eventHotKeyExistsErr))
        Settings.shared.set("clipboard.hotkey", .string("ctrl+alt+v"))
        check("a key another app holds is said", await eventually(5) { history.hotKeyState == .taken(OSStatus(eventHotKeyExistsErr)) })
        check("once, as a notice", history.questions.contains { $0.title == ClipboardHistory.takenTitle(KeyCombo("ctrl+alt+v")!) }, "\(history.questions.map(\.title))")
        for question in history.questions { history.answer(question, yes: false) }
        keys.answer = .registered
        Settings.shared.set("clipboard.hotkey", nil)

        // Off again: everything stops, and deleting what was kept is offered.
        Settings.shared.set("clipboard.history", nil)
        check("off: nothing watched, the key given back", await eventually(5) { !history.active && keys.registered == nil })
        check("deleting the history is offered", await eventually(5) { history.questions.contains { $0.title == "Delete the clipboard history?" } })
        if let question = history.questions.first(where: { $0.title == "Delete the clipboard history?" }) { history.answer(question, yes: true) }
        check("and deletes the file", await eventually(5) { !FileManager.default.fileExists(atPath: history.storeURL.path) })
    }

    /// What a pane copies (OSC 52, the terminal's own write): kept from a
    /// plain pane, never from one that printed Terraform's secrets.
    private func terminalCopyChecks(_ history: ClipboardHistory) async {
        app.newTab(in: scratch)
        guard let pane = app.store.selected?.terminal else { return check("a tab to copy from", false) }
        check("its shell is up", await eventually(15) { pane.shellReported })
        func copy(_ text: String) {
            pane.insertText("printf '\\033]52;c;%s\\007' \"$(printf %s \(text) | base64)\"")
            pane.pressReturn()
        }
        copy("e2e-osc52-plain")
        if await eventually(3, { self.window.attachedSheet != nil }) { _ = clickSheetButton("Allow") }
        check("a pane's copy is kept", await eventually(8) { history.items.contains { $0.text == "e2e-osc52-plain" } }, "\(history.items.map(\.text))")

        pane.terraformSensitive = true
        copy("e2e-osc52-terraform")
        if await eventually(3, { self.window.attachedSheet != nil }) { _ = clickSheetButton("Allow") }
        let board = history.pasteboard()
        check("the copy is made", await eventually(8) { board?.string(forType: .string) == "e2e-osc52-terraform" }, board?.string(forType: .string) ?? "")
        check("marked as Overterm's secret", Set((board?.types ?? []).map(\.rawValue)).contains(PasteboardMarks.overtermSecret))
        await pause(1)
        check("and never kept", !history.items.contains { $0.text == "e2e-osc52-terraform" })
        pane.terraformSensitive = false
    }

    /// The panel: opened by the key, a pick pasted through the pane's own
    /// paste, or recorded for another app — copied and said without Accessibility.
    private func panelChecks(_ history: ClipboardHistory, keys: RecordedHotKey) async {
        keys.fire()
        guard let panel = history.panel() else { return check("the panel's controller", false) }
        check("its key opens the panel", await eventually(5) { panel.isShown })
        check("floating over other apps, without activating Overterm", panel.window?.styleMask.contains(.nonactivatingPanel) == true && panel.window?.level == .floating)
        panel.hide()

        guard let pane = app.store.selected?.terminal else { return check("a pane to paste into", false) }
        history.paste(text: "e2e-pasted-from-history", into: .terminal(pane)) {}
        check("a pick pastes through the pane's own paste", await eventually(8) { (pane.visibleText ?? "").contains("e2e-pasted-from-history") })
        pane.pressControlC()

        history.paste(text: "e2e-for-another-app", into: .app(nil)) {}
        check("into another app without Accessibility: copied and said", history.needsAccessibility && history.note == ClipboardHistory.copiedNote)
        check("never posted", history.recordedAppPastes.isEmpty)
        let granted = history.accessibility
        history.accessibility = AccessibilityAccess(isTrusted: { true }, request: {})
        history.paste(text: "e2e-for-another-app", into: .app(nil)) {}
        check("with it: the paste recorded, not posted", history.recordedAppPastes == [""], "\(history.recordedAppPastes)")
        history.accessibility = granted
    }
}
#endif
