import Foundation

/// What a compose project's Down says of its volumes (DOCK-G4): each by
/// name and size, staying — or, for Down and Remove Volumes (`down -v`),
/// going with their data. Pure.
package enum ComposeDown {
    /// The project's volumes, as Compose labels them, largest first.
    package static func volumes(of project: String, in volumes: [VolumeSummary]) -> [VolumeSummary] {
        volumes.filter { $0.composeProject == project }
            .sorted { ($0.UsageData?.Size ?? -1, $1.Name) > ($1.UsageData?.Size ?? -1, $0.Name) }
    }

    /// `name (12 MB)`, the size when the engine said one.
    package static func line(_ volume: VolumeSummary) -> String {
        guard let size = volume.UsageData?.Size, size >= 0 else { return volume.shortName }
        return "\(volume.shortName) (\(DockerBytes.string(size)))"
    }

    /// The question's detail. `listed`: whether the engine's volumes have
    /// been read — before, they can't be named.
    package static func detail(removingVolumes: Bool, volumes: [VolumeSummary], listed: Bool) -> String {
        let named = volumes.map(line).joined(separator: ", ")
        let head = "docker compose down stops and removes its containers and networks, in a terminal tab."
        guard removingVolumes else {
            if volumes.isEmpty { return head + " Its volumes stay." }
            return head + " Its volumes stay: \(named)."
        }
        let going = " With -v its volumes go too, and their data with them"
        if volumes.isEmpty { return head + going + (listed ? ": it has none named." : " — named and anonymous.") }
        return head + going + ": \(named)."
    }
}
