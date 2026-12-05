import SwiftUI

/// The graph in the right-hand slot, of the vault the window's Notes panel
/// shows — the app's, or a checkout's docs (NOTE-N10).
package struct NotesGraphHost: View {
    @ObservedObject package var choice: NotesVaultChoice
    @ObservedObject package var theme: ChromeTheme
    package let open: (URL) -> Void

    package init(choice: NotesVaultChoice, theme: ChromeTheme, open: @escaping (URL) -> Void) {
        self._choice = ObservedObject(wrappedValue: choice)
        self._theme = ObservedObject(wrappedValue: theme)
        self.open = open
    }

    package var body: some View {
        NotesGraphView(model: choice.model, theme: theme, open: open)
            .id(ObjectIdentifier(choice.model))
    }
}
