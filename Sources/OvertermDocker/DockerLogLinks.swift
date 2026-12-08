import Foundation

/// Where a container's or a compose project's log lines' `file:line`s are
/// looked for (FLOW-G9): its compose working folder — a label anybody
/// sets, so only where it is inside a git checkout — and the
/// folders bound into it, container path → this Mac's.
extension ContainerSummary {
    package var logLinks: LogLinkPlace {
        LogLinkPlace(checkout: composeWorkingDir, checkoutKnown: false, mounts: Self.boundFolders(Mounts ?? []))
    }

    /// Bind mounts only: a volume's source is the engine's, not this Mac's.
    package static func boundFolders(_ mounts: [DockerMountPoint]) -> [LogLinkPlace.Mount] {
        mounts.compactMap { mount in
            guard mount.`Type`?.lowercased() == "bind", let source = mount.Source, !source.isEmpty else { return nil }
            return LogLinkPlace.Mount(destination: mount.Destination, source: source)
        }
    }
}

extension ComposeProject {
    /// Its working folder, and every service's containers' bound folders.
    package var logLinks: LogLinkPlace {
        let mounts = services.flatMap(\.containers).flatMap { ContainerSummary.boundFolders($0.Mounts ?? []) }
        var seen = Set<String>()
        return LogLinkPlace(checkout: workingDir, checkoutKnown: false, mounts: mounts.filter { seen.insert($0.destination + "\u{0}" + $0.source).inserted })
    }
}
