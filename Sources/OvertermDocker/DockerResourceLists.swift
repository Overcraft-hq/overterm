import CoreGraphics
import Foundation

/// What the page's other lists show of what the model holds: each
/// section's own filter applied (DOCK-U2), and the sentence a list says
/// when it shows nothing. Pure.
package enum DockerResourceLists {
    package static func builds(_ builds: [DockerBuildRecord], filter: String) -> [DockerBuildRecord] {
        guard !filter.isEmpty else { return builds }
        return builds.filter { DockerPageModel.appleMatches(filter, [$0.name, $0.ref, $0.status]) }
    }

    package static func models(_ models: [RunnerModel], filter: String) -> [RunnerModel] {
        guard !filter.isEmpty else { return models }
        return models.filter { DockerPageModel.appleMatches(filter, [$0.name, $0.reference, $0.summary]) }
    }

    /// What an empty list says: nothing at all (`none`), or nothing the
    /// filter lets through. Nil while it shows something.
    package static func emptySentence(total: Int, shown: Int, filter: String, none: String) -> String? {
        guard shown == 0 else { return nil }
        return total == 0 || filter.isEmpty ? none : nothingMatches(filter)
    }

    /// Every list's line when its filter leaves nothing.
    package static func nothingMatches(_ filter: String) -> String { "Nothing matches “\(filter)”." }
}

// MARK: Images, volumes, networks as tables (DOCK-U3)

/// An image's row: the image and who uses it.
package struct DockerImageTableRow: ResourceTableRow {
    package var image: ImageSummary
    package var users: [String]
    package var id: String { image.Id }
    package var height: CGFloat { ResourceListMetrics.tallRowHeight }
}

/// A volume's row: the volume and what mounts it.
package struct DockerVolumeTableRow: ResourceTableRow {
    package var volume: VolumeSummary
    package var users: [String]
    package var id: String { volume.Name }
    package var height: CGFloat { ResourceListMetrics.tallRowHeight }
}

/// A network's row: the network and what is on it.
package struct DockerNetworkTableRow: ResourceTableRow {
    package var network: NetworkSummary
    package var members: [String]
    package var id: String { network.Id }
    package var height: CGFloat { ResourceListMetrics.tallRowHeight }
}

extension DockerResourceLists {
    /// The images', volumes' and networks' columns: a click on a title
    /// sorts by it, again the other way. Narrow enough to stand beside the
    /// detail: the last is right-aligned, so what overflows is its words.
    package static let imageColumns = [
        ResourceColumn(id: "name", title: "Image", width: 320, minWidth: 160),
        ResourceColumn(id: "users", title: "Used By", width: 130, minWidth: 70, help: "The containers made from it"),
        ResourceColumn(id: "size", title: "Size", width: 90, minWidth: 60, numeric: true),
        ResourceColumn(id: "created", title: "Created", width: 120, minWidth: 70, numeric: true),
    ]
    package static let volumeColumns = [
        ResourceColumn(id: "name", title: "Volume", width: 230, minWidth: 160),
        ResourceColumn(id: "users", title: "Used By", width: 115, minWidth: 70, help: "The containers mounting it"),
        ResourceColumn(id: "size", title: "Size", width: 85, minWidth: 60, numeric: true),
        ResourceColumn(id: "created", title: "Created", width: 175, minWidth: 70, numeric: true),
    ]
    package static let networkColumns = [
        ResourceColumn(id: "name", title: "Network", width: 215, minWidth: 160),
        ResourceColumn(id: "users", title: "Containers", width: 115, minWidth: 70),
        ResourceColumn(id: "subnet", title: "Subnet", width: 115, minWidth: 70),
        ResourceColumn(id: "created", title: "Created", width: 175, minWidth: 70, numeric: true),
    ]

    /// The images the filter lets through, in `sort`'s order — nil, the
    /// model's (by name, untagged last).
    package static func images(
        _ images: [ImageSummary], users: (ImageSummary) -> [ContainerSummary], filter: DockerFilter, sort: ResourceSort?
    ) -> [DockerImageTableRow] {
        let rows = images.compactMap { image -> DockerImageTableRow? in
            let using = users(image)
            return filter.matches(image, users: using) ? DockerImageTableRow(image: image, users: using.map(\.name)) : nil
        }
        guard let sort else { return rows }
        switch sort.column {
        case "users": return sort.sorted(rows) { $0.users.count }
        case "size": return sort.sorted(rows) { $0.image.Size }
        case "created": return sort.sorted(rows) { $0.image.Created }
        default: return sort.sorted(rows) { $0.image.tags.first?.lowercased() }
        }
    }

    package static func volumes(
        _ volumes: [VolumeSummary], users: (VolumeSummary) -> [ContainerSummary], filter: DockerFilter, sort: ResourceSort?
    ) -> [DockerVolumeTableRow] {
        let rows = volumes.compactMap { volume -> DockerVolumeTableRow? in
            let using = users(volume)
            return filter.matches(volume, users: using) ? DockerVolumeTableRow(volume: volume, users: using.map(\.name)) : nil
        }
        guard let sort else { return rows }
        switch sort.column {
        case "users": return sort.sorted(rows) { $0.users.count }
        // Not read yet (`UsageData`): last either way.
        case "size": return sort.sorted(rows) { $0.volume.UsageData?.Size }
        case "created": return sort.sorted(rows) { $0.volume.CreatedAt }
        default: return sort.sorted(rows) { $0.volume.Name.lowercased() }
        }
    }

    package static func networks(
        _ networks: [NetworkSummary], members: (NetworkSummary) -> [ContainerSummary], filter: DockerFilter, sort: ResourceSort?
    ) -> [DockerNetworkTableRow] {
        let rows = networks.compactMap { network -> DockerNetworkTableRow? in
            let on = members(network)
            return filter.matches(network, members: on) ? DockerNetworkTableRow(network: network, members: on.map(\.name)) : nil
        }
        guard let sort else { return rows }
        switch sort.column {
        case "users": return sort.sorted(rows) { $0.members.count }
        case "subnet": return sort.sorted(rows) { $0.network.subnet }
        case "created": return sort.sorted(rows) { $0.network.Created }
        default: return sort.sorted(rows) { $0.network.Name.lowercased() }
        }
    }

    /// "web, db", or "web, db +3" past two; `none` for nothing.
    package static func users(_ names: [String], none: String = "unused") -> String {
        switch names.count {
        case 0: none
        case 1, 2: names.joined(separator: ", ")
        default: names.prefix(2).joined(separator: ", ") + " +\(names.count - 2)"
        }
    }
}
