import AppKit
import SwiftUI

/// A notice in the window for a tab you can't see that starts to wait for
/// you while Overterm is in front (AGT-U9): the system's notification goes
/// only while Overterm is in the background, and the strip's mark was all
/// there was otherwise. Its tab, its agent, what it asks, and Open. Held as
/// the system's notification is while a group has focus
/// (`notifyUnlessHeld`, `GroupFocus`). No answer from it: an answer is typed
/// only from a card that reads the screen again (the Inbox, the overview).
package struct InAppNotice: Equatable, Identifiable, Sendable {
    package let id: UUID
    /// Nil for one that is about no tab (a link not followed): no Open.
    package let tab: UUID?
    /// "api — Claude".
    package let title: String
    /// What it asks: the question on its screen, else its notification.
    package let text: String

    package init(id: UUID = UUID(), tab: UUID?, title: String, text: String) {
        self.id = id
        self.tab = tab
        self.title = title
        self.text = text
    }

    /// Whether a mark raised on a tab gets a notice: an agent waiting
    /// (`.waiting`), the setting on (`notifications.inApp`), Overterm in
    /// front — the system's notification answers the rest — and the tab
    /// not the one on screen. Pure.
    package static func shows(enabled: Bool, appActive: Bool, mark: TabActivity.Mark, onScreen: Bool) -> Bool {
        enabled && appActive && mark == .waiting && !onScreen
    }

    /// The notice's words: the tab and its agent, the question on its
    /// screen (`AgentPrompt.summary`'s sentence, its question whole), else
    /// the note it raised, else that it waits. Pure.
    package static func make(tab: UUID, title: String, agent: Agent?, question: String?, note: String?) -> InAppNotice {
        let heading = agent.map { "\(title) — \($0.name)" } ?? title
        let said = [question, note].lazy.compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }.first { !$0.isEmpty }
        return InAppNotice(tab: tab, title: heading, text: said ?? "\(agent?.name ?? "It") is waiting for you")
    }
}

/// The window's notice, one at a time: a newer one takes its place; it
/// goes on its own after `lifetime`, at Open or ×, or once its tab is on
/// screen.
@MainActor
package final class InAppNoticeModel: ObservableObject {
    @Published package private(set) var notice: InAppNotice?
    package var lifetime: TimeInterval = 12
    private var timer: Timer?

    package init() {}

    package func show(_ notice: InAppNotice) {
        self.notice = notice
        timer?.invalidate()
        let id = notice.id
        timer = Timer.scheduledTimer(withTimeInterval: lifetime, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard self?.notice?.id == id else { return }
                self?.dismiss()
            }
        }
    }

    package func dismiss() {
        timer?.invalidate()
        timer = nil
        notice = nil
    }

    /// Its tab came on screen: nothing left to say.
    package func seen(_ tab: UUID) {
        if notice?.tab == tab { dismiss() }
    }
}

/// The notice, in the window's top right corner over the body. It never
/// takes the keyboard (`InAppNoticeHostingView`): its buttons take no
/// focus, and it binds no key.
package struct InAppNoticeView: View {
    @ObservedObject private var model: InAppNoticeModel
    @ObservedObject private var theme: ChromeTheme
    private let open: (UUID) -> Void

    package init(model: InAppNoticeModel, theme: ChromeTheme, open: @escaping (UUID) -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.open = open
    }

    package var body: some View {
        if let notice = model.notice {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: notice.tab == nil ? "link" : "bell.badge").font(.system(size: ChromeMetrics.text(13))).foregroundStyle(TabStatusStyle.signal)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: notice.title).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                        .lineLimit(1)
                    Text(verbatim: notice.text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("notice.text")
                Spacer(minLength: 6)
                if let tab = notice.tab {
                    Button("Open") {
                        open(tab)
                        model.dismiss()
                    }
                    .focusable(false)
                    .accessibilityIdentifier("notice.open")
                }
                Button {
                    model.dismiss()
                } label: {
                    Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                }
                .buttonStyle(.borderless)
                .focusable(false)
                .foregroundStyle(theme.dimText)
                .help("Dismiss")
                .accessibilityLabel("Dismiss")
            }
            .padding(.horizontal, 12).padding(.vertical, 10)
            .frame(width: 340, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 10).fill(theme.strip))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(TabStatusStyle.signal.opacity(0.6)))
            .shadow(color: .black.opacity(0.3), radius: 12, y: 4)
            .environment(\.colorScheme, theme.isDark ? .dark : .light)
        }
    }
}

/// Never the keyboard's: a notice must not take it from the terminal.
package final class InAppNoticeHostingView: NSHostingView<InAppNoticeView> {
    package override var acceptsFirstResponder: Bool { false }
    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}
