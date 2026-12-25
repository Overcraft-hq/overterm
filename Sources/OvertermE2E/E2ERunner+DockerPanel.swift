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
        // Its detail's card resizes by its edge, and its × closes it: no
        // way out left it on the right, the slot never given back.
        // The editor shut for it: open, its content holds it wider than
        // the window leaves the card room to grow into.
        let editorOpen = app.editorItem?.isCollapsed == false
        app.editorItem?.isCollapsed = true
        await rightSlotDrags("a container's detail")
        if editorOpen { app.editorItem?.isCollapsed = false }
        let closeButton = await eventually(3) {
            self.app.diffItem.flatMap { Self.accessibilityElement("rightPane.close", in: $0.viewController.view) } != nil
        }
        check("the right pane has its ×", closeButton)
        app.closeRightPane()
        check(
            "its × closes the slot, the container's tab and what it followed",
            await eventually(3) { self.app.diffItem?.isCollapsed == true }
                && !app.rightPane.containerOpened && panel.picked == nil && app.rightPane.mode == .changes,
            "mode \(app.rightPane.mode), opened \(app.rightPane.containerOpened), picked \(panel.picked ?? "nil")")
        check("closing the pane closes what it followed", await eventually(3) { fake.openStreams == base }, fake.streams)
    }

    /// The panel by keyboard (DOCK-U4): rows walked, opened and folded, the
    /// row's menu and the page's letters for its verbs — a verb's row busy
    /// while it runs, one it can't do said with a × to dismiss it. The keys
    /// go to the sidebar's own handler, as its key view hands them over.
    func dockerPanelKeyChecks(_ fake: FakeDockerEngine, web: String) async {
        let docker = DockerModel.shared
        let panel = app.dockerPanel
        let base = fake.openStreams
        func key(_ characters: String, _ code: UInt16 = 0) -> NSEvent? {
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                context: nil, characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
        }
        func press(_ characters: String, _ code: UInt16 = 0) -> Bool { key(characters, code).map { app.sidebarKey($0) } == true }
        let tag = DockerPageModel.projectTag("ot-shop")
        panel.keyRow = nil
        app.focusColumn(.sidebar)
        check("the panel takes the keyboard as the sidebar's", await eventually(3) { self.app.focusedColumn == .sidebar }, "\(app.focusedColumn)")
        check("↓ stands on the first row, the checkout's project", press("j") && panel.keyRow == tag, panel.keyRow ?? "nil")
        let first = panel.here.first?.containers.first?.Id
        check("↓ again on its first container", press("", 125) && panel.keyRow == first, panel.keyRow ?? "nil")
        _ = press("k")
        check("↑ back", panel.keyRow == tag)
        check("← folds the project", press("", 123) && panel.collapsed.contains(tag))
        check("and its containers are no rows then", !panel.keyRows(showAll: false).contains(web))
        check("→ unfolds it", press("", 124) && !panel.collapsed.contains(tag))

        // The web container's row: its menu, and its verbs by the page's letters.
        panel.keyRow = web
        var titles: [String] = []
        app.sidebarMenuRecorder = {
            titles = $0; return true
        }
        _ = press("m")
        app.sidebarMenuRecorder = nil
        check("m opens the row's menu, its right click's", titles.contains("Restart") && titles.contains("Shell in a Tab"), "\(titles)")
        check("s stops it, as on the page", press("s"))
        check("its row busy while the engine works", panel.busy.contains(web) || docker.container(web)?.state == .exited)
        check("stopped", await eventually(5) { docker.container(web)?.state == .exited && panel.busy.isEmpty })
        check("e on a stopped one says why", press("e") && panel.error == "It isn't running.", panel.error ?? "nothing said")
        let dismiss = await eventually(3) {
            self.app.sidebarItem.flatMap { Self.accessibilityElement("docker.panel.error.dismiss", in: $0.viewController.view) } != nil
        }
        check("with a × to dismiss it", dismiss)
        panel.error = nil
        _ = press("s")
        check("s starts it again", await eventually(5) { docker.container(web)?.state == .running && panel.busy.isEmpty })
        check("l opens its logs on the right", press("l") && panel.picked == web && panel.tab == .logs && app.rightPane.mode == .container)
        check("followed there", await eventually(3) { fake.openStreams == base + 1 }, fake.streams)
        panel.keyRow = tag
        check("↩ on the project opens it there instead", press("\r", 36) && panel.pickedProject == "ot-shop" && panel.picked == nil)
        let escaped = press("\u{1b}", 53)
        let back = await eventually(3) { self.app.focusedColumn == .terminal }
        check("Esc gives the keyboard back to the terminal", escaped && back, "\(app.focusedColumn)")
        app.toggleDiff(nil)
        check("the slot closed, nothing followed", await eventually(3) { fake.openStreams == base }, fake.streams)
    }

    /// A container outside the checkout that crashes stays in the panel's
    /// elsewhere a while — red, its exit code, Ask Why in its menu, a × to
    /// let it go — where it used to drop off without a trace (DOCK-U6).
    func dockerPanelFailureChecks(_ fake: FakeDockerEngine, elsewhere: String) async {
        let docker = DockerModel.shared
        let panel = app.dockerPanel
        fake.set(elsewhere, state: .exited, exitCode: 3)
        check(
            "a stray container that crashes stays in the panel", await eventually(5) { panel.failures.shows(elsewhere) && panel.others.contains { $0.Id == elsewhere } },
            "\(panel.others.map(\.name))")
        let said = await eventually(3) {
            self.app.sidebarItem.flatMap { Self.accessibilityElement("docker.panel.failed.ot-elsewhere", in: $0.viewController.view) }?.text.contains("exited (3)") == true
        }
        check("saying how it ended", said)
        check("its menu has Ask Why", docker.container(elsewhere).map { panel.verbs($0).contains { $0.title == "Ask Why" } } == true)
        panel.dismissFailure(elsewhere)
        check("its × lets it go", !panel.others.contains { $0.Id == elsewhere })
        fake.set(elsewhere, state: .running)
        check("running again, it is listed as before", await eventually(5) { panel.others.contains { $0.Id == elsewhere } && !panel.failures.shows(elsewhere) })
    }
}
#endif
