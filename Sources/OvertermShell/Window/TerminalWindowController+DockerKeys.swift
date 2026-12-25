import AppKit

/// The rail's Docker panel by keyboard (DOCK-U4): `DockerPanelKey`'s keys,
/// only while the sidebar has the keyboard — each a row's own click, fold
/// or menu item, never anything of its own.
extension TerminalWindowController {
    @discardableResult
    package func dockerPanelKey(_ key: DockerPanelKey) -> Bool {
        let panel = dockerPanel
        let showAll = Settings.shared.bool("docker.showAllContainers")
        switch key {
        case .up:
            panel.moveKey(by: -1, showAll: showAll)
            return true
        case .down:
            panel.moveKey(by: 1, showAll: showAll)
            return true
        case .help:
            presentDockerPanelKeys()
            return true
        default: break
        }
        guard let row = panel.keyItem(showAll: showAll) else {
            NSSound.beep()
            return true
        }
        switch (key, row) {
        case (.open, .container(let container)): showContainer(container)
        case (.open, .project(let project)): showDockerProject(project)
        case (.open, .testRuns):
            guard let newest = panel.runs.first else { return beepDockerPanel() }
            panel.showRun(newest.id)
        case (.fold, .project(let project)): panel.collapsed.insert(DockerPageModel.projectTag(project.name))
        case (.fold, .container(let container)):
            // A project's container: the project folded, the keyboard on it.
            guard let name = container.composeProject, panel.here.contains(where: { $0.name == name }) else { return beepDockerPanel() }
            let tag = DockerPageModel.projectTag(name)
            panel.collapsed.insert(tag)
            panel.keyRow = tag
        case (.unfold, .project(let project)): panel.collapsed.remove(DockerPageModel.projectTag(project.name))
        case (.logs, .container(let container)):
            panel.tab = .logs
            showContainer(container)
        case (.logs, .project(let project)):
            panel.projectTab = .logs
            showDockerProject(project)
        case (.inspect, .container(let container)):
            panel.tab = .inspect
            showContainer(container)
        case (.files, .container(let container)):
            panel.tab = .files
            showContainer(container)
        case (.menu, _): return dockerPanelMenu(row)
        case (.verb(let pressed), _): return dockerPanelVerb(pressed, on: row)
        default: return beepDockerPanel()
        }
        return true
    }

    private func beepDockerPanel() -> Bool {
        NSSound.beep()
        return true
    }

    /// The verbs a row's right click has: the page's, through the panel.
    private func dockerPanelVerbs(_ row: DockerPanelRow) -> [ResourceVerb] {
        switch row {
        case .container(let container): dockerPanel.verbs(container)
        case .project(let project): dockerPanel.projectVerbs(project)
        case .testRuns: []
        }
    }

    /// A letter: the row's verb named by it, as its menu item does it. One
    /// it can't do says why, in its verb's words (docs/vocabulary.md, rule
    /// 6), on the panel's line, and beeps.
    private func dockerPanelVerb(_ pressed: String, on row: DockerPanelRow) -> Bool {
        guard let verb = dockerPanelVerbs(row).first(where: { $0.key == pressed }), verb.unavailable == nil else {
            switch row {
            case .container(let container):
                // No verb without an inspect that may know it: read, and said over the window.
                if pressed == DockerKey.database.key, dockerPage.needsInspectForDatabase(container) {
                    dockerPage.openInDatabase(container) { [weak self] in self?.dockerPanel.act($0, on: [container]) }
                    return true
                }
                let key = DockerPanelKey.verbKeys.first { $0.key == pressed }
                dockerPanel.error = key.map { dockerPage.keyRefusal($0, among: [container]) } ?? DockerPageModel.noContainerSelected
            case .project(let project):
                dockerPanel.error =
                    dockerPanelVerbs(row).first { $0.key == pressed }?.unavailable.map { "\(project.name): \($0)" }
                    ?? "That key is for a container, not a project."
            case .testRuns:
                dockerPanel.error = "Test runs are on the Docker page: ↩ shows them there."
            }
            return beepDockerPanel()
        }
        verb.perform()
        return true
    }

    /// `m` (⇧F10): the row's menu — its right click's — at the row.
    private func dockerPanelMenu(_ row: DockerPanelRow) -> Bool {
        let verbs = dockerPanelVerbs(row)
        guard !verbs.isEmpty else { return sidebarRowMenu(nil) }
        if let recorder = sidebarMenuRecorder { return recorder(verbs.map(\.title)) }
        let menu = NSMenu()
        menu.autoenablesItems = false
        for item in ResourceVerbMenuItem.items(verbs) { menu.addItem(item) }
        if let anchor = dockerPanel.keyAnchor.view, anchor.window != nil {
            menu.popUp(positioning: nil, at: NSPoint(x: 24, y: anchor.bounds.maxY), in: anchor)
        } else if let view = sidebarKeyTarget?() {
            menu.popUp(positioning: nil, at: NSPoint(x: 24, y: view.bounds.maxY - 24), in: view)
        }
        return true
    }

    /// `?`: the panel's keys.
    package func presentDockerPanelKeys() {
        let rows = DockerPanelKey.sheet.map { KeySheetRow(key: $0.key, title: $0.title) } + [KeySheetRow(key: "Esc", title: "Back to the terminal")]
        presentKeySheet(title: "Keys in Docker's panel", groups: [KeySheetGroup(title: KeySheet.listGroup, rows: rows)], identifier: "keysHere.dockerPanel")
    }
}
