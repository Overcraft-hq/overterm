import Foundation

/// ⌘K's Setting and Theme rows (SET-N1): every setting with where it is and
/// its value now, every theme of Settings ▸ Themes. A plain on/off setting
/// is turned on or off in place — Return; ⌥Return opens its row — but
/// never a security one: held when edited outside (`heldWhenEditedOutside`)
/// or one that asks, guards or lets something reach further (`guarded`).
/// Those, and every other kind, only open their row in Settings.
@MainActor
package enum PaletteSettings {
    /// The toggles that aren't held yet still keep something safe: an
    /// agent's reach, a question before a destructive or dangerous step,
    /// what leaves the Mac. Turned only on their row, where the help says
    /// what they do. Any `agent…` setting is one too (`isGuarded`).
    package nonisolated static let guarded: Set<String> = [
        "terminal.pasteProtection", "terminal.secureKeyboardEntry", "browser.downloadsAsk", "browser.extensions", "notes.remoteImages",
        "notes.keepChanges", "api.verifyTLS", "database.confirmDestructive", "database.countBeforeWrite", "docker.checkPorts", "activity.everyone",
        "agents.gitAccess", "agents.sandboxLoopback", "agents.checkpoints", "general.usageBudgetStop", "terraform.enabled",
    ]

    /// Whether `spec` is a security setting: held, listed, or an agent's.
    package nonisolated static func isGuarded(_ spec: SettingSpec) -> Bool {
        if spec.heldWhenEditedOutside || guarded.contains(spec.key) { return true }
        let name = spec.key.split(separator: ".").last.map(String.init) ?? spec.key
        return name.lowercased().hasPrefix("agent") || name.lowercased().contains("production")
    }

    /// Whether ⌘K may turn it on or off: a toggle, not a security setting,
    /// what it `requires` in effect (else Settings greys it, and says why),
    /// its value now a plain true or false (unset Ghostty ones: the user's
    /// Ghostty config decides, which only the row can show).
    package static func togglesInPlace(_ spec: SettingSpec, settings: Settings = .shared) -> Bool {
        guard case .toggle = spec.kind, !isGuarded(spec) else { return false }
        if let requires = spec.requires, !settings.isInEffect(requires) { return false }
        return settings.value(spec.key)?.bool != nil
    }

    /// Turns it to the other value, through the store — settings.json edited
    /// in place. False, and nothing written, for one `togglesInPlace` refuses.
    @discardableResult
    package static func toggle(_ key: String, settings: Settings = .shared) -> Bool {
        guard let spec = SettingsSchema.byKey[key], togglesInPlace(spec, settings: settings), let on = settings.value(key)?.bool else { return false }
        return settings.set(key, .bool(!on))
    }

    /// Every setting a row. `open`: Settings at its row. A toggle ⌘K may
    /// turn says so, and Return turns it; ⌥Return opens its row.
    package static func items(settings: Settings = .shared, open: @escaping @MainActor (SettingSpec) -> Void) -> [PaletteItem] {
        SettingsSchema.all.map { spec in
            let toggles = togglesInPlace(spec, settings: settings)
            var item = PaletteItem(
                id: "setting.\(spec.key)", group: .setting, title: spec.title,
                subtitle: "\(spec.section.title) ▸ \(spec.group) — \(PaletteCommands.describe(settings.value(spec.key)))",
                symbol: toggles ? "switch.2" : "gearshape"
            ) { run, _ in
                if run, toggles, toggle(spec.key, settings: settings) { return }
                open(spec)
            }
            item.keywords = [spec.key, spec.ghostty].compactMap { $0 }.joined(separator: " ")
            if toggles {
                item.verb = settings.bool(spec.key) ? "turn it off" : "turn it on"
                item.alternate = "open it in Settings"
            }
            return item
        }
    }

    /// Every theme the catalogue has read, the one in use said. `apply`:
    /// as the gallery's pick; `open`: Settings ▸ Themes at it (⌥Return).
    /// Built from what is in memory, never from disk.
    package static func themeItems(
        _ entries: [ThemeCatalog.Entry], current: String, apply: @escaping @MainActor (String) -> Void, open: @escaping @MainActor (String) -> Void
    ) -> [PaletteItem] {
        entries.map { entry in
            let name = entry.theme.name
            let kind = entry.theme.isDark ? "Dark" : "Light"
            let said = [kind, entry.source == .user ? entry.source.title : nil, name == current ? "in use" : nil].compactMap { $0 }
            var item = PaletteItem(
                id: "theme.\(name)", group: .theme, title: name, subtitle: "Theme — " + said.joined(separator: ", "), symbol: "paintpalette"
            ) { run, _ in run ? apply(name) : open(name) }
            item.alternate = "show it in Settings ▸ Themes"
            return item
        }
    }
}
