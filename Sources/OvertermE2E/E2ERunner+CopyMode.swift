#if E2E
import AppKit
import Carbon.HIToolbox
import GhosttyKit

extension E2ERunner {
    /// Copy mode over a real shell: moving and selecting in the scrollback
    /// with the keyboard, the output going on under it, the copy on the
    /// (isolated) clipboard, and no key through to the shell.
    func copyModeScenario() async {
        app.newTab(in: scratch)
        guard let tab = app.store.selected, let window = app.window, let content = window.contentView else { return check("a tab", false) }
        let pane = tab.terminal
        check("its shell is up", await eventually { pane.shellReported })
        window.makeFirstResponder(pane)
        let long = String(repeating: "wrapped-", count: 40) + "end"
        let ready = out("copy-ready")
        await runAndExpect(
            "clear; for i in {1..300}; do echo \"row $i of many\"; done; echo '\(long)'; printf '\\xe6\\x97\\xa5\\xe6\\x9c\\xac wide word\\n'; echo done > \(ready.path)", file: ready,
            content: "done", "300 rows of output")
        check("Ghostty has said how far it scrolls", await eventually { pane.scrollbar.total > 300 }, "\(pane.scrollbar)")
        guard let clipboard = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) else { return check("a clipboard", false) }
        clipboard.clearContents()

        // On: said over the pane and in its header.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        app.toggleCopyMode(nil)
        guard let mode = pane.copyMode else { return check("copy mode comes on", false) }
        check("its header says so", await eventually(5) { Self.accessibilityPress("pane.copyMode", in: content, press: false) })
        check("and a line over the pane", mode.lines.first?.hasPrefix("Copy Mode") == true, mode.lines.first ?? "none")
        check("the cursor begins on the prompt's row", mode.cursorFrame.minY > 0 && pane.bounds.contains(mode.cursorFrame), "\(mode.cursorFrame) in \(pane.bounds)")

        // Search upwards, then a word and lines.
        func type(_ text: String) { for character in text { key(0, String(character)) } }
        type("?row 42 of")
        check("the needle is typed on that line", mode.lines.first?.hasPrefix("?row 42 of") == true, mode.lines.first ?? "none")
        key(kVK_Return, "\r")
        check("the search finds it in the scrollback", mode.session.cursorLine == "row 42 of many", mode.session.cursorLine ?? "none")
        await picture("copy-mode-search")
        type("w")
        type("veee")
        check("v and e select words", pane.selectionText == "42 of many", pane.selectionText ?? "none")
        check("⌘L has it as the pane's selection", pane.hasSelection)
        type("Vjj")
        check("V takes whole lines", pane.selectionText == "row 42 of many\nrow 43 of many\nrow 44 of many", pane.selectionText ?? "none")

        // The output goes on, and the view stays.
        let later = out("copy-later")
        pane.insertText("for i in {1..60}; do echo \"later $i\"; done; echo more > \(later.path)")
        pane.pressReturn()
        check("a command goes on running under it", await eventually(10) { FileManager.default.fileExists(atPath: later.path) })
        await pause(0.5)
        check("the view is held", mode.session.cursorLine == "row 44 of many" && pane.visibleText?.contains("row 42 of many") == true, mode.session.cursorLine ?? "none")
        await picture("copy-mode-lines")
        Settings.shared.set("appearance.theme", .string("Claude Light"))
        await pause(1)
        await picture("copy-mode-light")
        Settings.shared.set("appearance.theme", nil)
        await pause(0.5)

        type("y")
        check("y copies and leaves", pane.copyMode == nil)
        let copied = clipboard.string(forType: .string)
        check("what was selected is on the clipboard", copied == "row 42 of many\nrow 43 of many\nrow 44 of many", copied ?? "none")
        check("the view is back at the end", await eventually(5) { pane.visibleText?.contains("later 60") == true })
        check("the header's label goes", await eventually(5) { !Self.accessibilityPress("pane.copyMode", in: content, press: false) })

        // A wrapped line is one line; wide characters keep their columns.
        app.toggleCopyMode(nil)
        type("?wrapped")
        key(kVK_Return, "\r")
        // The command's own echo has it too: the output's row is the one the line begins.
        type("Vy")
        let line = clipboard.string(forType: .string) ?? ""
        check("a wrapped line is copied as one", line.contains(long) && !line.contains("\n"), "\(line.count) characters, \(line.filter { $0 == "\n" }.count) breaks")
        app.toggleCopyMode(nil)
        type("?wide word")
        key(kVK_Return, "\r")
        let cell = pane.cellSize.width
        if let mode = pane.copyMode, mode.session.cursorLine?.hasPrefix("日本") == true {
            type("0")
            check("a wide character is two cells", abs(mode.cursorFrame.width - 2 * cell) < 0.5, "\(mode.cursorFrame.width) of \(cell)")
            type("ww")
            check("the word after it is where it is drawn", mode.session.cursor.column == 10, "\(mode.session.cursor)")
        } else {
            check("the wide row is found", false, pane.copyMode?.session.cursorLine ?? "none")
        }

        // Nothing typed there reached the shell; a paste is refused.
        clipboard.clearContents()
        clipboard.setString("PASTED", forType: .string)
        pane.paste(nil)
        if let selectAll = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: "a", charactersIgnoringModifiers: "a", isARepeat: false, keyCode: UInt16(kVK_ANSI_A))
        {
            check("⌘A is refused", pane.performKeyEquivalent(with: selectAll) && pane.copyMode != nil)
            await pause(0.3)
            check("and copies nothing", clipboard.string(forType: .string) == "PASTED", String((clipboard.string(forType: .string) ?? "none").prefix(80)))
        }
        type("ZZxx")
        key(kVK_Escape, "\u{1b}")
        check("Esc leaves", pane.copyMode == nil)
        check("Esc copies nothing", clipboard.string(forType: .string) == "PASTED")
        await pause(0.5)
        let screen = pane.visibleText ?? ""
        check("no key and no paste reached the shell", !screen.contains("PASTED") && !screen.contains("ZZ") && !screen.contains("?row"), String(screen.suffix(200)))
        await runAndExpect("echo open > \(out("copy-after").path)", file: out("copy-after"), content: "open", "the shell takes typing again")

        // Where the pane's copies are secret, so is this one.
        pane.terraformSensitive = true
        app.toggleCopyMode(nil)
        type("Vy")
        check(
            "a sensitive pane's copy is marked as a secret",
            clipboard.types?.contains { $0.rawValue == "org.nspasteboard.ConcealedType" } == true, "\(clipboard.types?.map(\.rawValue) ?? [])")
        app.closeTabsWithoutAsking([tab])
    }

    private func picture(_ name: String) async {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty else { return }
        try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        await pause(0.4)
        app.captureWindow(to: (folder as NSString).appendingPathComponent("\(name).png"))
    }
}
#endif
