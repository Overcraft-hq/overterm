#if E2E
import AppKit
import Overterm
import OvertermCore
import OvertermShell
import OvertermTerraform

extension E2ERunner {
    /// TF-G2: the tfvars line this branch committed, marked in the changes
    /// pane's Branch diff with the plan row it replaces; the mark pressed,
    /// the plan in the slot filtered to that row by a `line:` word.
    func terraformLineRowsChecks(_ pane: TerraformPlanPaneModel, root: NSView) async {
        let path = "envs/dev/dev.tfvars"
        let acme = DiffHunkMarks.Item(id: "terraform_data.acme", verb: "replace")
        check(
            "the changed tfvars line leads to the replace", await eventually(10) { pane.causedByLine[path]?[2]?.map(\.address) == ["terraform_data.acme"] },
            "\(pane.causedByLine)")
        check(
            "the changes pane's marks hold it", await eventually(5) { self.app.changesHunkMarks.lines[path]?[2] == [acme] },
            "\(app.changesHunkMarks.lines)")

        // Drawn: the Branch diff, dev.tfvars unfolded, its hunk's chip.
        let scope = app.diff.scope
        app.diff.choose(.branch)
        app.showChanges(nil)
        check("the Branch diff lists dev.tfvars", await eventually(15) { self.app.diff.shownFiles.contains { $0.path == path } }, "\(app.diff.shownFiles.map(\.path))")
        if app.diff.isFolded(path) { app.diff.toggleFold(path) }
        check("its diff loads", await eventually(15) { self.app.diff.diffs[path] != nil })
        check(
            "its hunk marked: plan: replace terraform_data.acme",
            await eventually(10) {
                Self.accessibilityPress("diff.hunkMark", in: root, press: false)
                    && Self.accessibilityElementTexts(root).contains { $0.contains("plan: replace terraform_data.acme") }
            })

        // Pressed: the plan in the slot, only the rows that line leads to.
        app.changesHunkMarks.onPress(path, 2...2)
        check("the plan takes the slot again", await eventually(5) { self.app.rightPane.mode == .terraformPlan })
        check("filtered by the line", pane.filter == "line:envs/dev/dev.tfvars:2", pane.filter)
        check(
            "to the row it replaces, selected", pane.rows.map(\.address) == ["terraform_data.acme"] && pane.selectedRow?.address == "terraform_data.acme",
            "\(pane.rows.map(\.address))")
        pane.filter = "line:dev.tfvars:9"
        check("a line no chain goes through: no rows", pane.rows.isEmpty, "\(pane.rows.map(\.address))")
        pane.filter = ""
        app.diff.choose(scope)
    }
}
#endif
