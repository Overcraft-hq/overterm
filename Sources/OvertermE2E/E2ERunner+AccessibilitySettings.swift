#if E2E
import AppKit

/// Settings ▸ Accessibility (A11Y-N1): the section on the page (the
/// `settings` scenario), and what each setting does to the window (the
/// `appearance` scenario).
extension E2ERunner {
    /// The page: found by its words, drawn with its four rows, every one
    /// following macOS untouched.
    package func accessibilitySettingsChecks() async {
        app.settingsPage.search = "reduce motion"
        check("search finds Accessibility by what it holds", app.settingsPage.sections == [.accessibility], "\(app.settingsPage.sections)")
        app.settingsPage.search = "voiceover"
        check("and by VoiceOver", app.settingsPage.sections.contains(.accessibility), "\(app.settingsPage.sections)")
        app.settingsPage.search = ""
        app.settingsPage.show(.accessibility)
        // The page's rows are SwiftUI's, which an unfocused window doesn't
        // expose to accessibility: the page's section and its rows' specs.
        let titles = ["Motion", "Interface contrast", "Status shapes", "Announce agents"]
        check(
            "Accessibility is listed after Themes",
            app.settingsPage.sections.firstIndex(of: .accessibility) == app.settingsPage.sections.firstIndex(of: .themes).map { $0 + 1 },
            "\(app.settingsPage.sections)")
        check(
            "and its page shows its four settings",
            await eventually(4) { self.app.settingsPage.section == .accessibility && self.app.settingsView?.isHidden == false }
                && SettingsSchema.specs(in: .accessibility).map(\.title) == titles,
            SettingsSchema.specs(in: .accessibility).map(\.title).joined(separator: ", "))
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png.replacingOccurrences(of: ".png", with: "-accessibility.png"))
        }
        let settings = Settings.shared
        check(
            "untouched, each follows macOS",
            settings.value("accessibility.motion") == .string("system") && settings.value("accessibility.contrast") == .string("system")
                && settings.value("accessibility.statusShapes") == .string("system") && settings.value("accessibility.announceAgents") == .bool(true))
        check(
            "and nothing is overridden",
            Motion.shared.preference == nil && IncreaseContrast.shared.preference == nil && !StatusShapes.shared.always
                && Announcer.shared.announcesMarks)
    }

    /// Each setting set, its effect on the window; each reset, gone again.
    package func accessibilityEffectChecks() async {
        let settings = Settings.shared
        guard let theme = app.theme else { return check("the window's theme", false) }

        // Interface contrast: the chrome drawn again, labels to 7:1.
        let border = theme.borderNS.alphaComponent
        settings.set("accessibility.contrast", .string("high"))
        check("High contrast: the chrome is drawn again", await eventually(3) { theme.highContrast }, "\(theme.highContrast)")
        func rgb(_ color: NSColor) -> (ChromeContrast.RGB, Double) {
            let c = color.usingColorSpace(.sRGB) ?? color
            return (ChromeContrast.RGB(Double(c.redComponent), Double(c.greenComponent), Double(c.blueComponent)), Double(c.alphaComponent))
        }
        let grounds = [theme.winNS, theme.cardNS].map { rgb($0).0 }
        let (text2, alpha) = rgb(theme.text2NS)
        let worst = grounds.map { ChromeContrast.ratio(text2.over($0, alpha: alpha), $0) }.min() ?? 0
        check(
            "its labels read at 7:1", worst >= min(ChromeContrast.highSecondary, ChromeContrast.reachable(on: grounds)) - 0.01,
            String(format: "%.2f", worst))
        check("its hairlines heavier", theme.borderNS.alphaComponent > border, "\(border) → \(theme.borderNS.alphaComponent)")
        settings.set("accessibility.contrast", .string("standard"))
        check("Standard: as before", await eventually(3) { !theme.highContrast && abs(theme.borderNS.alphaComponent - border) < 0.001 })

        // Motion: reduced here whatever macOS says, then full.
        settings.set("accessibility.motion", .string("reduced"))
        check("Reduced motion: the app's animations go", await eventually(2) { Motion.shared.reduced && !Motion.shared.animates() })
        settings.set("accessibility.motion", .string("full"))
        check("Full: they come back", await eventually(2) { !Motion.shared.reduced })

        // Status shapes: always.
        settings.set("accessibility.statusShapes", .string("always"))
        check("Status shapes always: the dots take shapes", await eventually(2) { StatusShapes.shared.differentiate })

        // Announce agents: off, a tab that needs you isn't said.
        guard let tab = app.store.selected else { return check("a tab", false) }
        Announcer.shared.reset()
        settings.set("accessibility.announceAgents", .bool(false))
        _ = await eventually(2) { !Announcer.shared.announcesMarks }
        app.notifyUnlessHeld(tab, mark: .waiting)
        check("agents not announced: nothing said", Announcer.shared.recorded.isEmpty, Announcer.shared.recorded.map(\.text).joined(separator: " / "))
        settings.set("accessibility.announceAgents", nil)
        _ = await eventually(2) { Announcer.shared.announcesMarks }
        app.notifyUnlessHeld(tab, mark: .waiting)
        check(
            "on again: said", Announcer.shared.recorded.contains { $0.text.hasSuffix("needs you") },
            Announcer.shared.recorded.map(\.text).joined(separator: " / "))

        for key in AccessibilityOptions.keys { settings.set(key, nil) }
        check(
            "reset, each follows macOS again",
            await eventually(2) { Motion.shared.preference == nil && IncreaseContrast.shared.preference == nil && !StatusShapes.shared.always })
        Announcer.shared.reset()
    }
}
#endif
