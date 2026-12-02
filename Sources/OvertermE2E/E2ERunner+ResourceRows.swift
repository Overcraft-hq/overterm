#if E2E
import AppKit
import Foundation

/// What VoiceOver hears of a resource list (A11Y-G3): each row's label as
/// the shared table set it on the row's view — Docker's containers list,
/// Kubernetes' lists.
extension E2ERunner {
    /// The labels of the rows with a view in the table `identifier`, in
    /// their order; empty when the table isn't on screen.
    package func resourceRowLabels(_ identifier: String) -> [String] {
        guard let table = Self.find(NSTableView.self, in: window.contentView, where: { $0.accessibilityIdentifier() == identifier }) else {
            return []
        }
        return (0..<table.numberOfRows).compactMap { table.rowView(atRow: $0, makeIfNecessary: false)?.accessibilityLabel() }
    }
}
#endif
