#if E2E
import AppKit

/// What uses a risky row's resource (TF-N4), in the `terraformPlan`
/// scenario: envs/dev's replaced terraform_data.acme, opened — envs/reader,
/// whose terraform_remote_state names envs/dev's state file, said as
/// reading it; no state read of the last 15 minutes, so depends_on said
/// not checked rather than read; drawn in the row's detail.
extension E2ERunner {
    func terraformUsedByChecks(_ pane: TerraformPlanPaneModel, root: NSView) async {
        guard let row = pane.rows.first(where: { $0.address == "terraform_data.acme" && $0.section == .risky }) else {
            return check("the risky row for Used by", false, "\(pane.rows.map(\.address))")
        }
        check("the checkout's roots read for their remote states", await eventually(15) { pane.readers != nil }, "\(String(describing: pane.readers))")
        let answer = pane.usedBy(row)
        check("envs/reader reads envs/dev's state", answer?.readers == ["envs/reader"], "\(String(describing: answer))")
        check("no state read, no depends_on said", answer?.dependents == nil && answer?.lines.contains { $0.hasPrefix("depends_on not checked") } == true)
        let wasOpen = pane.expanded.contains(row.id)
        if !wasOpen { pane.toggle(row) }
        check("its detail open", await eventually(5) { Self.accessibilityPress("terraform.plan.detail.terraform_data.acme", in: root, press: false) })
        check("Used by drawn in its detail", await eventually(5) { Self.accessibilityPress("terraform.plan.usedBy.terraform_data.acme", in: root, press: false) })
        if !wasOpen { pane.toggle(row) }
    }
}
#endif
