import SwiftUI

/// What a rename makes of the name typed: nothing (back to following the
/// shell's title) when it is empty or the shell's own title, else the
/// name, trimmed. The strip's in-place field and a pinned tab's popover
/// both commit through it. Pure.
package enum TabRename {
    package static func customTitle(draft: String, shellTitle: String) -> String? {
        let name = draft.trimmingCharacters(in: .whitespaces)
        return name.isEmpty || name == shellTitle ? nil : name
    }
}

/// A pinned tab is an icon with no room for a name to edit in place
/// (TERM-U12), so it is renamed in a small popover under it. The draft
/// lives here, so committing is the model's, not a key press's.
@MainActor
package final class PinnedRenameModel: ObservableObject {
    package let tab: Tab
    @Published package var draft: String
    private let onEnd: () -> Void

    package init(tab: Tab, onEnd: @escaping () -> Void) {
        self.tab = tab
        self.draft = tab.title
        self.onEnd = onEnd
    }

    /// Return: the name taken, as the strip's field takes it.
    package func commit() {
        tab.customTitle = TabRename.customTitle(draft: draft, shellTitle: tab.shellTitle)
        onEnd()
    }

    /// Esc: nothing changed.
    package func cancel() { onEnd() }
}

package struct PinnedRenameView: View {
    @ObservedObject package var model: PinnedRenameModel
    @ObservedObject package var theme: ChromeTheme
    @FocusState private var focused: Bool

    package init(model: PinnedRenameModel, theme: ChromeTheme) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Rename Tab")
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                .foregroundStyle(theme.text2)
            TextField("Name", text: $model.draft)
                .textFieldStyle(.roundedBorder)
                .font(.system(size: ChromeMetrics.text(12)))
                .frame(width: 200)
                .focused($focused)
                .onSubmit { model.commit() }
                .onExitCommand { model.cancel() }
                .accessibilityIdentifier("pinnedTab.rename")
            Text("Empty follows the shell's title")
                .font(.system(size: ChromeMetrics.text(10)))
                .foregroundStyle(theme.text3)
        }
        .padding(12)
        .onAppear { focused = true }
    }
}

/// Under a pinned tab when ⌘W refuses to close it (TERM-U12): why, and
/// the way out — rather than a beep that says nothing.
package struct PinnedCloseNote: View {
    package static let text = "Pinned: unpin to close"

    @ObservedObject package var theme: ChromeTheme
    package let unpin: () -> Void

    package init(theme: ChromeTheme, unpin: @escaping () -> Void) {
        self._theme = ObservedObject(wrappedValue: theme)
        self.unpin = unpin
    }

    package var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "pin.fill")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text2)
            Text(Self.text)
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text)
            Button("Unpin", action: unpin)
                .controlSize(.small)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("pinnedTab.closeNote")
    }
}
