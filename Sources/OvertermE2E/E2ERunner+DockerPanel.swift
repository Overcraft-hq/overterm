#if E2E
import AppKit

/// The rail's Docker panel beyond its container rows, against the fake
/// engine: a compose project opened in the right slot (DOCK-U5).
extension E2ERunner {
    /// A project's row opens it where a container opens — its merged
    /// logs and its services, in the one slot — followed only while its
    /// Logs show.
    func dockerPanelProjectChecks(_ fake: FakeDockerEngine, web: String, db: String) async {
        let docker = DockerModel.shared
        let panel = app.dockerPanel
        guard let project = panel.here.first(where: { $0.name == "ot-shop" }) else { return check("the panel lists ot-shop", false, "\(panel.here.map(\.name))") }
        let base = fake.openStreams
        let columns = app.split.splitViewItems.count
        // db exited earlier in the scenario: web alone runs, and is followed.
        fake.log(web, "web-in-the-slot")
        let selectionBefore = app.dockerPage.selection
        app.dockerActions.showProject(project)
        check(
            "a project's row opens it on the right, where a container shows",
            app.rightPane.mode == .container && app.diffItem?.isCollapsed == false && panel.pickedProject == "ot-shop" && panel.picked == nil,
            "mode \(app.rightPane.mode), picked \(panel.pickedProject ?? "nil")")
        check("in the one slot: no column added", app.split.splitViewItems.count == columns)
        func slotText() -> String {
            Self.find(NSTextView.self, in: app.diffItem?.viewController.view) { $0.accessibilityIdentifier() == "docker.text" }?.string ?? ""
        }
        check(
            "on its Logs, its running services' merged", await eventually(5) { slotText().contains("web-in-the-slot") },
            "\(panel.projectSession?.feed.lines.map(\.message) ?? []) | \(slotText().suffix(200))")
        check(
            "followed while they show", await eventually(3) { fake.openStreams == base + 1 && docker.container(db)?.state.isUp == false }, fake.streams)
        check("the page's selection left alone", app.dockerPage.selection == selectionBefore)

        // Services: nothing followed meanwhile; Show Its Logs comes back, on it.
        panel.projectTab = .services
        check("its Services tab follows nothing", await eventually(3) { fake.openStreams == base }, fake.streams)
        let shown = await eventually(3) {
            self.app.diffItem.flatMap { Self.accessibilityElement("docker.service.web", in: $0.viewController.view) } != nil
        }
        check("and lists its services", shown)
        if let service = project.services.first(where: { $0.name == "web" }) {
            panel.serviceVerbs(service, project).first { $0.title == "Show Its Logs" }?.perform()
        }
        check(
            "a service's Show Its Logs is the slot's, narrowed to it",
            panel.projectTab == .logs && panel.projectSession?.service == "web" && app.dockerPage.selection == selectionBefore,
            "\(panel.projectTab) \(panel.projectSession?.service ?? "all")")

        // ⌘F with the slot's log and the keyboard in the right column.
        app.focusColumn(.right)
        let focus = panel.focusLogFilter
        let commandF = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: "f", charactersIgnoringModifiers: "f", isARepeat: false, keyCode: 3)
        let taken = commandF.map { app.handlePageKey($0) } == true
        check("⌘F in the slot goes to its log's filter", taken && panel.focusLogFilter == focus + 1, "taken \(taken), column \(app.focusedColumn)")
        panel.projectSession?.service = nil

        // A container picked takes the slot back from the project.
        if let container = docker.container(web) { app.showContainer(container) }
        check("a container picked takes its place", panel.picked == web && panel.pickedProject == nil)
        check("and the project's logs close", await eventually(3) { panel.projectSession == nil })
        app.toggleDiff(nil)
        check("closing the pane closes what it followed", await eventually(3) { fake.openStreams == base }, fake.streams)
    }
}
#endif
