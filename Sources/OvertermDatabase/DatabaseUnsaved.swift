import Foundation

/// Connections of this run only: connected to without being saved. The
/// connection and its password are in memory (`runSecrets`), never in
/// `connections.json`, the keychain, the history's or the saved queries'
/// file or the editor's session; its console is a file of the run's own
/// folder, gone at quit. Agents don't see one until it is saved: their
/// tools list the store's.
extension DatabaseModel {
    /// The panel's section of them.
    package static let unsavedTitle = "Not Saved"

    package func isUnsaved(_ id: UUID) -> Bool { unsaved.contains { $0.id == id } }

    /// Whose secrets a connection's session reads.
    package func secrets(for id: UUID) -> DatabaseSecrets { runOnly.contains(id) ? runSecrets : store.secrets }

    /// A connection of this run; `origin`: the found database it is of.
    @discardableResult
    package func addUnsaved(_ connection: DatabaseConnection, password: String?, origin: String? = nil) -> DatabaseConnection {
        // The same server, user and database again: the one there is.
        if let known = unsaved.first(where: {
            $0.user == connection.user && $0.database == connection.database && $0.kind == connection.kind
                && ($0.origin?.isSame(as: connection.origin) == true
                    || ($0.isSameServer(as: connection) && !$0.isFromElsewhere(than: connection.origin)))
        }) {
            runSecrets.set(password, .password, for: known.id)
            if let origin { unsavedOrigins[known.id] = origin }
            return known
        }
        runOnly.insert(connection.id)
        runSecrets.set(password, .password, for: connection.id)
        if let origin { unsavedOrigins[connection.id] = origin }
        unsaved.append(connection)
        return connection
    }

    /// Its password, for Save…'s form.
    package func unsavedPassword(_ connection: DatabaseConnection) -> String? { runSecrets.value(.password, for: connection.id) }

    /// Saved (the form wrote it to the store): from now on a connection as
    /// any other, what it ran and its saved queries kept. Where its
    /// console's file went, when it had one.
    @discardableResult
    package func keep(_ saved: DatabaseConnection) -> (from: URL, to: URL)? {
        guard isUnsaved(saved.id) else { return nil }
        let before = unsaved.first { $0.id == saved.id }
        runOnly.remove(saved.id)
        unsaved.removeAll { $0.id == saved.id }
        unsavedOrigins[saved.id] = nil
        runSecrets.set(nil, .password, for: saved.id)
        sessions[saved.id]?.secrets = store.secrets
        sessions[saved.id]?.unsaved = false
        historyFile.write(keptHistory)
        if self.saved.contains(where: { $0.connection == saved.id }) { writeSaved() }
        // The files it ran on, remembered as any connection's.
        let files = runAttachments.filter { $0.value == saved.id }.map(\.key)
        for file in files { attach(URL(fileURLWithPath: file), to: saved.id) }
        guard let before else { return nil }
        let old = consoleFile(for: before, in: AppEnvironment.runConsolesDirectory)
        guard FileManager.default.fileExists(atPath: old.path) else { return nil }
        let new = consoleFile(for: saved, in: Self.consolesDirectory)
        do {
            try FileManager.default.createDirectory(at: Self.consolesDirectory, withIntermediateDirectories: true)
            try FileManager.default.moveItem(at: old, to: new)
        } catch {
            return nil
        }
        attach(old, to: nil)
        attach(new, to: saved.id)
        return (old, new)
    }

    /// Let go: disconnected, and nothing of it left. Its console's file, gone.
    @discardableResult
    package func forget(_ connection: DatabaseConnection) -> URL? {
        guard isUnsaved(connection.id) else { return nil }
        disconnect(connection)
        sessions[connection.id] = nil
        // `runOnly` keeps its id: a statement still answering is not kept either.
        unsaved.removeAll { $0.id == connection.id }
        unsavedOrigins[connection.id] = nil
        runSecrets.set(nil, .password, for: connection.id)
        dropRunRecords(of: connection.id)
        runAttachments = runAttachments.filter { $0.value != connection.id }
        let file = consoleFile(for: connection, in: AppEnvironment.runConsolesDirectory)
        try? FileManager.default.removeItem(at: file)
        return file
    }

    /// Whether a file is a console of this run only: the editor's session
    /// leaves it out.
    package static func isRunConsole(_ file: URL?) -> Bool {
        guard let file, file.isFileURL else { return false }
        return DatabaseCheckouts.key(file.deletingLastPathComponent().path) == DatabaseCheckouts.key(AppEnvironment.runConsolesDirectory.path)
    }

    /// At quit: the run's consoles.
    package static func removeRunConsoles() {
        try? FileManager.default.removeItem(at: AppEnvironment.runConsolesDirectory)
    }
}
