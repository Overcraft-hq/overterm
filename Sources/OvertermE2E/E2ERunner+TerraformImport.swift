#if E2E
import AppKit

/// Resources to import (TF-N5), in the `terraformPlan` scenario: a
/// `terraform query` of envs/dev's list blocks, asked first — declined,
/// nothing runs — then run exactly as built, by a stand-in behind the
/// recording wrapper that prints a query's JSON (no provider, no cloud):
/// two resources found, one with a generated block holding a password.
/// The results listed in the slot, the password nowhere in the model or the
/// log; ticked, Write import Blocks puts them into a new imports.tf in the
/// editor as one edit — the file on disk empty, undo takes it back. A root
/// with no query file is refused before anything runs.
extension E2ERunner {
    func terraformImportBlockChecks(checkout: URL, tab: Tab, root: NSView) async {
        let password = "acme-import-SECRET"
        let config = "resource \"aws_instance\" \"all_0\" {\n  ami      = \"ami-0acme\"\n  password = \"\(password)\"\n}\n"
        func line(_ object: [String: Any]) -> String {
            String(decoding: (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])) ?? Data(), as: UTF8.self)
        }
        let lines = [
            line(["type": "version", "terraform": "1.17.2", "ui": "1.3", "@message": "Terraform 1.17.2", "@level": "info"]),
            line(["type": "list_start", "list_start": ["address": "list.aws_instance.all", "resource_type": "aws_instance"]]),
            line([
                "type": "list_resource_found",
                "list_resource_found": [
                    "address": "list.aws_instance.all", "display_name": "acme-web", "resource_type": "aws_instance",
                    "identity": ["id": "i-0acme1", "region": "eu-west-1"], "resource_object": ["password": password], "config": config,
                ],
            ]),
            line([
                "type": "list_resource_found",
                "list_resource_found": [
                    "address": "list.aws_instance.all", "display_name": "acme-worker", "resource_type": "aws_instance",
                    "identity": ["id": "i-0acme2", "region": "eu-west-1"],
                ],
            ]),
            line(["type": "list_complete", "list_complete": ["address": "list.aws_instance.all", "resource_type": "aws_instance", "total": 2]]),
        ]
        let standIn = out("terraform-query-stand-in/terraform")
        guard (try? TerraformRecorder.writeStandIn(at: standIn, stdout: lines.joined(separator: "\n") + "\n")) != nil,
            let recorder = try? TerraformRecorder.make(in: out("terraform-query-recorder"), target: standIn.path)
        else { return check("TF-N5: the stand-in and its wrapper", false) }
        let wrapper = TerraformCLI.scenarioWrapper
        TerraformCLI.scenarioWrapper = recorder.wrapper
        defer { TerraformCLI.scenarioWrapper = wrapper }

        let dev = checkout.appendingPathComponent("envs/dev", isDirectory: true)
        try? "list \"aws_instance\" \"all\" {\n  provider = aws\n}\n".write(to: dev.appendingPathComponent("acme.tfquery.hcl"), atomically: true, encoding: .utf8)
        let imports = dev.appendingPathComponent("imports.tf")

        let panel = app.terraformPanel
        let pane = app.terraformPlanPane
        app.store.select(tab)
        app.showTerraformPanel(nil)
        check(
            "TF-N5: envs/dev listed", await eventually(15) { panel.roots.contains { $0.path == "envs/dev" } && panel.roots.contains { $0.path == "envs/ghost" } })
        guard let card = panel.roots.first(where: { $0.path == "envs/dev" }), let ghost = panel.roots.first(where: { $0.path == "envs/ghost" }) else {
            return check("TF-N5: the cards", false)
        }
        var questions: [TerraformPlanGate.Question] = []
        var refusals: [String] = []
        var answer = false
        let savedQuestion = app.terraformPlanQuestionRecorder
        let savedRefusal = app.terraformRefusalRecorder
        app.terraformPlanQuestionRecorder = { question in
            questions.append(question)
            return answer
        }
        app.terraformRefusalRecorder = { why, _ in refusals.append(why) }
        defer {
            app.terraformPlanQuestionRecorder = savedQuestion
            app.terraformRefusalRecorder = savedRefusal
        }

        app.queryTerraformRoot(ghost, checkout: checkout)
        check(
            "TF-N5: a root with no query file is refused, nothing asked or run",
            await eventually(5) { refusals.contains { $0.hasPrefix("No query files") } } && questions.isEmpty
                && !recorder.calls().contains { $0.subcommand == "query" }, "\(refusals)")

        app.queryTerraformRoot(card, checkout: checkout)
        check("TF-N5: asked first", await eventually(5) { questions.count == 1 }, "\(questions.map(\.title))")
        check(
            "TF-N5: the question says what runs and that nothing is written",
            questions.first?.title == "Query envs/dev's cloud for resources to import?" && questions.first?.detail.contains("acme.tfquery.hcl") == true
                && questions.first?.detail.contains("changes nothing in the cloud") == true, questions.first?.detail ?? "")
        check("TF-N5: declined, nothing runs", !recorder.calls().contains { $0.subcommand == "query" } && pane.query == nil)

        answer = true
        app.queryTerraformRoot(card, checkout: checkout)
        check(
            "TF-N5: the query ends in the slot with what it found",
            await eventually(20) { pane.query?.phase == .finished && pane.query?.found.count == 2 },
            "\(String(describing: pane.query?.phase)) \(pane.query?.log.suffix(5) ?? [])")
        guard let run = pane.query else { return check("TF-N5: the run", false) }
        let call = recorder.calls().last { $0.subcommand == "query" }
        let arguments = call?.arguments ?? []
        check(
            "TF-N5: run as built — query -json -no-color, its generated config in a run folder of Overterm's — in the root",
            arguments.count >= 4 && Array(arguments.prefix(3)) == ["query", "-json", "-no-color"]
                && TerraformCommands.isGeneratedConfigFile(String(arguments[3].dropFirst("-generate-config-out=".count)))
                && call?.cwd.hasSuffix("/envs/dev") == true, "\(arguments) \(call?.cwd ?? "")")
        check(
            "TF-N5: the password nowhere: resource_object dropped, the generated block masked",
            !String(describing: run.found).contains(password) && !run.log.joined().contains(password)
                && run.found.first?.masked == ["password"], "\(run.found.map(\.masked))")
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        var drawn = ""
        check(
            "TF-N5: the results drawn",
            await eventually(5) {
                drawn = Self.accessibilityElement("terraform.query.status", in: root)?.text ?? ""
                return drawn.contains("2 found")
            }, drawn)
        check("TF-N5: nothing written before the press", !FileManager.default.fileExists(atPath: imports.path))

        guard let editor = app.editor else { return check("TF-N5: the editor", false) }
        run.tickAll(true)
        check("TF-N5: both ticked", run.chosen.count == 2)
        app.writeTerraformImports(run)
        // Resolved once it exists: a missing file's path isn't resolved (/var, not /private/var).
        func buffer() -> EditorBuffer? {
            let target = realPath(imports)
            return editor.buffers.first { $0.url.map { self.realPath($0) } == target }
        }
        check(
            "TF-N5: the press: imports.tf open with an import block and a resource block each",
            await eventually(10) {
                let text = buffer()?.storage.string ?? ""
                return text.contains("import {\n  to = aws_instance.all_0\n  identity = {\n    id     = \"i-0acme1\"")
                    && text.contains("resource \"aws_instance\" \"all_0\" {") && text.contains("to = aws_instance.acme_worker")
                    && text.contains("password = null \(TerraformImportBlocks.maskedNote)")
            }, buffer()?.storage.string ?? "not open")
        check(
            "TF-N5: an edit, not a write: the new file on disk empty",
            (try? String(contentsOf: imports, encoding: .utf8)) == "" && buffer()?.document.isDirty == true)
        check("TF-N5: said under the header", run.written?.contains("2 import blocks put into envs/dev/imports.tf") == true, run.written ?? "")
        check("TF-N5: never the password", buffer()?.storage.string.contains(password) == false)
        editor.undo()
        check("TF-N5: undo takes it back", await eventually(5) { buffer()?.storage.string == "" }, buffer()?.storage.string ?? "")
        try? FileManager.default.removeItem(at: dev.appendingPathComponent("acme.tfquery.hcl"))
    }
}
#endif
