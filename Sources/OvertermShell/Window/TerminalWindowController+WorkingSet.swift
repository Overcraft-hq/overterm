import AppKit

// MARK: A checkout's working set (FLOW-N5, a first slice)

extension TerminalWindowController {
    /// The selected tab's checkout.
    private var workingSetCheckout: URL? { store.selected?.checkoutSource?.root ?? diff.root }

    /// File ▸ Remember This Checkout's Working Set (⌘K): the selected tab's
    /// browser pages but its private ones, the API environment picked for this checkout's
    /// collection, the database connection the panel's keyboard is on (else
    /// one bound to the checkout), the checkout's compose project — kept in
    /// Overterm's folder, over the one before. Nothing in the checkout.
    @objc package func rememberWorkingSet(_ sender: Any?) {
        guard let checkout = workingSetCheckout else {
            NSSound.beep()
            return alert("No checkout here", "A working set is a checkout's: select a tab in one.")
        }
        // A private page's address is never written to disk.
        let pages = store.selected.flatMap { browserWorkspaces[$0.id]?.pages.filter { !$0.isPrivate }.compactMap(\.url) } ?? []
        let api = apiWorkspace.root.map(WorkingSetStore.key) == WorkingSetStore.key(checkout) ? apiWorkspace.environmentName : nil
        let database = DatabaseModel.shared
        let keyed = database.keyRow.flatMap { $0.split(separator: "/").first.flatMap { UUID(uuidString: String($0)) } }
        let bound = database.bindings.first { $0.value.contains(DatabaseCheckouts.key(checkout.path)) }?.key
        let connection = database.store.connections.first { $0.id == (keyed ?? bound) }
        let project = Settings.shared.dockerEnabled ? DockerModel.shared.projects(in: checkout).first?.name : nil
        let set = WorkingSet(
            checkout: checkout.path, pages: pages, apiEnvironment: api, database: connection?.id, databaseName: connection?.name, composeProject: project)
        guard !set.isEmpty else {
            NSSound.beep()
            return alert(
                "Nothing to remember in \(checkout.lastPathComponent)",
                "Open its pages in the browser, pick its API environment, a database connection or start its compose project, then remember them.")
        }
        WorkingSetStore.shared.remember(set, for: checkout)
        if let recorder = Self.workingSetRecorder { return recorder(set.lines) }
        alert("Remembered \(checkout.lastPathComponent)'s working set", set.lines.joined(separator: "\n"))
    }

    /// File ▸ Restore This Checkout's Working Set… (⌘K): what it puts back
    /// shown first, then the pages opened in the tab's browser, the API
    /// environment picked — its local addresses following the stack's
    /// moved ports as this checkout's own values, never written into the
    /// `.bru` —, the connection shown in Database, the project on the
    /// Docker page. Nothing is started, connected or run.
    @objc package func restoreWorkingSet(_ sender: Any?) {
        guard let checkout = workingSetCheckout, let set = WorkingSetStore.shared.workingSet(for: checkout) else {
            NSSound.beep()
            return alert(
                "No working set for this checkout",
                "File ▸ Remember This Checkout's Working Set keeps its pages, API environment, database connection and compose project.")
        }
        let restore: () -> Void = { [weak self] in self?.restore(set, checkout: checkout) }
        if let answer = Self.workingSetAnswer {
            if answer(set.lines) { restore() }
            return
        }
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = "Restore \(checkout.lastPathComponent)'s working set?"
        alert.informativeText =
            set.lines.joined(separator: "\n")
            + "\n\nPages open, the environment is picked and its local addresses follow the stack's ports here; nothing is started or connected."
        alert.addButton(withTitle: "Restore")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn else { return }
            restore()
        }
    }

    /// A scenario's answer to Restore's question; nil asks.
    package static var workingSetAnswer: ((_ lines: [String]) -> Bool)?
    /// A scenario's record of what Remember kept; nil says it in an alert.
    package static var workingSetRecorder: ((_ lines: [String]) -> Void)?

    private func restore(_ set: WorkingSet, checkout: URL) {
        let tab = store.selected
        if Settings.shared.browserEnabled {
            let open = Set(tab.flatMap { browserWorkspaces[$0.id]?.pages.compactMap { $0.url.flatMap(WorkingSet.kept) } } ?? [])
            for page in set.pages where !open.contains(page) {
                if let url = URL(string: page) { openInBrowser(url, for: tab, newPage: true) }
            }
        }
        if let environment = set.apiEnvironment, Settings.shared.apiEnabled { restoreAPIEnvironment(environment, checkout: checkout) }
        if Settings.shared.databaseEnabled,
            let id = set.databaseConnection(among: DatabaseModel.shared.store.connections.map { (id: $0.id, name: $0.name) })
        {
            showDatabaseConnection(id)
        }
        if let project = set.composeProject, Settings.shared.dockerEnabled { revealOnDockerPage(DockerPageModel.projectTag(project)) }
    }

    /// The environment picked for the checkout's collection, and each of
    /// its plain variables holding a local address on a port the stack
    /// moved given the moved port as this checkout's own value
    /// (`APIEnvironmentOverrides`) — the collection's files untouched.
    private func restoreAPIEnvironment(_ environment: String, checkout: URL) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            let workspace = self.apiWorkspace
            if workspace.root.map(WorkingSetStore.key) != WorkingSetStore.key(checkout) { workspace.setRoot(checkout) }
            await workspace.loadIfNeeded()
            guard let collection = workspace.collection, collection.environments.contains(where: { $0.name == environment }) else { return }
            workspace.environmentName = environment
            guard let file = workspace.environmentFile(environment, in: collection) else { return }
            let moves = Self.workingSetMoves(checkout)
            guard !moves.isEmpty else { return }
            for (name, value) in APIVariables.map(file.variables) where !file.secretNames.contains(name) {
                if let followed = WorkingSet.followed(value, moves: moves) {
                    workspace.overrides.set(followed, name: name, environment: environment, collection: collection.root)
                }
            }
            workspace.reload()
        }
    }

    /// The checkout's compose stack's moved ports, published → here.
    private static func workingSetMoves(_ checkout: URL) -> [Int: Int] {
        var moves: [Int: Int] = [:]
        for project in DockerModel.shared.projects(in: checkout) {
            for move in ComposePortStore.shared.override(of: project)?.moves ?? [] where move.proto == "tcp" { moves[move.from] = move.to }
        }
        return moves
    }
}
