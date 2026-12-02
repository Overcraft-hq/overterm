import Foundation

/// The containers list as words (CON-G2): Copy Rows as TSV/CSV and Export
/// List as CSV… from the shared table (`ResourceListExport`), the columns
/// a row shows — never its command, its environment or its labels.
extension DockerPageModel {
    package nonisolated static let listColumns = ["Name", "Project", "Image", "State", "Status", "Ports", "CPU", "Memory"]

    /// The containers the filter shows, in the list's order, a line each.
    package func listText() -> ResourceListText {
        var ids: [String] = []
        var rows: [[String]] = []
        for group in groups {
            for container in group.containers {
                ids.append(container.Id)
                rows.append(Self.cells(container, project: group.project?.name ?? "", usage: usage(of: container)))
            }
        }
        return ResourceListText(columns: Self.listColumns, ids: ids, rows: rows)
    }

    /// A container's cells as its row draws them. Pure.
    package nonisolated static func cells(_ container: ContainerSummary, project: String, usage: DockerUsage?) -> [String] {
        let reads = container.state.hasStats
        return [
            container.name, project, container.Image, container.State, container.Status,
            PublishedPort.of(container.Ports ?? []).map(\.label).joined(separator: " "),
            reads ? usage?.cpuLabel ?? "—" : "", reads ? usage?.memoryLabel ?? "—" : "",
        ]
    }

    /// The list's Copy Rows and Export List, for its table.
    package var listExport: ResourceListExport {
        ResourceListExport(
            list: { [weak self] in self?.listText() ?? ResourceListText(columns: Self.listColumns, rows: []) },
            fileName: { ResourceListExport.fileName(["docker", "containers"]) },
            copy: { [weak self] text in self?.actions?.copy(text) },
            save: { [weak self] name, text in self?.saveList?(name, text) },
            unavailable: { [weak self] in self?.groups.isEmpty != false ? "No containers listed" : nil })
    }
}
