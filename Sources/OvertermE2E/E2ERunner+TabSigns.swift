#if E2E
import AppKit

/// What a tab says of itself — in the strip, the Tabs panel and Tab Peek:
/// the question it waits on in place of its title.
extension E2ERunner {
    /// The window as a picture, where pictures are asked for: what a
    /// person looks at after a run.
    func tabPicture(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty else { return }
        try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        app.captureWindow(to: (folder as NSString).appendingPathComponent("tabs-\(name).png"))
    }

    /// The same in the light theme, then back.
    func tabPictureLight(_ name: String) async {
        Settings.shared.set("appearance.theme", .string("Catppuccin Latte"))
        await eventually(3) { self.app.theme?.isDark == false }
        await pause(0.6)
        tabPicture(name + "-light")
        Settings.shared.set("appearance.theme", nil)
        await eventually(3) { self.app.theme?.isDark == true }
        await pause(0.4)
    }

    func tabSignsScenario() async {
        await settledPrompt()
        guard let first = app.store.selected else { return check("a tab", false) }
        app.newTab(nil)
        await settledPrompt()
        guard let second = app.store.selected, second !== first else { return check("a second tab", false) }
        first.customTitle = "payments"
        second.customTitle = "website"
        await questionChecks(waiting: first)
        await progressChecks(first, beside: second)
        await muteChecks(first, beside: second)
        await historyChecks(first, second)
        await soundChecks(first, beside: second)
        await tileChecks(first, beside: second)
    }

    /// OSC 9;4's number, from the pty to the bar.
    private func progressChecks(_ tab: Tab, beside other: Tab) async {
        app.store.select(other)
        await settledPrompt()
        emit("9;4;1;40", from: tab)
        check("a program's percentage reaches its tab", await eventually { tab.activity.percent == 40 && tab.activity.isWorking }, "\(String(describing: tab.activity.percent))")
        await pause(0.4)
        tabPicture("progress")
        emit("9;4;3;0", from: tab)
        check("without a number the bar sweeps", await eventually { tab.activity.isWorking && tab.activity.percent == nil })
        emit("9;4;1;80", from: tab)
        check("and fills again with one", await eventually { tab.activity.percent == 80 })
        emit("9;4;0;0", from: tab)
        check("gone when it ends", await eventually { !tab.activity.isWorking && tab.activity.percent == nil })
        tab.activity.seen()
    }

    /// Mute Tab: marked and counted by the chip, told nowhere. Mark as
    /// Unread: the mark back, silently, until the next visit.
    private func muteChecks(_ tab: Tab, beside other: Tab) async {
        func press(_ title: String) {
            app.menu(for: tab).items.first { $0.title == title }.map { _ = ($0.target as? NSObject)?.perform($0.action, with: $0) }
        }
        app.store.select(other)
        press("Mute Tab")
        check("the tab's menu mutes it", tab.isMuted)
        let told = AttentionNotifier.suppressed
        let said = Announcer.shared.recorded.count
        let dock = TerminalWindowController.attentionCount
        tab.activity.handle(.bell, visible: false)
        app.notifyUnlessHeld(tab)
        check("muted: no notification, no announcement", AttentionNotifier.suppressed == told && Announcer.shared.recorded.count == said)
        check("nor a Dock count", TerminalWindowController.attentionCount == dock, "\(TerminalWindowController.attentionCount)")
        check("its mark stays", tab.activity.mark == .waiting)
        check("VoiceOver says it is muted", await eventually(3) { self.stripElement(for: tab)?.accessibilityLabel()?.contains("muted") == true })
        check("the session keeps it", await eventually(5) { SessionState.load()?.tabs.contains { $0.isMuted == true } == true })
        await pause(0.3)
        tabPicture("muted")
        check("the chip still counts it, by its mark now", await shownPhrase("1 waiting"))
        press("Unmute Tab")
        check("and unmutes it", !tab.isMuted)
        check("counted again", TerminalWindowController.attentionCount == dock + 1, "\(TerminalWindowController.attentionCount)")
        tab.activity.seen()
        press("Mark as Unread")
        check("Mark as Unread brings the mark back", tab.activity.mark == .waiting && AttentionNotifier.suppressed == told)
        tab.activity.seen()

        // The menu bar's command, on the selected tab: marked while it is
        // the one you are in, cleared when you come back to it.
        app.store.select(tab)
        await pause(0.3)
        app.markTabUnread(nil)
        await pause(0.5)
        check("the tab you are in can be marked for later", tab.activity.mark != .none)
        check(
            "the File menu carries both",
            ["tabs.mute", "tabs.markUnread"].allSatisfy { id in
                NSApp.mainMenu?.items.contains { $0.submenu?.items.contains { $0.identifier?.rawValue == id } == true } == true
            })
        tab.activity.seen()
        app.store.select(other)
        await pause(0.3)
    }

    /// Back after a jump to the tab that needs you, Forward again, across
    /// panes too, a closed tab skipped.
    private func historyChecks(_ first: Tab, _ second: Tab) async {
        func press(_ id: String) {
            guard let item = NSApp.mainMenu?.items.lazy.flatMap({ $0.submenu?.items ?? [] }).first(where: { $0.identifier?.rawValue == id }) else { return }
            _ = app.perform(item.action, with: item)
        }
        func at(_ tab: Tab, _ pane: TerminalView? = nil) async -> Bool {
            await eventually(3) { self.app.store.selectedID == tab.id && self.window.firstResponder === (pane ?? tab.terminal) }
        }
        app.store.select(first)
        _ = await at(first)
        app.splitRight(nil)
        guard let left = first.terminals.first, let right = first.terminals.last, left !== right else { return check("two panes", false) }
        _ = await at(first, right)
        window.makeFirstResponder(left)
        await pause(0.3)
        second.activity.handle(.bell, visible: false)
        app.showNextAttention(nil)
        check("the jump goes to the tab that needs you", await at(second))
        press("tabs.back")
        check("Back returns to the tab and pane you were in", await at(first, left))
        press("tabs.back")
        check("then to the other pane", await at(first, right))
        press("tabs.forward")
        press("tabs.forward")
        check("Forward goes on again", await at(second))
        app.newTab(nil)
        await settledPrompt()
        guard let third = app.store.selected, third !== second else { return check("a third tab", false) }
        app.store.select(first)
        _ = await at(first)
        // Its shell exits while you are elsewhere: closed with no question.
        third.terminal.insertText("exit")
        third.terminal.pressReturn()
        check("the third tab closes", await eventually(5) { !self.app.store.tabs.contains { $0 === third } })
        press("tabs.back")
        check("a closed tab is skipped", await at(second))
        app.openSettings()
        await eventually(3) { self.app.store.pageShowing }
        press("tabs.back")
        check("from a page, Back is the tab it covers", await eventually(3) { !self.app.store.pageShowing } && app.store.selectedID == second.id)
    }

    /// A sound per kind of event, the old switch still over all of them.
    private func soundChecks(_ tab: Tab, beside other: Tab) async {
        let settings = Settings.shared
        app.store.select(other)
        settings.set("notifications.soundWaiting", .string("Glass"))
        settings.set("notifications.soundFinished", .string("none"))
        defer { ["notifications.soundWaiting", "notifications.soundFinished", "notifications.sound"].forEach { settings.set($0, nil) } }
        AttentionNotifier.appIsActive = { false }
        defer { AttentionNotifier.appIsActive = { NSApp.isActive } }
        tab.activity.seen()
        if tab.activity.handle(.bell, visible: false) { app.notifyUnlessHeld(tab) }
        check("a waiting tab's notification has its own sound", AttentionNotifier.lastSound == .named("Glass"), "\(String(describing: AttentionNotifier.lastSound))")
        tab.activity.seen()
        if tab.activity.handle(.commandFinished(exitCode: 0, seconds: 60), visible: false) { app.notifyUnlessHeld(tab) }
        check("a finished one's is silent, as picked", AttentionNotifier.lastSound == .silent)
        settings.set("notifications.sound", .bool(false))
        tab.activity.seen()
        if tab.activity.handle(.bell, visible: false) { app.notifyUnlessHeld(tab) }
        check("with sounds off, none", AttentionNotifier.lastSound == .silent)
        tab.activity.seen()
    }

    /// The icon is the program's, two of them for a split with different
    /// ones, and the shell's again at the prompt.
    private func tileChecks(_ tab: Tab, beside other: Tab) async {
        guard tab.terminals.count == 2, let left = tab.terminals.first, let right = tab.terminals.last else { return check("two panes", false) }
        app.store.select(tab)
        await pause(0.3)
        func names() -> [String] { tab.tiles.map(\.name) }
        check("at the prompt, a shell's", names() == ["Shell"], "\(names())")
        left.insertText("tail -f /dev/null")
        left.pressReturn()
        check("a pager's glyph while it runs", await eventually(6) { names() == ["Pager"] }, "\(names())")
        // macOS's top knows no xterm-ghostty.
        right.insertText("TERM=xterm-256color top")
        right.pressReturn()
        check("two tiles for two programs", await eventually(6) { Set(names()) == ["Pager", "Monitor"] }, "\(names())")
        await pause(0.4)
        tabPicture("tiles")
        await tabPictureLight("tiles")
        app.store.select(other)
        await pause(0.3)
        await hoverChecks(tab)
        left.pressControlC()
        check("one again when one ends", await eventually(6) { names() == ["Monitor"] }, "\(names())")
        right.pressControlC()
        check("and the shell's again", await eventually(6) { names() == ["Shell"] }, "\(names())")
    }

    /// Resting on a tab shows its card, which takes nothing: not the
    /// keyboard, not a press. The pointer is told to the tab's view, never moved.
    private func hoverChecks(_ tab: Tab) async {
        guard let view = stripElement(for: tab) else { return check("the tab's view", false) }
        let panel = TabHoverPanel.shared
        let typing = window.firstResponder
        let key = NSApp.keyWindow
        view.onHover?(view, true)
        check("no card at once", panel.shown == nil)
        view.onHover?(view, false)
        await pause(TabHoverPanel.rest + 0.2)
        check("a pointer passing over shows none", panel.shown == nil)
        await pause(0.2)
        view.onHover?(view, true)
        check("resting on a tab shows its card", await eventually(3) { panel.shown == tab.id && panel.window?.isVisible == true })
        let names = panel.card?.panes.map(\.name) ?? []
        check("each pane's program is on it", names == ["Pager", "Monitor"], "\(names)")
        check("running, and since when", panel.card?.panes.allSatisfy { $0.state.hasPrefix("Running · ") } == true, "\(panel.card?.panes.map(\.state) ?? [])")
        check("it says each pane's folder", panel.card?.panes.allSatisfy { $0.folder != nil } == true)
        check("the keyboard stays where it was", window.firstResponder === typing && NSApp.keyWindow === key && panel.window?.canBecomeKey == false)
        check("the pointer goes through it", panel.window?.ignoresMouseEvents == true)
        check("no plain tooltip beside it", view.toolTip == nil && view.accessibilityHelp()?.contains("payments") == true)
        if let shown = panel.window, let strip = view.window {
            let below = strip.convertToScreen(view.convert(view.bounds, to: nil)).minY
            check("it is under the tab", shown.frame.maxY <= below, "\(shown.frame) \(below)")
        }
        tabCard("card")
        tab.activity.handle(.notification(title: "Claude Code", body: "Allow the deploy?"), visible: false)
        check("a question coming in is on it", await eventually(3) { panel.card?.question == "Allow the deploy?" })
        await pause(0.2)
        tabCard("card-question")
        Settings.shared.set("appearance.theme", .string("Catppuccin Latte"))
        await eventually(3) { self.app.theme?.isDark == false }
        await pause(0.5)
        tabCard("card-question-light")
        Settings.shared.set("appearance.theme", nil)
        await eventually(3) { self.app.theme?.isDark == true }
        tab.activity.seen()
        view.onHover?(view, false)
        check("gone as the pointer leaves", panel.shown == nil && panel.window == nil)
    }

    /// The card's own picture.
    private func tabCard(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty, let window = TabHoverPanel.shared.window else { return }
        app.captureWindow(to: (folder as NSString).appendingPathComponent("tabs-\(name).png"), window: window)
    }

    /// The waiting tab says what it asks, until answered.
    private func questionChecks(waiting tab: Tab) async {
        let settings = Settings.shared
        check("before it asks, its title", await shownPhrase("payments"))
        tab.activity.handle(.notification(title: "Claude Code", body: "Allow the deploy?"), visible: false)
        check("a waiting tab shows its question", await shownPhrase("Allow the deploy?"))
        check("the title stays in the tooltip", TabItemView.tooltip(tab).contains("payments"), TabItemView.tooltip(tab))
        tabPicture("question")
        await tabPictureLight("question")

        // Tab Peek and the Tabs panel say the same.
        app.toggleTabPeek(nil)
        check("Tab Peek's card says it too", app.peek.model.entries[tab.id]?.question == "Allow the deploy?")
        await pause(0.6)
        tabPicture("question-peek")
        app.toggleTabPeek(nil)
        await eventually(3) { !self.app.peek.isOpen }
        settings.set("general.verticalTabs", .bool(true))
        await eventually(3) { SidebarPanel.shown.contains(.tabs) }
        app.showTabList(nil)
        await pause(0.8)
        tabPicture("question-panel")
        settings.set("general.verticalTabs", nil)

        // A rename in progress is left alone.
        app.store.select(tab)
        await pause(0.3)
        tab.activity.terraformAsked("Allow the deploy?", visible: true)
        app.menu(for: tab).items.first { $0.title == "Rename Tab…" }.map { _ = ($0.target as? NSObject)?.perform($0.action, with: $0) }
        let editing = await eventually(3) { self.window.firstResponder is NSTextView && self.app.store.renamingID == tab.id }
        check("a waiting tab can be renamed", editing)
        tab.activity.terraformAsked("Allow the other deploy?", visible: true)
        await pause(0.5)
        check("a new question leaves the rename alone", app.store.renamingID == tab.id && window.firstResponder is NSTextView)
        (window.firstResponder as? NSTextView)?.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        check("renamed, it asks again", await eventually(3) { self.app.store.renamingID == nil } && tab.shownQuestion == "Allow the other deploy?")

        app.togglePresentation(nil)
        check("presenting, no question is shown", tab.shownQuestion == nil)
        app.togglePresentation(nil)
        check("and it is back after", tab.shownQuestion != nil)
        settings.set("appearance.tabQuestion", .bool(false))
        check("switched off, the title stays", await eventually(3) { tab.shownQuestion == nil })
        settings.set("appearance.tabQuestion", nil)
        check("on again, the question is back", await eventually(3) { tab.shownQuestion != nil })
        tab.activity.terraformAnswered()
        check("answered, the title is back", tab.shownQuestion == nil && tab.title == "payments", tab.title)
    }
}
#endif
