import AppKit

// MARK: Activity → a port's owner on its own page (FLOW-U7)

extension TerminalWindowController {
    /// A Listening row's owner shown where it lives: a container selected
    /// on the Docker page, Kubernetes' Forwards section, a tunnel's
    /// connection in the Database panel. Navigation only — nothing is
    /// asked, nothing changes; a page that is off says so with a beep.
    package func showActivityPortOwner(_ owner: ActivityPortOwner) {
        switch owner {
        case .container(let name, _):
            guard Settings.shared.dockerEnabled else { return NSSound.beep() }
            revealOnDockerPage(DockerModel.shared.container(name)?.Id ?? name)
        case .forward:
            guard Settings.shared.kubernetesEnabled else { return NSSound.beep() }
            showKubernetesForwards()
        case .tunnel(let name):
            guard Settings.shared.databaseEnabled else { return NSSound.beep() }
            showDatabaseConnection(named: name)
        default:
            NSSound.beep()
        }
    }

    /// The Database panel with the named connection's row under the
    /// keyboard: its filter cleared, the sidebar open on it.
    package func showDatabaseConnection(named name: String) {
        let model = DatabaseModel.shared
        showDatabase(nil)
        guard let connection = model.store.connections.first(where: { $0.name == name }) else { return }
        showDatabaseConnection(connection.id)
    }

    /// The Database panel, its keyboard on the connection `id`.
    package func showDatabaseConnection(_ id: UUID) {
        let model = DatabaseModel.shared
        showDatabase(nil)
        guard model.store.connections.contains(where: { $0.id == id }) else { return }
        model.filter = ""
        model.keyRow = id.uuidString
    }
}
