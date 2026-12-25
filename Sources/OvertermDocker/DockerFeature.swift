import Combine
import Foundation

/// Docker's part in the shell under it, set once (`OvertermFeatures`).
package enum DockerFeature {
    package static func install() {
        // Which worktrees have an agent's container: their git takes its options.
        AgentContainers.loadRecords()
        SettingsSchema.entryFieldsStorage["docker.engines"] = DockerEngineSettings.fields
        // A checkout's stack on ports of its own: its saved connections derived there (DB-N5).
        DatabaseModel.portMovesStorage = { checkout in ComposePortStore.databaseMoves(in: checkout) }
        DatabaseModel.portMovesChangedStorage = { ComposePortStore.shared.$overrides.dropFirst().map { _ in () }.eraseToAnyPublisher() }
        // A connection made from a container: its port there now, at each connect.
        DatabaseOrigin.containerResolver = { connection, byPerson in
            try await DockerDatabaseOrigin.address(of: connection, docker: .shared, byPerson: byPerson)
        }
        // The database containers, listed by the Database panel while it shows.
        DatabaseModel.discoveryStorage = { tell in DockerDatabaseDiscovery.follow(.shared, tell) }
        // A Dockerfile's bar in the editor: Build in a Tab, Check (DOCK-N5).
        DockerfileEditor.install()
        // Containers' names under .localhost: follows its setting, off by default.
        Task { @MainActor in DockerDomains.shared.install() }
        KeySheet.pageKeysStorage.append(KeySheet.PageKeys(page: "Docker") { KeySheet.groups(of: DockerKey.self) })
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { $0.hasPrefix("docker_") }, enabled: { $0.dockerAgentAccess },
                unavailable: "Docker isn't available to agents — Settings ▸ Docker.",
                tools: { DockerMCP.tools }, instructions: { _ in DockerMCP.instructions },
                call: { name, arguments, context in try await DockerMCP.call(name, arguments, docker: DockerModel.shared, pane: context.pane) }))
    }
}
