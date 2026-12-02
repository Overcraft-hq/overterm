import AppKit

// MARK: Resources to import (TF-N5)

extension TerminalWindowController {
    /// Find Resources to Import…: `terraform query` of the root's list
    /// blocks, asked every time (the providers list the account with the
    /// person's credentials), in the slot. Never an agent's.
    package func queryTerraformRoot(_ card: TerraformRootCard, checkout: URL? = nil) {
        guard let checkout = checkout ?? terraformPanel.checkout else { return NSSound.beep() }
        Task { @MainActor [weak self] in
            guard let self else { return }
            let result = await TerraformQueryRun.begin(
                card: card, checkout: checkout, varFiles: TerraformRootStore.shared.varFiles(checkout: checkout, root: card.path),
                settingPath: Settings.shared.terraformPath,
                ask: { [weak self] question in await self?.askTerraformQuery(question, card: card) ?? false },
                show: { [weak self] run in self?.showTerraformQuery(run) })
            if case .failure(let why) = result, !why.message.isEmpty { self.presentTerraformRefusal(why.message) }
        }
    }

    private func askTerraformQuery(_ question: TerraformPlanGate.Question, card: TerraformRootCard) async -> Bool {
        if let recorder = terraformPlanQuestionRecorder { return recorder(question) }
        let confirmation = WriteConfirmation(
            title: question.title, scope: "\(card.rootClass.title.uppercased()) · \(card.name)", production: card.isProduction, detail: question.detail,
            button: question.button)
        return await confirmation.ask(on: window) != nil
    }

    /// A query in the right slot, which takes it (`RightSlot`).
    package func showTerraformQuery(_ run: TerraformQueryRun) {
        terraformPlanPane.showQuery(run)
        rightPane.terraformPlanOpened = true
        rightPane.mode = .terraformPlan
        if zoomedColumn != nil { setZoomed(nil) }
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// Write import Blocks, the person's press: the ticked results as
    /// `import` and resource blocks at the end of the root's `imports.tf`
    /// (made empty first when there is none) — one editor edit, undoable,
    /// unsaved; names none of the root's definitions (on disk or in an
    /// open buffer) has. Saved, Plan shows them as imports.
    package func writeTerraformImports(_ run: TerraformQueryRun) {
        let chosen = run.chosen
        guard !chosen.isEmpty, let editor else { return NSSound.beep() }
        let folder = run.card.folder
        let file = folder.appendingPathComponent(TerraformImportBlocks.fileName)
        var open: [String: String] = [:]
        for buffer in editor.buffers {
            guard let url = buffer.url, url.deletingLastPathComponent().standardizedFileURL.path == folder.standardizedFileURL.path else { continue }
            open[url.standardizedFileURL.path] = buffer.storage.string
        }
        let opened = open
        Task { @MainActor [weak self] in
            let (taken, exists) = await TerraformPanelModel.blocking { () -> (Set<String>, Bool) in
                (Set(TerraformConfigIndex.load(folder: folder, open: opened).definitions.keys), FileManager.default.fileExists(atPath: file.path))
            }
            guard let self else { return }
            let made = TerraformImportBlocks.text(chosen, taken: taken)
            guard !made.addresses.isEmpty else { return NSSound.beep() }
            let insertion = TerraformImportBlocks.insertion(root: run.card.path, text: made.text, fileExists: exists)
            self.writeTerraformBlock(insertion, checkout: run.checkout, create: !exists)
            run.ticked.subtract(made.addresses.keys)
            run.written =
                "\(made.addresses.count) import block\(made.addresses.count == 1 ? "" : "s") put into \(insertion.file) in the editor — unsaved: save it, then Plan."
        }
    }
}
