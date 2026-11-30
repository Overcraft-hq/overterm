#if E2E
import AppKit

/// The session's Runs (TF-N3, TF-U9), in the `terraformPlan` scenario: the
/// person's plans and the agent's listed, who started each said; the slot's
/// Runs menu drawn; Runs in the slot as a list, a row opening its plan.
extension E2ERunner {
    func terraformRunsChecks(root: NSView) async {
        let rows = TerraformRunsLog.rows()
        let mine = rows.filter { $0.root == "envs/dev" && $0.kind == .plan && $0.who == "you" }
        let agents = rows.filter { $0.root == "envs/globex-sandbox" && $0.kind == .plan }
        check("Runs lists the person's plans of envs/dev", !mine.isEmpty, rows.map(\.said).joined(separator: "\n"))
        check("and the agent's, said as the agent's", !agents.isEmpty && agents.allSatisfy { $0.who != "you" }, agents.map(\.who).joined(separator: ", "))
        check("newest first", rows == TerraformRunRow.ordered(rows))
        check("the slot's Runs menu is drawn", await eventually(5) { Self.accessibilityPress("terraform.runs.menu", in: root, press: false) })

        let pane = app.terraformPlanPane
        app.showTerraformRuns()
        check("Runs takes the slot", await eventually(5) { pane.showsRuns && Self.accessibilityPress("terraform.runs", in: root, press: false) })
        guard let row = mine.first else { return }
        check("a row opens its plan", pane.open(row) && pane.run?.id == row.id && !pane.showsRuns)
    }
}
#endif
