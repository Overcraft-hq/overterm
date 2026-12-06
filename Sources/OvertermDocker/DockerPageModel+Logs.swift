import Foundation

/// A detail's log tab, as Kubernetes' pods have theirs (DOCK-U1): Save As
/// through the page's save panel, ⌘F to its filter.
extension DockerPageModel {
    /// Whether a log shows in the detail now: a container's Logs tab, or a
    /// project's.
    package var showsLog: Bool {
        guard visible, showDetail, section == .containers else { return false }
        if detailed != nil { return detailTab == .logs }
        if let project = detailedProject { return !project.planned && projectTab == .logs }
        return false
    }

    /// ⌘ and a key while the page shows: ⌘F with a log in the detail is its
    /// filter's (`/` is the list's). Anything else is the menus'.
    package func commandPress(_ characters: String) -> Bool {
        guard characters == "f", showsLog else { return false }
        focusLogFilter += 1
        return true
    }

    /// Save As… for a log: the lines shown, under the name the detail
    /// suggests, where the person says (the window's save panel, or a test
    /// run's own folder — `saveList`).
    package func saveLogs(_ name: String, _ text: String) {
        saveList?(name, text)
    }
}
