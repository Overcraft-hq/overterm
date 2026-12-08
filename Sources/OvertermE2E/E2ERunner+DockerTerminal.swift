#if E2E
import AppKit

/// A container's shell in its detail's Terminal tab (`DockerTerminals`),
/// against the fake engine: `e` opens it on the page with the command
/// told which engine — recorded, never typed, since it would reach a
/// `docker`; the surface the window makes is a real pane's, typing `:`
/// instead. It lives in no tab, the census lists it, `e` again shows the
/// same one, Shell in a Tab stays beside it, the × asks, Move to a Tab
/// hands the live surface to the strip.
extension E2ERunner {
    func dockerTerminalChecks(_ page: DockerPageModel, web: String, socket: String) async {
        let saved = page.actions
        defer { page.actions = saved }
        var made: [String] = []
        page.actions?.makeTerminal = { [weak self] command in
            made.append(command)
            return self?.app.makeDockerTerminal(":")
        }
        if app.store.showingOverlay != .docker { app.toggleDockerPage(nil) }
        page.selection = [web]
        _ = page.press("e")
        check(
            "e opens a shell in the detail, told which engine",
            made.last?.hasPrefix("exec env DOCKER_HOST=unix://\(socket) docker exec -it ot-shop-web-1 sh -c") == true, made.last ?? "nothing made")
        let entry = page.terminals.terminal(for: web)
        check("on its Terminal tab", page.detailTab == .terminal && entry != nil && entry?.ended == false)
        let hosted = await eventually(5) {
            Self.find(TerminalView.self, in: self.app.dockerView) { $0 === entry?.terminal } != nil
        }
        check("its surface on the page, in no tab of the strip", hosted && entry.map { app.tab(containing: $0.terminal) == nil } == true)
        check(
            "the census lists it as a pane of its own",
            app.dockerTerminalPanes().contains { $0.tag == entry?.terminal.processTag && $0.tab == entry?.id })

        // Another tab of the detail and back, then e again: the same shell.
        page.detailTab = .overview
        page.detailTab = .terminal
        _ = page.press("e")
        check("e again shows the same shell, none made", made.count == 1 && page.terminals.terminal(for: web) === entry, "\(made)")

        // Shell in a Tab stays beside it.
        var typed: [String] = []
        page.actions?.run = { command, _ in typed.append(command) }
        if let container = page.docker.container(web) {
            page.verbs(for: container).first { $0.title == "Shell in a Tab" }?.perform()
        }
        check("Shell in a Tab still types the shell into a tab", typed.last?.contains("docker exec -it ot-shop-web-1 sh -c") == true, typed.last ?? "")

        // Its ×: asked as a tab's close, then closed.
        var asked: [String] = []
        page.actions?.confirm = { title, _, _, then in
            asked.append(title)
            then()
        }
        page.closeShell(web)
        check(
            "its × asks first, then closes it",
            asked == ["Close the shell in “ot-shop-web-1”?"] && page.terminals.terminal(for: web) == nil && page.detailTab == .overview, "\(asked)")

        // Move to a Tab: the live surface becomes a tab's pane.
        _ = page.press("e")
        let moving = page.terminals.terminal(for: web)?.terminal
        let tabs = app.store.tabs.count
        page.moveShellToTab(web)
        let tab = moving.flatMap { app.tab(containing: $0) }
        check(
            "Move to a Tab hands the live shell to the strip", made.count == 2 && app.store.tabs.count == tabs + 1 && tab != nil && page.terminals.shells.isEmpty,
            "\(made.count) \(app.store.tabs.count - tabs)")
        if let tab { app.closeTabsWithoutAsking([tab]) }
        if app.store.showingOverlay != .docker { app.toggleDockerPage(nil) }
    }
}
#endif
