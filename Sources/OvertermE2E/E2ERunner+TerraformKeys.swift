#if E2E
import AppKit
import Foundation

/// TF-U1: the roots panel by keyboard — the keys reach the sidebar's
/// key view as a press does (handed to the first responder, nothing
/// posted), each runs its card's verb, and ⌘K has every root's verbs.
extension E2ERunner {
    func terraformPanelKeyChecks(_ panel: TerraformPanelModel) async {
        func press(_ code: UInt16, _ characters: String) {
            guard
                let event = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: characters == "T" || characters == "?" ? [.shift] : [], timestamp: 0,
                    windowNumber: app.window?.windowNumber ?? 0, context: nil, characters: characters, charactersIgnoringModifiers: characters,
                    isARepeat: false, keyCode: code)
            else { return }
            (app.window?.firstResponder as? NSView)?.keyDown(with: event)
        }
        let paths = panel.roots.map(\.path)
        guard paths.count >= 2 else { return check("two roots to walk", false, "\(paths)") }
        panel.keyPath = nil
        panel.selectedPath = nil
        check("the sidebar takes the keyboard", app.focusColumn(.sidebar) && app.focusedColumn == .sidebar)
        press(38, "j")
        check("j stands on the first root", panel.keyPath == paths[0], panel.keyPath ?? "none")
        press(125, "")
        check("↓ the next", panel.keyPath == paths[1], panel.keyPath ?? "none")
        press(40, "k")
        check("k back", panel.keyPath == paths[0], panel.keyPath ?? "none")
        press(36, "\r")
        check("↩ opens its card", panel.selectedPath == paths[0], panel.selectedPath ?? "none")
        press(36, "\r")
        check("↩ again closes it", panel.selectedPath == nil)

        // t: Terminal in this root, for the root the keyboard is on.
        let before = app.store.tabs.map(ObjectIdentifier.init)
        press(17, "t")
        let opened = app.store.tabs.first { !before.contains(ObjectIdentifier($0)) }
        check("t opens a terminal in that root", opened?.kind == .terraform && opened?.terminal.terraformRoot == paths[0], opened?.terminal.terraformRoot ?? "none")
        if let opened { app.closeTabsWithoutAsking([opened]) }

        // ?: the panel's keys, ⇧T and s and d among them.
        check("the sidebar has the keyboard again", app.focusColumn(.sidebar))
        // SwiftUI's text is read as VoiceOver reads it, the accessibility tree turned on.
        Self.accessibilityTree(true)
        press(44, "?")
        var said = ""
        let listed = await eventually(5) {
            said = self.app.window?.attachedSheet?.contentView.map { Self.accessibilityElementTexts($0).joined(separator: " ") } ?? ""
            return ["Test", "⇧T", "Check Drift", "State and Outputs"].allSatisfy(said.contains)
        }
        Self.accessibilityTree(false)
        check("? lists the panel's keys", listed, String(said.prefix(300)))
        let sheet = app.window?.attachedSheet
        if let sheet { app.window?.endSheet(sheet) }
        check("…and goes", await eventually(3) { self.app.window?.attachedSheet == nil })

        // a: nothing failed here — a beep, nothing asked.
        check("a with no failed run asks no agent", app.terraformRunToAskAbout(panel.roots[0]) == nil)

        // ⌘K: each root's verbs.
        let titles = app.terraformPlanPaletteItems().map(\.title)
        check(
            "⌘K has State, Check Drift, Test and Validate for each root",
            paths.allSatisfy { path in
                let name = panel.roots.first { $0.path == path }?.name ?? path
                return ["State of \(name)", "Check Drift of \(name)", "Test \(name)", "Validate \(name)", "Plan \(name)"].allSatisfy(titles.contains)
            }, "\(titles)")
        app.focusSelectedTerminal()
    }
}
#endif
