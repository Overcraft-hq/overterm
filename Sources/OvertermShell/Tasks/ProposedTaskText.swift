import AppKit
import SwiftUI

/// New Task's Task when an agent proposed it: all of it in a view that
/// scrolls, editable, saying once its end has been on screen — a text the
/// person hasn't touched is created only after that
/// (`NewTaskProposal.holdsCreate`). A `TextField` scrolls too and tells
/// nobody how far.
struct ProposedTaskText: NSViewRepresentable {
    @Binding var text: String
    let onEnd: () -> Void

    static let height: CGFloat = 140

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        // TextKit 1: its height is measured, never estimated, so the end is the end.
        let view = NSTextView(usingTextLayoutManager: false)
        view.string = text
        view.delegate = context.coordinator
        view.isRichText = false
        view.allowsUndo = true
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.font = .systemFont(ofSize: NSFont.systemFontSize)
        view.textContainerInset = NSSize(width: 4, height: 6)
        view.isVerticallyResizable = true
        view.autoresizingMask = .width
        view.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        view.textContainer?.widthTracksTextView = true
        view.setAccessibilityIdentifier("newTask.task")
        view.setAccessibilityLabel("Task")
        let scroll = NSScrollView()
        scroll.documentView = view
        scroll.hasVerticalScroller = true
        // Said by a scroller that stays, not one that fades: there may be more below.
        scroll.scrollerStyle = .legacy
        scroll.autohidesScrollers = true
        scroll.borderType = .bezelBorder
        scroll.contentView.postsBoundsChangedNotifications = true
        view.postsFrameChangedNotifications = true
        let coordinator = context.coordinator
        for (name, object) in [(NSView.boundsDidChangeNotification, scroll.contentView as NSView), (NSView.frameDidChangeNotification, view)] {
            NotificationCenter.default.addObserver(coordinator, selector: #selector(Coordinator.moved(_:)), name: name, object: object)
        }
        coordinator.scroll = scroll
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.parent = self
        guard let view = scroll.documentView as? NSTextView, view.string != text else { return }
        view.string = text
    }

    @MainActor final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: ProposedTaskText
        weak var scroll: NSScrollView?
        private var said = false

        init(_ parent: ProposedTaskText) { self.parent = parent }

        func textDidChange(_ notification: Notification) {
            guard let view = notification.object as? NSTextView else { return }
            parent.text = view.string
        }

        @objc func moved(_ notification: Notification) {
            // After the layout under way: it is measured here, and a view's
            // state isn't to be set while SwiftUI updates it.
            DispatchQueue.main.async { [weak self] in self?.check() }
        }

        private func check() {
            guard !said, let scroll, scroll.window?.isVisible == true, let view = scroll.documentView as? NSTextView, let container = view.textContainer,
                let layout = view.layoutManager
            else { return }
            layout.ensureLayout(for: container)
            let shown = scroll.contentView.bounds
            guard shown.height > 40 else { return }
            let end = layout.usedRect(for: container).maxY + view.textContainerInset.height
            guard shown.maxY >= end - 2 else { return }
            said = true
            parent.onEnd()
        }
    }
}
