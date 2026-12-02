import Foundation

/// Activity's list as words (CON-G2): Copy Rows as TSV/CSV and Export List
/// as CSV… from the shared table (`ResourceListExport`). Each cell is the
/// one the list draws (`ActivityCells`) — the command as masked when it
/// was read (`ProcessArguments`, `ActivityText`), never the raw argv,
/// which no row holds —, the name as its row says it; the 15-minute strip
/// is a picture and is left out. A group's own row (a checkout, a tab)
/// isn't a line; a container's is. Pure.
package enum ActivityListExport {
    /// A column of the list that has no words.
    package static let pictures: Set<String> = ["cpu15"]

    package static func text(_ rows: [ActivityListRow], columns: [ResourceColumn]) -> ResourceListText {
        let columns = columns.filter { !pictures.contains($0.id) }
        var ids: [String] = []
        var lines: [[String]] = []
        for row in rows {
            guard let name = name(of: row) else { continue }
            ids.append(row.id)
            lines.append(columns.map { column in column.id == "name" ? name : ActivityCells.plain(row, column.id)?.text ?? "" })
        }
        return ResourceListText(columns: columns.map { $0.title.isEmpty ? $0.id : $0.title }, ids: ids, rows: lines)
    }

    /// A row's name as its row says it; nil for a row that is no line.
    private static func name(of row: ActivityListRow) -> String? {
        switch row {
        case .process(let process): process.name
        case .port(let port): port.kind == .folded ? nil : (ActivityCells.plain(row, "name")?.text ?? port.process)
        case .group(let group): group.kind == .container ? group.title : nil
        }
    }

    /// `activity-processes.csv`, `activity-listening.csv`.
    package static func fileName(_ section: ActivityPageModel.Section) -> String {
        ResourceListExport.fileName(["activity", section.rawValue])
    }
}

extension ActivityPageModel {
    /// The list as it shows now: its section's shown columns and rows.
    package func listText() -> ResourceListText {
        ActivityListExport.text(list.rows.rows, columns: list.columns)
    }

    /// The list's Copy Rows and Export List, for its table.
    package var listExport: ResourceListExport {
        ResourceListExport(
            list: { [weak self] in self?.listText() ?? ResourceListText(columns: [], rows: []) },
            fileName: { [weak self] in ActivityListExport.fileName(self?.section ?? .processes) },
            copy: { [weak self] text in self?.actions.copyText(text) },
            save: { [weak self] name, text in self?.actions.save(name, text) },
            unavailable: { [weak self] in self?.list.rows.rows.isEmpty != false ? "Nothing listed" : nil })
    }
}
