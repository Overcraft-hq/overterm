import AppKit
import SwiftUI

/// Rename Pane: a name of one's own on a pane's header, instead of what
/// runs in it — "server", "logs" — kept across launches. Asked for in a
/// small popover under the header, which works too where a pane shows none.
@MainActor
package final class PaneRenameModel: ObservableObject {
    @Published package var draft: String
    package let popover = NSPopover()
    private let end: (String?) -> Void

    /// `end`: the name given, empty for none; nil when it was left as it is.
    package init(name: String?, end: @escaping (String?) -> Void) {
        draft = name ?? ""
        self.end = end
    }

    package func commit() { end(draft.trimmingCharacters(in: .whitespacesAndNewlines)) }
    package func cancel() { end(nil) }
}

package struct PaneRenameView: View {
    @ObservedObject package var model: PaneRenameModel
    @ObservedObject package var theme: ChromeTheme
    @FocusState private var focused: Bool

    package var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Rename Pane")
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                .foregroundStyle(theme.text2)
            TextField("Name", text: $model.draft)
                .textFieldStyle(.roundedBorder)
                .font(.system(size: ChromeMetrics.text(12)))
                .frame(width: 200)
                .focused($focused)
                .onSubmit { model.commit() }
                .onExitCommand { model.cancel() }
                .accessibilityIdentifier("pane.rename")
            Text("Empty says what runs there")
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.text3)
        }
        .padding(12)
        .onAppear { focused = true }
    }
}

extension TerminalWindowController {
    /// The names given to `tab`'s panes, in reading order; nil when none is.
    package static func savedPaneNames(_ tab: Tab) -> [String?]? {
        let names = tab.terminals.map(\.givenName)
        return names.contains { $0 != nil } ? names : nil
    }

    /// Panes ▸ Rename Pane…: the pane with the keyboard.
    @objc package func renamePane(_ sender: Any?) {
        guard let pane = store.selected?.terminal else { return NSSound.beep() }
        showPaneRename(for: pane)
    }

    package func setName(_ name: String?, of pane: TerminalView) {
        let name = name.flatMap { $0.isEmpty ? nil : $0 }
        guard pane.givenName != name else { return }
        tab(containing: pane)?.objectWillChange.send()
        pane.givenName = name
    }

    @discardableResult
    package func showPaneRename(for pane: TerminalView) -> PaneRenameModel? {
        guard let theme, let tab = tab(containing: pane), let host = host(of: tab), pane.window != nil else {
            NSSound.beep()
            return nil
        }
        weak var shown: NSPopover?
        let model = PaneRenameModel(name: pane.givenName) { [weak self, weak pane] name in
            shown?.close()
            guard let self, let pane else { return }
            if let name { self.setName(name, of: pane) }
            self.window?.makeFirstResponder(pane)
        }
        shown = model.popover
        model.popover.behavior = .transient
        model.popover.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua)
        model.popover.contentViewController = NSHostingController(rootView: PaneRenameView(model: model, theme: theme))
        // Under the header's name; the host is flipped, its header above the terminal.
        let height = min(SplitHostView.headerHeight, pane.frame.minY)
        let anchor = CGRect(x: pane.frame.minX + 12, y: pane.frame.minY - height, width: 60, height: max(height, 1))
        model.popover.show(relativeTo: anchor, of: host, preferredEdge: .maxY)
        return model
    }

    /// Panes ▸ Split Best Fit: beside a wide pane, under a tall one.
    @objc package func splitPaneBestFit(_ sender: Any?) { splitBestFit(nil) }

    package func splitBestFit(_ source: TerminalView?) {
        guard let tab = tab(containing: source) ?? store.selected else { return }
        let pane = source ?? tab.terminal
        // The room it has in the layout, header and all: zoomed, a pane is as large as the tab.
        let room = host(of: tab).flatMap { host in tab.splits.layout(in: host.bounds).panes.first { $0.0 === pane }?.1.size }
        split(source, .bestFit(for: room ?? pane.frame.size))
    }
}
