#if E2E
import AppKit

/// TF-G5, Upgrade Providers…: the one init that writes the lock file, from
/// the root's card — asked first with what is fetched and what the file
/// locks now, nothing run when declined; then `init -input=false -json
/// -upgrade`, exactly, and each provider's change said in the slot
/// ("aws 5.80.0 → 6.2.0"), the file itself modified in the changes pane.
/// A stand-in behind the recording wrapper rewrites the lock file: no
/// terraform runs, nothing is fetched. Called from the `terraformPlan`
/// scenario.
extension E2ERunner {
    package func terraformProviderUpgradeChecks() async {
        let before = """
            provider "registry.terraform.io/hashicorp/aws" {
              version     = "5.80.0"
              constraints = ">= 5.0.0"
            }

            """
        let after = """
            provider "registry.terraform.io/hashicorp/aws" {
              version     = "6.2.0"
              constraints = ">= 5.0.0"
            }

            provider "registry.terraform.io/hashicorp/null" {
              version = "3.2.4"
            }

            """
        let standIn = out("terraform-upgrade-stand-in/terraform")
        let initialised = #"{"@level":"info","@message":"Terraform has been successfully initialized!","type":"init_output"}"# + "\n"
        guard (try? TerraformRecorder.writeStandIn(at: standIn, stdout: initialised, writes: [".terraform.lock.hcl": after])) != nil,
            let recorder = try? TerraformRecorder.make(in: out("terraform-upgrade-recorder"), target: standIn.path)
        else { return check("TF-G5: the stand-in and its wrapper", false) }
        let wrapper = TerraformCLI.scenarioWrapper
        TerraformCLI.scenarioWrapper = recorder.wrapper
        defer { TerraformCLI.scenarioWrapper = wrapper }

        let checkout = out("acme-upgrade")
        let files: [String: String] = [
            ".gitignore": ".terraform/\n",
            "envs/dev/main.tf": "terraform {\n  required_providers {\n    aws = {\n      source  = \"hashicorp/aws\"\n      version = \">= 5.0.0\"\n    }\n  }\n}\n",
            "envs/dev/.terraform.lock.hcl": before,
        ]
        let git = URL(fileURLWithPath: "/usr/bin/git")
        do {
            for (path, text) in files {
                let url = checkout.appendingPathComponent(path)
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try text.write(to: url, atomically: true, encoding: .utf8)
            }
            _ = try Git.runBlocking(git, ["init", "-q", "-b", "main"], in: checkout, success: [0], timeout: 10)
            _ = try Git.runBlocking(git, ["add", "-A"], in: checkout, success: [0], timeout: 10)
            _ = try Git.runBlocking(
                git, ["-c", "user.name=Acme", "-c", "user.email=acme@example.test", "commit", "-q", "-m", "acme"], in: checkout, success: [0], timeout: 10)
        } catch {
            return check("TF-G5: the checkout is written", false, "\(error)")
        }

        let panel = app.terraformPanel
        let pane = app.terraformPlanPane
        app.newTab(in: checkout)
        app.showTerraformPanel(nil)
        check(
            "TF-G5: the root is listed",
            await eventually(15) {
                panel.checkout.map { self.realPath($0) } == self.realPath(checkout) && panel.state == .read && panel.roots.contains { $0.path == "envs/dev" }
            }, "\(panel.roots.map(\.path))")
        guard let card = panel.roots.first(where: { $0.path == "envs/dev" }) else { return check("TF-G5: envs/dev", false) }
        let saved = app.terraformPlanQuestionRecorder
        defer { app.terraformPlanQuestionRecorder = saved }

        // Declined: asked, with what is fetched and what is locked now; nothing runs.
        var questions: [TerraformPlanGate.Question] = []
        app.terraformPlanQuestionRecorder = { question in
            questions.append(question)
            return false
        }
        let runs = TerraformRunRegistry.shared.runs.count
        app.writeTerraformLockFile(card, write: .upgrade, checkout: checkout)
        check("TF-G5: Upgrade Providers… asks first", await eventually(5) { questions.count == 1 }, "\(questions.map(\.title))")
        let detail = questions.first?.detail ?? ""
        check(
            "TF-G5: the question names the provider fetched and the version locked now",
            questions.first?.title == "Upgrade envs/dev's providers?" && detail.contains("provider aws — hashicorp/aws") && detail.contains("locks now: aws 5.80.0"),
            detail)
        check(
            "TF-G5: declined, nothing runs", TerraformRunRegistry.shared.runs.count == runs && !recorder.calls().contains { $0.subcommand == "init" },
            "\(recorder.calls().map(\.arguments))")

        // Asked again, every time: accepted, the one -upgrade line.
        app.terraformPlanQuestionRecorder = { question in
            questions.append(question)
            return true
        }
        app.writeTerraformLockFile(card, write: .upgrade, checkout: checkout)
        check("TF-G5: asked again", await eventually(5) { questions.count == 2 })
        check(
            "TF-G5: the upgrade ends in the slot",
            await eventually(20) { pane.run?.lockFileWrite == .upgrade && pane.run?.phase == .planned },
            "\(String(describing: pane.run?.phase)) \(pane.run?.log.suffix(5) ?? [])")
        let call = recorder.calls().last { $0.subcommand == "init" }
        check(
            "TF-G5: run as init -input=false -json -upgrade, in the root",
            call?.arguments == ["init", "-input=false", "-json", "-upgrade"] && call?.cwd.hasSuffix("/envs/dev") == true, "\(call?.arguments ?? [])")
        check(
            "TF-G5: each provider's change said",
            pane.run?.lockChanges.map(TerraformProviderUpgrade.sentence)?.contains("aws 5.80.0 → 6.2.0, null 3.2.4 (new)") == true,
            "\(String(describing: pane.run?.lockChanges))")
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        if let root = app.window?.contentView {
            check(
                "TF-G5: the slot shows it",
                await eventually(5) { Self.accessibilityElement("terraform.plan.lockChanges", in: root)?.text.contains("aws 5.80.0 → 6.2.0") == true },
                Self.accessibilityElement("terraform.plan.lockChanges", in: root)?.text ?? "not drawn")
        }
        check(
            "TF-G5: the lock file is in the changes pane, like any edit",
            await eventually(15) { self.app.diff.files.contains { $0.path == "envs/dev/.terraform.lock.hcl" } }, "\(app.diff.files.map(\.path))")
    }
}
#endif
