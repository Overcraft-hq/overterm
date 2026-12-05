#if E2E
import AppKit

/// ⌘W, pressed — through the window as a key, not a call — closes the tab
/// it is on, in an island as out of one.
extension E2ERunner {
    package func closeKeysScenario() async {
        func commandW() -> NSEvent {
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [.command], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: "w", charactersIgnoringModifiers: "w", isARepeat: false,
                keyCode: 13)!
        }
        guard let loose = app.store.selected else { return check("a tab", false) }
        loose.customTitle = "loose"
        var inIsland: [Tab] = []
        for name in ["a", "b"] {
            app.newTab(nil)
            guard let tab = app.store.selected else { return check("tab \(name)", false) }
            tab.customTitle = name
            inIsland.append(tab)
        }
        guard app.store.addToNewGroup(inIsland, name: "work") != nil else { return check("an island", false) }
        for (label, tab) in [("a loose tab", loose), ("a tab in an island", inIsland[1])] {
            app.store.select(tab)
            await pause(0.3)
            window.makeFirstResponder(tab.terminal)
            let responder = window.firstResponder.map { String(describing: type(of: $0)) } ?? "nil"
            // As AppKit routes a ⌘-key: the window's views first, then the
            // menu. (NSApp.sendEvent has no key window to give it to while
            // an isolated run isn't the app in front.)
            let event = commandW()
            var by = "nobody"
            if window.performKeyEquivalent(with: event) {
                by = "a view"
            } else if NSApp.mainMenu?.performKeyEquivalent(with: event) == true {
                by = "the menu"
            }
            let asked = await eventually(3) { self.window.attachedSheet != nil }
            check("⌘W on \(label) asks to close it", asked, "taken by \(by), first responder \(responder), selected \(app.store.selected?.title ?? "nil")")
            if let sheet = window.attachedSheet {
                window.endSheet(sheet, returnCode: .alertSecondButtonReturn)
                _ = await eventually(2) { self.window.attachedSheet == nil }
            }
        }
        await ghosttyDefaultKeyChecks()
    }

    /// TERM-U9: Ghostty's defaults with no counterpart in Overterm say so in
    /// the pane's header instead of swallowing the key; ⌘N is New Window.
    private func ghosttyDefaultKeyChecks() async {
        guard let tab = app.store.selected else { return check("a tab for ⌘N", false) }
        let pane = tab.terminal
        window.makeFirstResponder(pane)
        let blocks = app.blocks(of: pane)
        let commandN = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [.command], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "n", charactersIgnoringModifiers: "n", isARepeat: false,
            keyCode: 45)!
        let tabs = app.store.tabs.count
        let windows = WindowList.controllers.count
        let taken = window.performKeyEquivalent(with: commandN) || NSApp.mainMenu?.performKeyEquivalent(with: commandN) == true
        // TERM-G3: Ghostty's new_window is File ▸ New Window.
        let opened = await eventually(3) { WindowList.controllers.count == windows + 1 }
        check(
            "⌘N in a pane opens a second window, with a tab of its own", taken && opened && WindowList.controllers.last?.store.tabs.count == 1,
            "taken \(taken), \(WindowList.controllers.count) windows")
        check("and no tab here", app.store.tabs.count == tabs)
        if opened, let second = WindowList.controllers.last, second !== app {
            second.window?.close()
            check("closed, it leaves the list", await eventually(3) { WindowList.controllers.count == windows })
        }
        window.makeFirstResponder(pane)

        pane.perform(binding: "inspector:toggle")
        check(
            "Ghostty's inspector says it isn't part of Overterm",
            await eventually(3) { blocks.notice?.text == GhosttyDefaultKeys.unavailable("inspector") }, blocks.notice?.text ?? "nothing said")

        pane.perform(binding: "reload_config")
        check(
            "⇧⌘,'s reload says it was done",
            await eventually(3) { blocks.notice == PaneBlocks.Notice(text: GhosttyDefaultKeys.reloaded, done: true) },
            blocks.notice?.text ?? "nothing said")
    }
}
#endif
