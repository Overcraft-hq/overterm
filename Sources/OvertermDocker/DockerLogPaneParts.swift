import SwiftUI

/// What a Docker log tab gets from whoever shows it — the page, or the
/// panel's container or project in the right slot (DOCK-U1): its options
/// kept for the window, Save As through the page's save panel, ⌘F's bump
/// to its filter. Left out, the pane keeps its own options and offers no
/// Save As.
package struct DockerLogPaneParts {
    package var options: Binding<LogViewOptions>?
    /// A suggested file name and the lines shown, to save.
    package var save: ((String, String) -> Void)?
    package var focusFilter: Int

    package init(options: Binding<LogViewOptions>? = nil, save: ((String, String) -> Void)? = nil, focusFilter: Int = 0) {
        self.options = options
        self.save = save
        self.focusFilter = focusFilter
    }
}
