import Foundation

extension ActivityPageModel {
    /// The selected rows and their verbs, as the row menu and the detail have
    /// them (`verbs(for:copy:)`): ⌘K's rows while the page shows (SET-N1) —
    /// Stop, Force Quit and the rest asked through the same sheets. Nil
    /// with nothing selected. `copy` puts lines on the pasteboard.
    package func selectedVerbs(copy: @escaping ([String]) -> Void) -> ResourceSelection? {
        if section == .disk { return disk.selectedVerbs() }
        guard let id = selection.sorted().first else { return nil }
        let said: String
        if let row = content.processes.first(where: { $0.id == id }) {
            said = "\(row.name) (\(row.identity.pid))"
        } else if let port = content.ports.first(where: { $0.id == id }) {
            said = port.kind == .unix ? port.address : "\(port.process) :\(port.port)"
        } else {
            said = "the selected row"
        }
        let verbs = verbs(for: selection, copy: copy)
        guard !verbs.isEmpty else { return nil }
        return ResourceSelection(subject: selection.count > 1 ? "\(selection.count) rows" : said, verbs: verbs)
    }
}
