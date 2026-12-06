import Foundation

/// What a mount's row offers (DOCK-G8): its path or volume copied; a bind
/// mount's host folder in Finder or Files, only on an engine on this Mac —
/// a remote engine's paths are another machine's; a named volume on the
/// Volumes section. Pure.
package enum DockerMountPlace {
    package struct Offer: Equatable, Sendable {
        /// What Copy copies: the host path, else the volume's name.
        package var copy: String
        /// A bind mount's folder on this Mac.
        package var local: URL?
        /// A named volume, for Show Volume.
        package var volume: String?
    }

    package static func offer(_ mount: DockerMountPoint, remote: Bool) -> Offer {
        let type = mount.Type?.lowercased()
        let volume = type == "volume" ? mount.Name.flatMap { $0.isEmpty ? nil : $0 } : nil
        var local: URL?
        if type == "bind", !remote, let source = mount.Source, source.hasPrefix("/") { local = URL(fileURLWithPath: source) }
        return Offer(copy: mount.Source.flatMap { $0.isEmpty ? nil : $0 } ?? mount.Name ?? mount.Destination, local: local, volume: volume)
    }
}
