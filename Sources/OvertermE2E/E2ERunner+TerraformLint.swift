#if E2E
import AppKit

/// Lint (TF-N2), in the `terraformPlan` scenario: stand-in tflint and
/// trivy (fixed JSON; tflint behind the recording wrapper), no checkov —
/// never a real scanner. Nothing runs before the press; then each found
/// scanner runs its one line in envs/dev with no credential and proxies at
/// a dead port, checkov said not installed; the findings masked (the
/// password literal in main.tf never shown), joined to the replaced
/// terraform_data.acme — tflint's by its line inside the block, trivy's by
/// the address it names — drawn on the row, in the plan's Lint section and
/// on the root's card, and placed for the editor.
extension E2ERunner {
    func terraformLintChecks(_ pane: TerraformPlanPaneModel, root: NSView, card: TerraformRootCard, checkout: URL, sentinel: String) async {
        let bin = out("terraform-lint-bin")
        let tflintJSON = """
            {"issues":[{"rule":{"name":"terraform_acme_literal","severity":"warning"},"message":"password = \\"\(sentinel)\\" is a literal",
            "range":{"filename":"main.tf","start":{"line":15,"column":5},"end":{"line":15,"column":13}}}],"errors":[]}
            """
        let trivyJSON = """
            {"Results":[{"Target":"main.tf","Misconfigurations":[{"ID":"AVD-ACME-0001","Message":"acme data has no lifecycle","Severity":"HIGH","Status":"FAIL",
            "CauseMetadata":{"Resource":"terraform_data.acme","StartLine":11,"EndLine":18}}]}]}
            """
        func standIn(_ name: String, _ json: String, exit: Int) throws -> URL {
            let url = bin.appendingPathComponent(name)
            try FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
            try Data("#!/bin/bash -p\n/bin/cat <<'JSON'\n\(json)\nJSON\nexit \(exit)\n".utf8).write(to: url)
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: url.path)
            return url
        }
        guard let tflint = try? standIn("tflint", tflintJSON, exit: 2), let trivy = try? standIn("trivy", trivyJSON, exit: 0),
            let recorder = try? TerraformRecorder.make(in: out("terraform-lint-recorder"), target: tflint.path)
        else { return check("the stand-in scanners are written", false) }
        TerraformScanBinaries.standIns = [.tflint: recorder.wrapper, .trivy: trivy]
        defer {
            TerraformScanBinaries.standIns = [:]
            TerraformScanResults.shared.reset()
        }
        check("no scanner ran before the press", recorder.calls().isEmpty && pane.lint == nil)

        guard let scan = app.lintTerraformRoot(card, checkout: checkout) else { return check("Lint starts", false) }
        check("the Lint ends", await eventually(20) { !scan.isGoing }, scan.summary)
        check("checkov, not installed, is said so", scan.outcomes[.checkov] == .notInstalled, scan.summary)
        check(
            "tflint and trivy found one each", scan.outcomes[.tflint]?.findings.count == 1 && scan.outcomes[.trivy]?.findings.count == 1,
            "\(scan.outcomes) \(scan.failures)")
        check("the literal password masked", !scan.findings.contains { $0.message.contains(sentinel) }, scan.findings.map(\.message).joined(separator: " | "))
        let call = recorder.calls().first
        check("tflint ran its one line in envs/dev", call?.arguments == TerraformScanner.tflint.arguments && call?.cwd.hasSuffix("/envs/dev") == true, "\(String(describing: call))")
        check(
            "with no credential, a scratch HOME, proxies at a dead port",
            call.map { !$0.names.contains(where: TerraformGuards.isCredential) && $0.names.contains("HTTPS_PROXY") } == true
                && call?.values["HOME"]?.hasPrefix(AppEnvironment.terraformScratchDirectory.path) == true,
            "\(call?.names ?? []) \(call?.values ?? [:])")

        guard let row = pane.rows.first(where: { $0.address == "terraform_data.acme" }) else { return check("the acme row", false) }
        check(
            "both findings joined to terraform_data.acme — by line and by address",
            await eventually(5) { pane.lint === scan && pane.findings(row).map(\.tool).sorted() == [.tflint, .trivy] },
            "\(pane.lintJoined)")
        check("drawn on the row", await eventually(5) { Self.accessibilityPress("terraform.plan.lint.terraform_data.acme", in: root, press: false) })
        check("the plan's Lint section drawn", await eventually(5) { Self.accessibilityPress("terraform.plan.lintSection", in: root, press: false) })
        check("on the root's card", await eventually(5) { Self.accessibilityPress("terraform.panel.lint.envs/dev", in: root, press: false) })
        let main = card.folder.appendingPathComponent("main.tf")
        check("placed for the editor at main.tf's lines", Set(TerraformScanResults.shared.findings(for: main).compactMap(\.line)) == [11, 15])
    }
}
#endif
