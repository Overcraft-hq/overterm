import Foundation

/// A list as words (CON-G2): the shown columns' titles, then each shown
/// row's cells as the list draws them — masked where it masks, an age as
/// it reads now — in the list's order. What Copy Rows and Export List give
/// on every page that lists resources. Pure.
package struct ResourceListText: Equatable, Sendable {
    package var columns: [String]
    package var ids: [String]
    package var rows: [[String]]

    package init(columns: [String], ids: [String] = [], rows: [[String]]) {
        self.columns = columns
        self.ids = ids.count == rows.count ? ids : rows.indices.map(String.init)
        self.rows = rows
    }

    /// The rows of `ids` the list shows, in its order; every shown row
    /// when `ids` is nil or names none of them.
    package func picked(_ ids: Set<String>?) -> [[String]] {
        guard let ids, self.ids.contains(where: ids.contains) else { return rows }
        return zip(self.ids, rows).filter { ids.contains($0.0) }.map(\.1)
    }

    /// As `format` — CSV, or TSV for a spreadsheet's paste — every cell
    /// inert (`ListExport`).
    package func text(_ format: ResultExport.Format, ids: Set<String>? = nil) -> String {
        ListExport.text(format, columns: columns, rows: picked(ids))
    }
}

/// What a page hands its `ResourceTable` for the rows' menu: Copy Row(s)
/// as TSV and as CSV, then Export List as CSV… — the same three verbs,
/// worded the same, on Docker's, Kubernetes' and Activity's lists.
package struct ResourceListExport {
    /// The list as it shows now (`ResourceListText`), asked only when a
    /// verb is picked.
    package let list: @MainActor () -> ResourceListText
    /// The file Export List offers to write.
    package let fileName: @MainActor () -> String
    package let copy: @MainActor (String) -> Void
    /// The save panel, and the write: the page's (a test run's folder, no panel).
    package let save: @MainActor (_ name: String, _ text: String) -> Void
    /// Why there is nothing to export now; nil when there is.
    package var unavailable: @MainActor () -> String? = { nil }

    package init(
        list: @escaping @MainActor () -> ResourceListText, fileName: @escaping @MainActor () -> String, copy: @escaping @MainActor (String) -> Void,
        save: @escaping @MainActor (String, String) -> Void, unavailable: @escaping @MainActor () -> String? = { nil }
    ) {
        self.list = list
        self.fileName = fileName
        self.copy = copy
        self.save = save
        self.unavailable = unavailable
    }

    package static let csvTitle = "Export List as CSV…"

    package static func copyTitle(_ format: ResultExport.Format, count: Int) -> String {
        (count == 1 ? "Copy Row as " : "Copy Rows as ") + (format == .csv ? "CSV" : "TSV")
    }

    /// Copy Rows as `format`: `ids`' rows the list shows, else every one it shows.
    @MainActor @discardableResult
    package func copyRows(_ format: ResultExport.Format, ids: Set<String>? = nil) -> String? {
        guard unavailable() == nil else { return nil }
        let text = list().text(format, ids: ids)
        copy(text)
        return text
    }

    /// The whole list as CSV, to the file the person picks.
    @MainActor @discardableResult
    package func exportCSV() -> String? {
        guard unavailable() == nil else { return nil }
        let text = list().text(.csv)
        save(fileName(), text)
        return text
    }

    /// The three verbs for the rows a menu is about.
    @MainActor
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        let why = unavailable()
        return [
            ResourceVerb(title: Self.copyTitle(.tsv, count: ids.count), symbol: "tablecells", unavailable: why, group: 90) {
                copyRows(.tsv, ids: ids)
            },
            ResourceVerb(title: Self.copyTitle(.csv, count: ids.count), symbol: "tablecells", unavailable: why, group: 90) {
                copyRows(.csv, ids: ids)
            },
            ResourceVerb(title: Self.csvTitle, symbol: "square.and.arrow.up", unavailable: why, group: 90) { exportCSV() },
        ]
    }

    /// A file name of words a folder takes: `docker-containers.csv`.
    package static func fileName(_ parts: [String]) -> String {
        let name = parts.filter { !$0.isEmpty }.joined(separator: "-")
        let safe = name.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) || "-_.".unicodeScalars.contains($0) ? Character($0) : "_" }
        return String(safe).trimmingCharacters(in: CharacterSet(charactersIn: ".")) + ".csv"
    }
}
