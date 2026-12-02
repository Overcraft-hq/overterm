import AppKit
import SwiftUI

/// A button of a list page's state view or banner: its title, what it
/// does, and whether Return presses it.
package struct ResourceStateAction {
    package let title: String
    package var help: String?
    package var isDefault = false
    package let perform: () -> Void

    package init(_ title: String, help: String? = nil, isDefault: Bool = false, perform: @escaping () -> Void) {
        self.title = title
        self.help = help
        self.isDefault = isDefault
        self.perform = perform
    }
}

/// What a list page shows in place of its list — nothing there, nothing
/// reached, nothing read: the page's symbol, a title, the page's own
/// sentence and what can be done about it. Docker's and Kubernetes' alike
/// (`ResourceStateView`), the sentences each page's.
package struct ResourceStateView: View {
    package let symbol: String
    package let title: String
    package let detail: String
    /// The sentence read as Markdown (`code` and links), else as written.
    package var markdown = false
    /// The sentence selectable: a reason somebody may want to paste.
    package var selectable = false
    package var actions: [ResourceStateAction] = []
    package var identifier: String?
    @ObservedObject package var theme: ChromeTheme

    package init(
        symbol: String, title: String, detail: String, markdown: Bool = false, selectable: Bool = false, actions: [ResourceStateAction] = [],
        identifier: String? = nil, theme: ChromeTheme
    ) {
        self.symbol = symbol
        self.title = title
        self.detail = detail
        self.markdown = markdown
        self.selectable = selectable
        self.actions = actions
        self.identifier = identifier
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        VStack(spacing: 10) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(34), weight: .light)).foregroundStyle(theme.text3)
            Text(verbatim: title).font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text)
            sentence
                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).multilineTextAlignment(.center).frame(maxWidth: 440)
            if !actions.isEmpty {
                HStack(spacing: 10) {
                    ForEach(Array(actions.enumerated()), id: \.offset) { _, action in
                        let button = Button(action.title, action: action.perform).help(action.help ?? "")
                        if action.isDefault { button.keyboardShortcut(.defaultAction) } else { button }
                    }
                }
                .padding(.top, 2)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier ?? "resource.state")
    }

    @ViewBuilder private var sentence: some View {
        let text = markdown ? Text(.init(detail)) : Text(verbatim: detail)
        if selectable { text.textSelection(.enabled) } else { text }
    }
}

/// A line over a list page's list: something failed (with Copy, the
/// reason as it was said), or something went well, said once.
package struct ResourceBanner: View {
    package enum Tone { case failed, done }

    package let text: String
    package var tone: Tone = .failed
    package var actions: [ResourceStateAction] = []
    package var identifier: String?
    /// Where Copy puts the reason; the general pasteboard by default.
    package var copy: (String) -> Void
    @ObservedObject package var theme: ChromeTheme

    package init(
        _ text: String, tone: Tone = .failed, actions: [ResourceStateAction] = [], identifier: String? = nil,
        copy: ((String) -> Void)? = nil, theme: ChromeTheme
    ) {
        self.text = text
        self.tone = tone
        self.actions = actions
        self.identifier = identifier
        self.copy = copy ?? ResourceBanner.pasteboard
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package static func pasteboard(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    private var colour: Color { tone == .failed ? TabStatusStyle.failed : TabStatusStyle.done }

    package var body: some View {
        HStack(spacing: 8) {
            Image(systemName: tone == .failed ? "exclamationmark.triangle.fill" : "checkmark.circle.fill").foregroundStyle(colour)
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(3).textSelection(.enabled)
            Spacer()
            if tone == .failed {
                button("Copy", help: "Copies what it says") { copy(text) }
            }
            ForEach(Array(actions.enumerated()), id: \.offset) { _, action in
                button(action.title, help: action.help, action.perform)
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
        .background(colour.opacity(0.1))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier ?? "resource.banner")
    }

    private func button(_ title: String, help: String?, _ action: @escaping () -> Void) -> some View {
        Button(title, action: action).buttonStyle(.plain).foregroundStyle(theme.accentText).font(.system(size: ChromeMetrics.text(12))).help(help ?? "")
    }
}

/// A wait worth naming — long, and about one thing: a spinner and what it
/// waits for. Not for every spinner; a short wait keeps its bare one.
package struct ResourceLoadingView: View {
    package let text: String
    package var identifier: String?
    @ObservedObject package var theme: ChromeTheme

    package init(_ text: String, identifier: String? = nil, theme: ChromeTheme) {
        self.text = text
        self.identifier = identifier
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        VStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier ?? "resource.loading")
    }
}
