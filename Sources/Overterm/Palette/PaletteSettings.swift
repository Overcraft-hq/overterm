import Foundation

/// ⌘K's Setting and Theme rows (SET-N1): every setting with where it is and
/// its value now, every theme of Settings ▸ Themes. A plain on/off setting
/// is turned on or off in place — Return; ⌥Return opens its row —, one with
/// a few values lists them in the palette, the one in use marked — but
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
        "agents.gitAccess", "agents.sandboxLoopback", "general.confirmClose", "terminal.clipboardRead", "browser.isolation", "docker.domainsScheme", "agents.checkpoints", "general.usageBudgetStop",
        "terraform.enabled",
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

    /// The values ⌘K may list for it: a choice, by the same rules — one that
    /// isn't a security setting, in effect, its value now one of them.
    package static func choosesInPlace(_ spec: SettingSpec, settings: Settings = .shared) -> [SettingOption]? {
        guard case .choice(let options) = spec.kind, !isGuarded(spec) else { return nil }
        if let requires = spec.requires, !settings.isInEffect(requires) { return nil }
        guard let now = settings.value(spec.key)?.string, options.contains(where: { $0.value == now }) else { return nil }
        return options
    }

    /// Its values as rows: Return writes one through the store.
    package static func choiceItems(_ spec: SettingSpec, settings: Settings = .shared) -> [PaletteItem] {
        guard let options = choosesInPlace(spec, settings: settings) else { return [] }
        let now = settings.string(spec.key)
        return options.map { option in
            var item = PaletteItem(
                id: choiceID(spec, option.value), group: .setting, title: option.label, subtitle: option.value == now ? "in use" : nil,
                symbol: option.value == now ? "checkmark.circle.fill" : "circle"
            ) { _, _ in
                // Asked again: the file may have changed while the values showed.
                guard choosesInPlace(spec, settings: settings) != nil, settings.string(spec.key) != option.value else { return }
                settings.set(spec.key, .string(option.value))
            }
            item.verb = option.value == now ? "keep it" : "use it"
            return item
        }
    }

    package static func choiceID(_ spec: SettingSpec, _ value: String) -> String { "setting.\(spec.key)=\(value)" }

    /// What a row says a setting is now: a choice by its label, as Settings does.
    package static func now(_ spec: SettingSpec, settings: Settings) -> String {
        let value = settings.value(spec.key)
        if case .choice(let options) = spec.kind, let label = options.first(where: { $0.value == value?.string })?.label { return label }
        return PaletteCommands.describe(value)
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
            let chooses = choosesInPlace(spec, settings: settings) != nil
            var item = PaletteItem(
                id: "setting.\(spec.key)", group: .setting, title: spec.title,
                subtitle: "\(spec.section.title) ▸ \(spec.group) — \(now(spec, settings: settings))",
                symbol: toggles ? "switch.2" : chooses ? "checklist" : "gearshape"
            ) { run, _ in
                if run, toggles, toggle(spec.key, settings: settings) { return }
                open(spec)
            }
            item.keywords = [spec.key, spec.ghostty].compactMap { $0 }.joined(separator: " ")
            if toggles {
                item.verb = settings.bool(spec.key) ? "turn it off" : "turn it on"
                item.alternate = "open it in Settings"
            } else if chooses {
                item.verb = "choose its value"
                item.alternate = "open it in Settings"
                item.choices = { choiceItems(spec, settings: settings) }
                item.chosen = { choiceID(spec, settings.string(spec.key)) }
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
