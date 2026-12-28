import Foundation

// MARK: A context's settings, in one place

/// The selected context's `kubernetes.contexts` entry, whether
/// `kubernetes.agentWrites` names it, and `applyOnProduction` — shown and
/// edited in a sheet over the page (`KubeContextSettingsSheetView`), from
/// the context card and the sidebar context row's menu. Read from the
/// file's own values (`Settings.fileValue`: what this build can't read is
/// kept), saved through `Settings.set`: settings.json edited in place
/// (`SettingsJSON`), checked by `SettingsSchema` first
/// (`KubeContextSettingsDraft.applied`). A production context made less
/// strict is asked in red first, its name typed. `writable` is a field like
/// any other, production's too: false makes the context read-only.
extension KubernetesPageModel {
    /// The sheet for `context` (nil: the one selected), as the settings hold it now.
    package func openContextSettings(_ context: KubeContext? = nil) {
        guard let context = context ?? model.selected else { return }
        cheatSheet = false
        picker = nil
        command = nil
        contextSettingsDraft = KubeContextSettingsDraft(
            context: context, contexts: contexts(),
            agentWrites: (settingsStore.fileValue(KubeContextSettingsDraft.agentWritesKey) ?? settingsStore.value(KubeContextSettingsDraft.agentWritesKey))?
                .list ?? [])
    }

    package func closeContextSettings() {
        contextSettingsDraft = nil
        giveListTheKeyboard()
    }

    /// Save: both settings written, or nothing and why. Read again from
    /// the store first, so an edit made meanwhile — in the file, on the
    /// Settings page — to another context's entry isn't lost.
    /// `kubernetes.contexts` as the file has it — an entry's fields this
    /// build can't read kept, so a Save writes them back —, else (a file
    /// that doesn't parse) the last good one.
    private func contexts() -> SettingValue? {
        settingsStore.fileValue(KubeContextSettingsDraft.contextsKey) ?? settingsStore.value(KubeContextSettingsDraft.contextsKey)
    }

    package func saveContextSettings() {
        guard let draft = contextSettingsDraft else { return }
        let contextsKey = KubeContextSettingsDraft.contextsKey
        let agentWritesKey = KubeContextSettingsDraft.agentWritesKey
        guard let current = settingsStore.fileValue(contextsKey) else {
            contextSettingsDraft?.problem = "settings.json doesn't parse, so nothing was written: fix it in Settings ▸ Kubernetes first."
            return
        }
        // Production made less strict: asked in the sheet, in red, the name typed, before anything is written.
        if draft.lessStrict(entry: current.entries?[draft.context]), !draft.confirmingLessStrict, draft.validation == nil {
            contextSettingsDraft?.confirmingLessStrict = true
            return
        }
        let names = settingsStore.fileValue(agentWritesKey)?.list ?? []
        switch draft.applied(contexts: current, agentWrites: names) {
        case .failure(let refused):
            contextSettingsDraft?.problem = refused.reason
        case .success(let (contexts, agentWrites)):
            // Agents' leave to write only with the entry it belongs to: that
            // refused, nothing is written.
            guard settingsStore.set(contextsKey, contexts, by: .kubernetesContexts) else {
                contextSettingsDraft?.problem =
                    settingsStore.marksNotRead[contextsKey].map { "\($0). Nothing was written: mend it in Settings ▸ Kubernetes, in settings.json, first." }
                    ?? "settings.json couldn't be written, so nothing was changed."
                return
            }
            guard agentWrites == names || settingsStore.set(agentWritesKey, .list(agentWrites), by: .kubernetesContexts) else {
                contextSettingsDraft?.problem = "The context's settings were saved, but what agents may write there wasn't: settings.json couldn't be written."
                return
            }
            closeContextSettings()
        }
    }

    // MARK: Pinned (K8S-U7)

    package static let pinnedKey = "kubernetes.pinnedContexts"

    /// Whether `kubernetes.pinnedContexts` names `context`, as the file has it.
    package func isPinned(_ context: String) -> Bool {
        (settingsStore.fileValue(Self.pinnedKey) ?? settingsStore.value(Self.pinnedKey))?.list?.contains(context) ?? false
    }

    /// `context` pinned — last, after those pinned before — or not:
    /// `kubernetes.pinnedContexts` written through the store, in place, the
    /// others' order kept. A file that doesn't parse is the user's to fix:
    /// nothing written, said.
    package func setPinned(_ context: String, _ pinned: Bool) {
        guard let current = settingsStore.fileValue(Self.pinnedKey) else {
            writeStatus = .failed("settings.json doesn't parse, so \(context) wasn't \(pinned ? "pinned" : "unpinned"): fix it in Settings ▸ Kubernetes first.")
            return
        }
        let names = current.list ?? []
        let next = pinned ? (names.contains(context) ? names : names + [context]) : names.filter { $0 != context }
        guard next != names else { return }
        if let spec = SettingsSchema.byKey[Self.pinnedKey], let problem = spec.problem(with: .list(next)) {
            writeStatus = .failed(problem)
            return
        }
        objectWillChange.send()
        settingsStore.set(Self.pinnedKey, .list(next))
    }

    // MARK: Grouped, and hidden (K8S-U8)

    /// The sidebar's context list as it is drawn: pinned first, then by
    /// class; hidden ones left out unless shown, the picked one kept.
    package var contextListing: KubeContextGroups.Listing {
        KubeContextGroups.listing(model.contexts.contexts, pinned: model.pinnedContexts, showHidden: showHiddenContexts, keep: model.selectedName)
    }

    /// Whether `context`'s `kubernetes.contexts` entry says `hidden: true`, as the file has it.
    package func isHidden(_ context: String) -> Bool {
        contexts()?.entries?[context]?["hidden"]?.bool == true
    }

    /// `context` hidden from the list, or shown again: the `hidden` field
    /// of its `kubernetes.contexts` entry written through the store, in
    /// place — its other fields and every other entry as they were; shown
    /// again takes the field out, and an entry left empty with it. A file
    /// that doesn't parse writes nothing, said.
    package func setHidden(_ context: String, _ hidden: Bool) {
        let key = KubeContextSettingsDraft.contextsKey
        guard let current = settingsStore.fileValue(key) else {
            writeStatus = .failed("settings.json doesn't parse, so \(context) wasn't \(hidden ? "hidden" : "shown"): fix it in Settings ▸ Kubernetes first.")
            return
        }
        var entries = current.entries ?? [:]
        var fields = entries[context] ?? [:]
        guard (fields["hidden"]?.bool == true) != hidden else { return }
        fields["hidden"] = hidden ? .bool(true) : nil
        entries[context] = fields.isEmpty ? nil : fields
        let value = SettingValue.entries(entries)
        if let spec = SettingsSchema.byKey[key], let problem = spec.problem(with: value) {
            writeStatus = .failed(problem)
            return
        }
        objectWillChange.send()
        settingsStore.set(key, value, by: .kubernetesContexts)
    }

    /// Settings ▸ Kubernetes, for what the sheet doesn't hold.
    package func openKubernetesSettings() {
        contextSettingsDraft = nil
        actions?.settings(nil)
    }
}
