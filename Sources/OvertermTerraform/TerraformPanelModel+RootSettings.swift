import Foundation

// MARK: A root's settings, in one place (SET-U9)

/// A root's `terraform.roots` entry, shown and edited in a sheet from its
/// card (`TerraformRootSettingsSheetView`): read from the file's own value
/// (`Settings.fileValue` — what this build can't read is kept), saved
/// through `Settings.set` — settings.json edited in place (`SettingsJSON`),
/// checked by `SettingsSchema` first (`TerraformRootSettingsDraft.applied`).
/// A production root made less strict is asked in red first, its name typed.
extension TerraformPanelModel {
    package static let rootSettingsUnparsed = "settings.json doesn't parse, so nothing was written: fix it in Settings ▸ Terraform first."

    /// The form for `card`, as the settings hold it now.
    package func openRootSettings(_ card: TerraformRootCard, settings: Settings = .shared) {
        let key = TerraformRootSettingsDraft.rootsKey
        rootSettingsDraft = TerraformRootSettingsDraft(card: card, roots: settings.fileValue(key) ?? settings.value(key))
    }

    package func closeRootSettings() {
        rootSettingsDraft = nil
        takeKeyboard()
    }

    /// Save: `terraform.roots` written, or nothing and why. Read again from
    /// the store first, so an edit made meanwhile to another root's entry
    /// isn't lost. The panel reads its roots again when the setting
    /// changes (`terraformPanelSettingsChanged`).
    package func saveRootSettings(settings: Settings = .shared) {
        guard let draft = rootSettingsDraft else { return }
        let key = TerraformRootSettingsDraft.rootsKey
        guard let current = settings.fileValue(key) else {
            rootSettingsDraft?.problem = Self.rootSettingsUnparsed
            return
        }
        // Production made less strict: asked in the form, in red, the name typed, before anything is written.
        // The entry judged by is kept, so the sheet shows the name field whenever this needs it.
        let entry = current.entries?[draft.key]
        rootSettingsDraft?.checkedEntry = entry
        if draft.lessStrict(entry: entry), !draft.confirmingLessStrict {
            rootSettingsDraft?.confirmingLessStrict = true
            return
        }
        switch draft.applied(roots: current) {
        case .failure(let refused):
            rootSettingsDraft?.problem = refused.reason
        case .success(let roots):
            settings.set(key, roots)
            guard settings.fileValue(key) == roots || settings.value(key) == roots else {
                rootSettingsDraft?.problem = Self.rootSettingsUnparsed
                return
            }
            closeRootSettings()
        }
    }
}
