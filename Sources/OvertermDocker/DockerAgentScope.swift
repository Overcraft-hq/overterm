import Foundation

/// Whose a container or a compose project is, to the agent asking about
/// it (MCP-G5): its pane's checkout's — Compose ran in the checkout or
/// below it, or a compose file of it is there (`ComposeProjects.projects`'
/// rule) —, another folder's, or no compose project's at all, which nothing
/// ties to the checkout. An agent's list says it on every line, and a
/// write on one that isn't the checkout's says so in its confirmation's
/// title. Whether another checkout's reads are cut down too is the owner's
/// call (issue #92); today they read as the checkout's own do. Pure.
package enum DockerAgentScope: Equatable, Sendable {
    case here
    /// Compose ran elsewhere: the folder it ran in, as its label says it.
    case elsewhere(String)
    /// No compose label says where it came from.
    case unlabelled

    /// `checkout`: a real path (`FileTreeModel.realPath`).
    package static func of(_ container: ContainerSummary, checkout: String) -> DockerAgentScope {
        guard let folder = container.composeWorkingDir else { return .unlabelled }
        let files = container.labels["com.docker.compose.project.config_files"]?.split(separator: ",").map(String.init) ?? []
        return of(workingDir: folder, configFiles: files, checkout: checkout)
    }

    /// `checkout`: a real path (`FileTreeModel.realPath`).
    package static func of(_ project: ComposeProject, checkout: String) -> DockerAgentScope {
        guard let folder = project.workingDir, !folder.isEmpty else { return .unlabelled }
        return of(workingDir: folder, configFiles: project.configFiles, checkout: checkout)
    }

    package static func of(workingDir: String, configFiles: [String], checkout: String) -> DockerAgentScope {
        // `/` holds everything: no checkout is that.
        guard checkout.count > 1 else { return .elsewhere(workingDir) }
        let folder = checkout.hasSuffix("/") ? String(checkout.dropLast()) : checkout
        func inside(_ path: String) -> Bool { path == folder || path.hasPrefix(folder + "/") }
        return inside(workingDir) || configFiles.contains(where: inside) ? .here : .elsewhere(workingDir)
    }

    /// What a line of the agent's list adds.
    package var listed: String {
        switch self {
        case .here: "this checkout's"
        case .elsewhere(let folder): "another checkout's (\(folder))"
        case .unlabelled: "not from this checkout (no compose project)"
        }
    }

    /// What a confirmation's title adds; nil for the checkout's own.
    package var titleNote: String? {
        switch self {
        case .here: nil
        case .elsewhere(let folder): " — another checkout's (\(Self.name(of: folder)))"
        case .unlabelled: " — not from the agent's checkout"
        }
    }

    /// A folder as a title names it: its last part, every character
    /// visible — a label is anybody's text.
    private static func name(of folder: String) -> String {
        let trimmed = folder.hasSuffix("/") ? String(folder.dropLast()) : folder
        return VisibleText.displayed(trimmed.split(separator: "/").last.map(String.init) ?? folder)
    }
}
