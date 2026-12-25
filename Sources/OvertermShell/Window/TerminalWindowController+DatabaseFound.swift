import AppKit

/// What a row of the Database panel's Found Here does, and the connections
/// of this run only: Docker's Open in Database, with its refusals and next
/// steps, from the container the row was found by.
extension TerminalWindowController {
    /// ↩, and a click: the form, filled in — or why not.
    package func openFoundDatabase(_ found: FoundDatabase) {
        guard let container = DockerModel.shared.container(found.id) else { return NSSound.beep() }
        dockerPage.openInDatabase(container)
    }

    /// Connect Without Saving: the same guess, opened for this run alone. A
    /// connection saved for the same server, user and database is opened instead.
    package func connectFoundDatabase(_ found: FoundDatabase) {
        guard let container = DockerModel.shared.container(found.id) else { return NSSound.beep() }
        dockerPage.openInDatabase(
            container,
            then: { [weak self] guess in
                let model = DatabaseModel.shared
                self?.showOpenedDatabase(
                    model.store.saved(like: guess.connection) ?? model.addUnsaved(guess.connection, password: guess.password, origin: found.id))
            })
    }

    /// Save…: the form as the connection is, its password in it; its open
    /// session and console go on.
    package func saveUnsavedDatabase(_ connection: DatabaseConnection) {
        let model = DatabaseModel.shared
        presentSheet { [weak self] close in
            DatabaseConnectionForm(
                connection: model.located(connection), isNew: true, store: model.store,
                done: { saved in
                    close()
                    guard let saved else { return }
                    let moved = model.keep(saved)
                    for window in WindowList.controllers {
                        if let moved { window.editor?.filesMoved(from: moved.from, to: moved.to) }
                        for buffer in window.editor?.buffers ?? [] {
                            guard let console = buffer.sqlConsole, console.connection?.id == saved.id else { continue }
                            if let moved { console.moved(from: moved.from, to: moved.to) }
                            // Changed in the form: the old one's session is closed.
                            if console.connection != saved { console.use(saved) }
                        }
                    }
                    self?.showOpenedDatabase(saved)
                }, suggestedPassword: model.unsavedPassword(connection) ?? "")
        }
    }

    package func forgetUnsavedDatabase(_ connection: DatabaseConnection) {
        guard let window else { return }
        WriteConfirmation(
            title: "Forget “\(connection.name)”?", scope: connection.name,
            detail: "It was never saved: its password, its console and what it ran go with it. The database itself isn't touched.", button: "Forget",
            destroys: true
        ).present(on: window) { _ in
            guard let console = DatabaseModel.shared.forget(connection) else { return }
            for window in WindowList.controllers {
                window.editor?.filesRemoved(at: console)
                for buffer in window.editor?.buffers ?? [] where buffer.sqlConsole?.connection?.id == connection.id { buffer.sqlConsole?.use(nil) }
            }
        }
    }
}
