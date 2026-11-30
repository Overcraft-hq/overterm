#if E2E
import AppKit

/// Two plans set side by side (TF-N1), in the `terraformPlan` scenario: the
/// agent's two plans of envs/globex-sandbox — the second offered beside
/// the first in the plan pane's Compare with…, the same changes said;
/// tf_plan_diff the agent's way, masked; Stop Comparing gives the rows back.
extension E2ERunner {
    func terraformPlanDiffChecks(first: String, second: String, tag: String, root: NSView, sentinels: [String]) async {
        guard let secondID = second.range(of: #"tf-[0-9a-f]{8}"#, options: .regularExpression).map({ String(second[$0]) }), secondID != first else {
            return check("a second tf_plan starts its own run", false, second)
        }
        let registry = TerraformRunRegistry.shared
        check("the second plan lands", await eventually(40) { registry.run(id: secondID)?.phase == .planned }, "\(String(describing: registry.run(id: secondID)?.phase))")
        guard let older = registry.run(id: first), let newer = registry.run(id: secondID) else { return check("both runs kept", false) }
        check("the first is offered beside the second", registry.comparable(to: newer).first === older)

        let diffText = await mcpText("tf_plan_diff", ["root": "envs/globex-sandbox"], pane: tag)
        check("tf_plan_diff: the same changes", diffText.contains("The same changes"), diffText)
        let elsewhere = await mcpText("tf_plan_diff", ["root": "envs/globex-sandbox", "worktree": "nowhere"], pane: tag)
        check("a worktree with no plan is said so", elsewhere.contains("in a worktree named nowhere"), elsewhere)
        check("no sentinel in what the agent read", !sentinels.contains { diffText.contains($0) })

        let pane = app.terraformPlanPane
        app.showTerraformPlan(newer)
        check("the second plan shown", await eventually(5) { pane.run === newer })
        check("Compare with… is drawn", await eventually(5) { Self.accessibilityPress("terraform.plan.compare", in: root, press: false) })
        pane.compare(with: older)
        check("compared", await eventually(10) { pane.comparison != nil }, "\(String(describing: pane.comparison))")
        check("the same changes said", pane.comparison?.isEmpty == true && pane.comparison?.said.hasPrefix("The same changes") == true, pane.comparison?.said ?? "")
        check("the diff drawn", await eventually(5) { Self.accessibilityPress("terraform.plan.diff.said", in: root, press: false) })
        check("Stop Comparing pressed", await eventually(5) { Self.accessibilityPress("terraform.plan.diff.stop", in: root) })
        check("the rows again", await eventually(5) { pane.compared == nil && pane.comparison == nil })
    }
}
#endif
