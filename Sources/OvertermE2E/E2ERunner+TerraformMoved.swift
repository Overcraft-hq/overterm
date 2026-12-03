#if E2E
import AppKit

/// A rename shown as delete + create (TF-N6), in the `terraformPlan`
/// scenario: envs/rename's terraform_data.acme_old renamed acme_new in the
/// file, and acme_kept's block taken out. The plan pairs the rename — same
/// type, its input agreeing — and draws it on the row; acme_kept is offered
/// a `removed` block. Nothing is written until the press; then the block is
/// one edit in the editor, unsaved and undone by undo. Written again and
/// saved, the next plan shows a move and a forget — no delete, no create.
extension E2ERunner {
    func terraformMovedBlockChecks(checkout: URL, binary: String, environment: [String: String], tab: Tab, root: NSView) async {
        let folder = checkout.appendingPathComponent("envs/rename", isDirectory: true)
        let file = folder.appendingPathComponent("main.tf")
        let log = out("terraform-rename-cli.log")
        let applied = await TerraformPanelModel.blocking {
            Self.terraformCLI(binary, ["apply", "-auto-approve", "-input=false"], in: folder, environment: environment, log: log)
        }
        check("envs/rename has its state, from the CLI", applied == 0)
        let renamed = "resource \"terraform_data\" \"acme_new\" {\n  input = \"acme-rename\"\n}\n"
        try? renamed.write(to: file, atomically: true, encoding: .utf8)

        let panel = app.terraformPanel
        let pane = app.terraformPlanPane
        app.store.select(tab)
        app.showTerraformPanel(nil)
        check(
            "the checkout's envs/rename listed",
            await eventually(15) { panel.checkout.map { self.realPath($0) } == self.realPath(checkout) && panel.roots.contains { $0.path == "envs/rename" } },
            "\(panel.roots.map(\.path))")
        guard let card = panel.roots.first(where: { $0.path == "envs/rename" }) else { return check("envs/rename's card", false) }
        let said = Said()
        let savedQuestion = app.terraformPlanQuestionRecorder
        let savedRefusal = app.terraformRefusalRecorder
        app.terraformPlanQuestionRecorder = { question in
            said.lines.append("asked: " + question.title)
            return true
        }
        app.terraformRefusalRecorder = { why, _ in said.lines.append("refused: " + why) }
        defer {
            app.terraformPlanQuestionRecorder = savedQuestion
            app.terraformRefusalRecorder = savedRefusal
        }
        app.planTerraformRoot(card, checkout: checkout)
        check(
            "envs/rename planned", await eventually(60) { pane.run?.card.path == "envs/rename" && pane.run?.phase == .planned },
            "\(String(describing: pane.run?.card.path)) \(String(describing: pane.run?.phase)) \(pane.run?.log.suffix(4) ?? []) \(said.lines) sheet \(app.window?.attachedSheet != nil)")
        guard let run = pane.run else { return check("the rename's plan", false) }
        // The rows are rebuilt on the main queue's next turn once it planned.
        _ = await eventually(10) { pane.renames["terraform_data.acme_old"] != nil && !pane.rows.isEmpty }
        let pairing = pane.renames["terraform_data.acme_old"]
        check(
            "acme_old → acme_new paired: same type, its input agreeing",
            pairing?.to == "terraform_data.acme_new" && pairing?.confidence == .matches && pairing?.agreeing.contains("input") == true,
            "\(String(describing: pairing))")
        check("acme_kept, its block gone and no pair, offered a removed block", pane.removable["terraform_data.acme_kept"] == "terraform_data.acme_kept")
        guard let old = pane.rows.first(where: { $0.address == "terraform_data.acme_old" }),
            let kept = pane.rows.first(where: { $0.address == "terraform_data.acme_kept" })
        else { return check("the delete rows", false, "\(pane.rows.map(\.address))") }
        var moved: TerraformMovedBlocks.Insertion?
        check(
            "the moved block goes above acme_new's block",
            await eventually(10) {
                moved = pane.movedInsertion(old)
                return moved?.file == "envs/rename/main.tf" && moved?.line == 1
            }, "\(String(describing: moved))")
        let removed = pane.removedInsertion(kept)
        check("the removed block at the end of main.tf", removed?.file == "envs/rename/main.tf" && removed?.line == nil, "\(String(describing: removed))")
        var drawn = ""
        check(
            "the pairing drawn on the delete's row",
            await eventually(5) {
                drawn = Self.accessibilityElement("terraform.plan.rename.terraform_data.acme_old", in: root)?.text ?? ""
                return drawn.contains("renamed to terraform_data.acme_new")
            }, drawn)
        check("nothing written before the press", (try? String(contentsOf: file, encoding: .utf8)) == renamed)

        guard let moved, let removed, let editor = app.editor else { return check("the insertions and the editor", false) }
        let target = realPath(file)
        func buffer() -> EditorBuffer? { editor.buffers.first { $0.url.map { self.realPath($0) } == target } }
        app.terraformPlanActions.writeBlock(run, moved)
        let block = "moved {\n  from = terraform_data.acme_old\n  to   = terraform_data.acme_new\n}\n\nresource \"terraform_data\" \"acme_new\""
        check(
            "the press: main.tf open with the moved block above acme_new",
            await eventually(5) { buffer()?.storage.string.hasPrefix(block) == true }, buffer()?.storage.string ?? "not open")
        check("an edit, not a write: the file on disk unchanged", (try? String(contentsOf: file, encoding: .utf8)) == renamed)
        editor.undo()
        check("undo takes it back", await eventually(5) { buffer()?.storage.string == renamed }, buffer()?.storage.string ?? "")

        app.terraformPlanActions.writeBlock(run, moved)
        app.terraformPlanActions.writeBlock(run, removed)
        check(
            "both blocks in the buffer",
            await eventually(5) {
                let text = buffer()?.storage.string ?? ""
                return text.hasPrefix(block) && text.hasSuffix("removed {\n  from = terraform_data.acme_kept\n\n  lifecycle {\n    destroy = false\n  }\n}\n")
            }, buffer()?.storage.string ?? "")
        if let open = buffer() { editor.save(open, overwriting: false) }
        check(
            "saved by the person's save", await eventually(10) { (try? String(contentsOf: file, encoding: .utf8))?.contains("destroy = false") == true })
        app.planTerraformRoot(card, checkout: checkout)
        check(
            "planned again", await eventually(40) { pane.run !== run && pane.run?.card.path == "envs/rename" && pane.run?.phase == .planned },
            "\(String(describing: pane.run?.phase)) \(pane.run?.log.suffix(4) ?? [])")
        let changes = pane.run?.plan?.resourceChanges ?? []
        check(
            "now a move and a forget: nothing deleted, nothing created",
            changes.contains { $0.address == "terraform_data.acme_new" && $0.previousAddress == "terraform_data.acme_old" && $0.action == .noop }
                && changes.contains { $0.address == "terraform_data.acme_kept" && $0.action == .forget }
                && !changes.contains { $0.action == .delete || $0.action == .create },
            changes.map { "\($0.address) \($0.actions)" }.joined(separator: ", "))
        check("no pairing left to suggest", pane.renames.isEmpty && pane.removable.isEmpty)
    }

    @MainActor private final class Said {
        var lines: [String] = []
    }
}
#endif
