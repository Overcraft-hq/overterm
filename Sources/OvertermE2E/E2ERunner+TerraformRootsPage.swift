#if E2E
import AppKit

/// TF-N9, in the `terraformRoots` scenario: the Terraform page lists every
/// open checkout's roots — the scenario's main checkout and its worktree,
/// each in a tab — read only while the page shows: the class, the shared
/// backend's root said shared with the other checkout, drawn in a table;
/// Show in Panel puts the rail on the root; hidden, nothing is read.
extension E2ERunner {
    func terraformRootsPageChecks(main: URL, worktree: URL) async {
        let page = app.terraformPage
        let mainName = main.lastPathComponent
        let bumpName = worktree.lastPathComponent
        // Never shown yet: nothing read, whatever the tabs did.
        page.checkoutsChanged()
        await pause(0.4)
        check("the page hidden, it reads no checkout", page.reads == 0, "\(page.reads)")

        app.showTerraformPage()
        check("the page shows over the body", app.store.showingOverlay == .terraform && page.visible, "\(String(describing: app.store.showingOverlay))")
        check(
            "every open checkout's roots are listed",
            await eventually(20) {
                let rows = page.rows()
                return !page.reading && Set(rows.map(\.checkoutName)).isSuperset(of: [mainName, bumpName])
                    && rows.contains { $0.checkoutName == bumpName && $0.card.path == "envs/shared" }
            }, "\(page.rows().map { "\($0.checkoutName):\($0.card.path)" }) reading \(page.reading)")
        let rows = page.rows()
        check(
            "envs/prod is production, as the panel says",
            rows.first { $0.checkoutName == mainName && $0.card.path == "envs/prod" }?.card.rootClass == .production)
        check(
            "the shared backend's root shares its state with the other checkout",
            rows.first { $0.checkoutName == mainName && $0.card.path == "envs/shared" }?.sharedWith == [bumpName],
            "\(rows.map { "\($0.checkoutName):\($0.card.path) \($0.sharedWith)" })")
        check(
            "a local root's state is its own",
            rows.first { $0.checkoutName == mainName && $0.card.path == "envs/prod" }?.sharedWith == [])
        Self.accessibilityTree(true)
        if let view = app.pages.view(.terraform) {
            view.layoutSubtreeIfNeeded()
            var summary = ""
            check(
                "drawn: a row a root",
                await eventually(5) { (WorkspacePages.firstTable(in: view)?.numberOfRows ?? 0) == page.rows().count },
                "\(WorkspacePages.firstTable(in: view)?.numberOfRows ?? -1) of \(page.rows().count)")
            check(
                "and the summary, counting the checkouts and the shared state",
                await eventually(5) {
                    summary = Self.accessibilityElement("terraform.page.summary", in: view)?.text ?? ""
                    return summary.contains("checkouts") && summary.contains("sharing state")
                }, summary)
        } else {
            check("drawn: a row a root", false)
        }
        Self.accessibilityTree(false)

        // Hidden: a checkout opened or a tab moved reads nothing.
        let shownReads = page.reads
        app.hideOverlay(focus: false)
        check("hidden, it isn't visible", !page.visible)
        page.checkoutsChanged()
        await pause(0.6)
        check("hidden, it reads nothing", page.reads == shownReads, "\(shownReads) → \(page.reads)")

        // Show in Panel: the rail on the root, in its checkout's tab.
        app.showTerraformPage()
        let id = TerraformRootsPage.id(checkout: rows.first { $0.checkoutName == mainName }?.checkout ?? main, root: "envs/prod")
        guard let verb = page.verbs(for: [id]).first(where: { $0.title == "Show in Panel" }) else {
            return check("a row's Show in Panel", false, "\(page.rows().map(\.id))")
        }
        verb.perform()
        check("Show in Panel leaves the page", app.store.showingOverlay == nil && !page.visible)
        check(
            "and opens the panel on the root, in its checkout",
            await eventually(10) {
                self.app.sidebarPanel.panel == .terraform && self.app.terraformPanel.selectedPath == "envs/prod"
                    && self.app.terraformPanel.checkout.map { self.realPath($0) } == self.realPath(main)
            }, "\(app.terraformPanel.checkout?.path ?? "none") \(app.terraformPanel.selectedPath ?? "none")")
        app.closeOverlay(.terraform)
    }
}
#endif
