import AppKit

/// Which panes' copies are Overterm's own secrets (`PasteboardMarks`).
extension TerminalWindowController {
    /// ⌘L's scrub rules (`askSelection`): a pane that printed Terraform's
    /// secrets, one pinned to a cluster (or whose pin was lost), a pod's
    /// or a Kubernetes tab's — what is copied there is marked as one of
    /// Overterm's secrets, never kept by its clipboard history.
    package func copiesAreSensitive(from pane: TerminalView) -> Bool {
        if pane.kubePin != nil || pane.kubePinLost != nil || terraformSensitive(pane) { return true }
        guard let tab = tab(containing: pane) else { return false }
        return tab.kind == .pod || tab.kind == .kubernetes
    }
}
