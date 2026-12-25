import AppKit
import SwiftUI

/// Lines of text in an AppKit text view — a log, an inspect's JSON, an
/// object's YAML. A
/// SwiftUI list of thousands of lines doesn't scroll; a text view also
/// selects across lines and copies. New lines are appended rather than the
/// whole text set again, and the view keeps to the bottom while it was
/// there (`follow`).
package struct LogTextView: NSViewRepresentable {
    /// How many lines there are, and the ones in a range, drawn — only the
    /// new ones are drawn as a log grows. `revision` changes when the text
    /// is something other than the old one with lines added (a filter, a
    /// cleared log).
    package let count: Int
    package let revision: Int
    package let render: (Range<Int>) -> [NSAttributedString]
    /// Each line's id (a feed's): the ones gone are taken out of the text
    /// and the new ones put in where they stand, the rest left as drawn.
    /// Nil: lines are only ever added at the end.
    package var ids: [Int]? = nil
    package var wrap = true
    package var follow = true
    /// Lines picked out of it, to an agent (⌘L, its right-click menu): a
    /// log's; nil for what isn't one (Inspect's JSON, a build's log).
    package var ask: ((String) -> Void)? = nil
    /// The text view's accessibility identifier, which the scenarios find
    /// it by: Docker's page's are `docker.text`.
    package var identifier = "log.text"
    /// The newest line on top: new lines go in above, and the view keeps
    /// to the top while it was there.
    package var newestFirst = false
    /// Bumped when older lines went in before the others (`LogFeed.prepended`):
    /// the text is drawn again, the line read kept in its place.
    package var prepended = 0
    /// Scrolled to the oldest line (the top; the bottom, newest first):
    /// older ones may be asked for. Nil: nothing older to ask for.
    package var onOldest: (() -> Void)? = nil
    /// What the lines picked offer in the right-click menu, besides asking
    /// an agent (a trace id's Open in Tempo).
    package var lineActions: ((String) -> [LogLineAction])? = nil
    /// ⌘-click on a line's `file:line` (FLOW-G9): the line clicked and the
    /// UTF-16 offset in it; true when it was a link taken.
    package var openLink: ((String, Int) -> Bool)? = nil

    package init(
        count: Int, revision: Int, render: @escaping (Range<Int>) -> [NSAttributedString], wrap: Bool = true, follow: Bool = true, ask: ((String) -> Void)? = nil, identifier: String = "log.text",
        newestFirst: Bool = false, prepended: Int = 0, onOldest: (() -> Void)? = nil, lineActions: ((String) -> [LogLineAction])? = nil,
        openLink: ((String, Int) -> Bool)? = nil, ids: [Int]? = nil
    ) {
        self.ids = ids
        self.lineActions = lineActions
        self.openLink = openLink
        self.count = count
        self.revision = revision
        self.render = render
        self.wrap = wrap
        self.follow = follow
        self.ask = ask
        self.identifier = identifier
        self.newestFirst = newestFirst
        self.prepended = prepended
        self.onOldest = onOldest
    }

    package func makeNSView(context: Context) -> NSScrollView { Self.makeScroll(identifier: identifier) }

    /// The scroll view and its text view, as `makeNSView` makes them.
    package static func makeScroll(identifier: String) -> NSScrollView {
        // The class method makes the subclass's text view.
        let scroll = LogLinesTextView.scrollableTextView()
        scroll.drawsBackground = false
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        guard let text = scroll.documentView as? NSTextView else { return scroll }
        text.isEditable = false
        text.isSelectable = true
        text.drawsBackground = false
        text.isRichText = true
        text.textContainerInset = NSSize(width: 10, height: 8)
        text.font = .monospacedSystemFont(ofSize: 11.5, weight: .regular)
        text.allowsUndo = false
        text.layoutManager?.allowsNonContiguousLayout = true
        text.setAccessibilityIdentifier(identifier)
        return scroll
    }

    package func updateNSView(_ scroll: NSScrollView, context: Context) { context.coordinator.update(scroll, self) }

    package func makeCoordinator() -> Coordinator { Coordinator() }

    /// What the view has drawn, and whether it keeps to its newest edge.
    ///
    /// Whether it follows is a state of its own (`pinned`), which only a
    /// person's scroll changes — the wheel or a trackpad, a scroller, a
    /// key, a selection dragged past the edge — never worked out again from
    /// the geometry as lines come in. A
    /// view made with its first lines isn't laid out in its window yet (no
    /// size, then one SwiftUI changes again), a loaded machine lays it out
    /// after any one turn of the main queue, and the text's non-contiguous
    /// layout moves the clip by itself as it measures what it had
    /// estimated: worked out from the frames, the view stopped following
    /// in the middle of a busy pod's log. So while pinned, whatever moves
    /// or resizes the text but a person scrolls it to its newest edge again.
    /// A person's scroll is told by the scroll view's live-scroll
    /// notifications (a trackpad, its momentum, a scroller; a legacy
    /// mouse's wheel is a `didLiveScroll` alone) and by the text view's own
    /// keys and presses — never by overriding `scrollWheel`, which would
    /// take the text off responsive scrolling. While one goes on, lines
    /// coming in never pull the view back; where it ends settles the follow.
    @MainActor
    package final class Coordinator {
        package var shown = 0
        /// With ids: what is drawn, top to bottom, and each line's length.
        private var drawn: [Int] = []
        private var lengths: [Int] = []
        package var revision = -1
        package var prepended = 0
        package var drawnNewestFirst = false
        package var newestFirst = false
        package var follow = true
        /// Kept to the newest edge (the bottom; the top, newest first).
        package private(set) var pinned = true
        package var onOldest: (() -> Void)?
        /// The text is being set or scrolled by the view: not a person's scroll.
        package var moving = false
        private var wasAtOldest = false
        /// A person is scrolling: a live scroll, or a wheel's or a key's event being handled.
        private var live = false
        private var person = 0
        private var settling = false
        private var snapping = false
        nonisolated(unsafe) private var observers: [NSObjectProtocol] = []
        private weak var scroll: NSScrollView?

        package func update(_ scroll: NSScrollView, _ view: LogTextView) {
            (scroll.documentView as? LogLinesTextView)?.ask = view.ask
            (scroll.documentView as? LogLinesTextView)?.lineActions = view.lineActions
            (scroll.documentView as? LogLinesTextView)?.openLink = view.openLink
            (scroll.documentView as? LogLinesTextView)?.coordinator = self
            guard let text = scroll.documentView as? NSTextView, let storage = text.textStorage else { return }
            view.setWrap(view.wrap, scroll, text)
            onOldest = view.onOldest
            newestFirst = view.newestFirst
            follow = view.follow
            watch(scroll)
            let clip = scroll.contentView.bounds
            let height = scroll.documentView?.frame.height ?? 0
            let fromBottom = height - clip.minY
            // A person scrolling: nothing pulls the view back meanwhile.
            let scrolling = live || person > 0
            let reset = revision != view.revision || view.count < shown || drawnNewestFirst != view.newestFirst
            // Older lines came in: drawn again, but the line read stays put.
            let older = reset && prepended != view.prepended && revision != -1 && drawnNewestFirst == view.newestFirst
            moving = true
            defer { moving = false }
            if !reset, let ids = view.ids {
                prepended = view.prepended
                guard ids != (view.newestFirst ? drawn.reversed() : drawn) else { return }
                // Let go of the newest edge, the line read stays where it is.
                let following = pinned && !scrolling
                let held = following ? nil : place(clip.minY, text)
                if edit(storage, to: ids, view) {
                    shown = view.count
                    guard follow else { return }
                    if following { toNewest() } else if let held { keep(held, scroll, text) }
                    return
                }
            }
            if reset || view.ids != nil {
                let rendered = view.render(0..<view.count)
                if let ids = view.ids {
                    drawn = view.newestFirst ? ids.reversed() : ids
                    lengths = (view.newestFirst ? rendered.reversed() : rendered).map(\.length)
                }
                storage.setAttributedString(LogTextView.joined(rendered, reversed: view.newestFirst))
                revision = view.revision
                drawnNewestFirst = view.newestFirst
            } else if view.count > shown {
                let added = LogTextView.joined(view.render(shown..<view.count), reversed: view.newestFirst)
                if view.newestFirst {
                    if storage.length > 0 { storage.insert(NSAttributedString(string: "\n"), at: 0) }
                    storage.insert(added, at: 0)
                } else {
                    if storage.length > 0 { storage.append(NSAttributedString(string: "\n")) }
                    storage.append(added)
                }
            } else {
                prepended = view.prepended
                return
            }
            shown = view.count
            prepended = view.prepended
            guard follow else { return }
            if older {
                // Older lines went in at the far end: the line read kept.
                if newestFirst {
                    LogTextView.scroll(scroll, text, toY: clip.minY)
                } else {
                    LogTextView.scroll(scroll, text, fromBottom: fromBottom)
                }
            } else if reset || (pinned && !scrolling) {
                pinned = true
                toNewest()
            } else if newestFirst {
                // New lines above, the line read further down kept in view.
                LogTextView.scroll(scroll, text, fromBottom: fromBottom)
            }
            // Pinned or not, a line read further up stays where it is.
        }

        /// The text made to show `ids`: what went taken out, what came put
        /// in. False, and nothing changed, when what stays isn't in the
        /// same order, or nothing does: drawn whole then.
        private func edit(_ storage: NSTextStorage, to ids: [Int], _ view: LogTextView) -> Bool {
            let next = view.newestFirst ? Array(ids.reversed()) : ids
            let wanted = Set(next)
            let stays = drawn.map(wanted.contains)
            let kept = drawn.indices.filter { stays[$0] }.map { drawn[$0] }
            guard !kept.isEmpty else { return false }
            let there = Set(kept)
            guard next.filter(there.contains) == kept else { return false }
            storage.beginEditing()
            defer { storage.endEditing() }
            // Out, a run at a time, from the end: the offsets before it hold.
            var end = drawn.count
            var offset = storage.length
            while end > 0 {
                var start = end - 1
                var length = lengths[start]
                while start > 0, stays[start - 1] == stays[end - 1] {
                    start -= 1
                    length += lengths[start] + 1
                }
                let from = offset - length
                if !stays[end - 1] {
                    // With the newline after it, or before it for the last.
                    if end < drawn.count {
                        storage.deleteCharacters(in: NSRange(location: from, length: length + 1))
                    } else {
                        storage.deleteCharacters(in: NSRange(location: max(from - 1, 0), length: length + min(from, 1)))
                    }
                }
                offset = from - 1
                end = start
            }
            let left = drawn.indices.filter { stays[$0] }.map { lengths[$0] }
            // In, a run at a time, from the top.
            var made: [Int] = []
            made.reserveCapacity(next.count)
            var at = 0
            var index = 0
            var old = 0
            while index < next.count {
                if old < kept.count, next[index] == kept[old] {
                    made.append(left[old])
                    at += left[old] + 1
                    old += 1
                    index += 1
                    continue
                }
                var stop = index
                while stop < next.count, old >= kept.count || next[stop] != kept[old] { stop += 1 }
                let range = view.newestFirst ? (ids.count - stop)..<(ids.count - index) : index..<stop
                let rendered = view.render(range)
                let text = NSMutableAttributedString(attributedString: LogTextView.joined(rendered, reversed: view.newestFirst))
                let length = text.length
                if old < kept.count {
                    text.append(NSAttributedString(string: "\n"))
                    storage.insert(text, at: at)
                } else {
                    // Past the last one kept: its newline goes in first.
                    text.insert(NSAttributedString(string: "\n"), at: 0)
                    storage.insert(text, at: at - 1)
                }
                at += length + 1
                made += (view.newestFirst ? rendered.reversed() : rendered).map(\.length)
                index = stop
            }
            drawn = next
            lengths = made
            return true
        }

        /// A place in the text: the line at the top of the view, and how
        /// far into it the view starts.
        private struct Place {
            var id: Int
            var offset: Int
            var below: CGFloat
        }

        private func place(_ y: CGFloat, _ text: NSTextView) -> Place? {
            guard let layout = text.layoutManager, let container = text.textContainer, layout.numberOfGlyphs > 0 else { return nil }
            let inset = text.textContainerOrigin.y
            let glyph = layout.glyphIndex(for: NSPoint(x: 0, y: max(0, y - inset)), in: container)
            let top = layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minY
            let character = layout.characterIndexForGlyph(at: glyph)
            var start = 0
            for (line, length) in lengths.enumerated() {
                if character <= start + length { return Place(id: drawn[line], offset: character - start, below: y - inset - top) }
                start += length + 1
            }
            return nil
        }

        /// Scrolled so that `place` is at the top again; the oldest edge
        /// when its line went.
        private func keep(_ place: Place, _ scroll: NSScrollView, _ text: NSTextView) {
            guard let layout = text.layoutManager else { return }
            guard let line = drawn.firstIndex(of: place.id) else {
                if !newestFirst { LogTextView.scroll(scroll, text, toY: 0) }
                return
            }
            let character = lengths[..<line].reduce(0) { $0 + $1 + 1 } + min(place.offset, lengths[line])
            guard character < (text.string as NSString).length else { return }
            // Laid out down to it: estimated, what is above it would be
            // measured later and move the line read. What was laid out
            // before stays so: only the first time costs.
            layout.ensureLayout(forCharacterRange: NSRange(location: 0, length: character + 1))
            let top = layout.lineFragmentRect(forGlyphAt: layout.glyphIndexForCharacter(at: character), effectiveRange: nil).minY
            let y = top + text.textContainerOrigin.y + place.below
            if abs(y - scroll.contentView.bounds.minY) > 0.5 { LogTextView.scroll(scroll, text, toY: y) }
        }

        /// Scrolled to the newest edge, and once more after the main queue's
        /// next turn — the window may lay the view out in between.
        private func toNewest() {
            guard let scroll, let text = scroll.documentView as? NSTextView else { return }
            let was = moving
            moving = true
            // Laying out the end can make the text taller (its layout is
            // non-contiguous, the rest estimated): scrolled again until it holds.
            for _ in 0..<3 {
                if newestFirst { text.scrollToBeginningOfDocument(nil) } else { text.scrollToEndOfDocument(nil) }
                if atNewest { break }
            }
            moving = was
            guard !settling else { return }
            settling = true
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.settling = false
                if self.pinned, self.follow, !self.live, self.person == 0, !self.atNewest { self.toNewest() }
            }
        }

        private var atNewest: Bool {
            guard let scroll, let document = scroll.documentView else { return true }
            let clip = scroll.contentView.bounds
            return newestFirst ? clip.minY <= 24 : clip.maxY >= document.frame.height - 24
        }

        /// What a person does to scroll it: followed again only at the
        /// newest edge, let go anywhere else.
        package func byPerson(_ body: () -> Void) {
            person += 1
            body()
            person -= 1
            guard person == 0, !live else { return }
            personScrolled()
        }

        private func personScrolled() {
            if follow { pinned = atNewest }
            if let scroll, let document = scroll.documentView { oldest(scroll.contentView.bounds, document) }
        }

        /// The clip's bounds and frame, the text's frame, and a person's
        /// live scroll, watched — the follow, and the oldest edge.
        package func watch(_ scroll: NSScrollView) {
            guard observers.isEmpty else { return }
            self.scroll = scroll
            scroll.contentView.postsBoundsChangedNotifications = true
            scroll.contentView.postsFrameChangedNotifications = true
            scroll.documentView?.postsFrameChangedNotifications = true
            let center = NotificationCenter.default
            // Posted on the main thread, as the views change: run there, at once.
            func on(_ name: Notification.Name, _ object: NSObject?, _ run: @escaping @MainActor (Coordinator) -> Void) {
                observers.append(
                    center.addObserver(forName: name, object: object, queue: nil) { [weak self] _ in
                        MainActor.assumeIsolated { if let self { run(self) } }
                    })
            }
            on(NSView.boundsDidChangeNotification, scroll.contentView) { $0.changed() }
            on(NSView.frameDidChangeNotification, scroll.contentView) { $0.changed() }
            on(NSView.frameDidChangeNotification, scroll.documentView) { $0.changed() }
            on(NSScrollView.willStartLiveScrollNotification, scroll) { $0.live = true }
            // A legacy mouse's wheel: no start or end, posted after the
            // clip moved — the snap `changed` asked for waits a turn for it.
            on(NSScrollView.didLiveScrollNotification, scroll) {
                if !$0.live, $0.person == 0 { $0.personScrolled() }
            }
            on(NSScrollView.didEndLiveScrollNotification, scroll) {
                $0.live = false
                if $0.person == 0 { $0.personScrolled() }
            }
        }

        private func changed() {
            guard !moving, let scroll, let document = scroll.documentView else { return }
            if follow, pinned, !live, person == 0 {
                // Laid out again, clamped to a new size, moved by the layout
                // or by code: the newest edge kept while it was there — after
                // a turn, as a legacy wheel says it was a person's only once
                // the clip has moved. Not the oldest edge either way: it is
                // left again at once, and nobody scrolled there.
                if !atNewest { snapSoon() }
                return
            }
            oldest(scroll.contentView.bounds, document)
        }

        private func snapSoon() {
            guard !snapping else { return }
            snapping = true
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.snapping = false
                if self.pinned, self.follow, !self.live, self.person == 0, !self.atNewest { self.toNewest() }
            }
        }

        private func oldest(_ clip: CGRect, _ document: NSView) {
            guard let onOldest else { return }
            // Shorter than the view: nothing was scrolled to.
            guard document.frame.height > clip.height + 8 else { return }
            let atOldest = newestFirst ? clip.maxY >= document.frame.height - 4 : clip.minY <= 4
            defer { wasAtOldest = atOldest }
            if atOldest && !wasAtOldest { onOldest() }
        }

        deinit {
            for observer in observers { NotificationCenter.default.removeObserver(observer) }
        }
    }

    /// The same distance from the end as before: what was read stays in view.
    fileprivate static func scroll(_ scroll: NSScrollView, _ text: NSTextView, fromBottom: CGFloat) {
        if let container = text.textContainer { text.layoutManager?.ensureLayout(for: container) }
        let height = scroll.documentView?.frame.height ?? 0
        Self.scroll(scroll, text, toY: max(0, height - fromBottom))
    }

    fileprivate static func scroll(_ scroll: NSScrollView, _ text: NSTextView, toY y: CGFloat) {
        let height = scroll.documentView?.frame.height ?? 0
        let top = min(max(0, y), max(0, height - scroll.contentView.bounds.height))
        scroll.contentView.scroll(to: NSPoint(x: scroll.contentView.bounds.minX, y: top))
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    package static func joined(_ lines: [NSAttributedString], reversed: Bool = false) -> NSAttributedString {
        let out = NSMutableAttributedString()
        for (index, line) in (reversed ? lines.reversed() : lines).enumerated() {
            if index > 0 { out.append(NSAttributedString(string: "\n")) }
            out.append(line)
        }
        return out
    }

    fileprivate func setWrap(_ wrap: Bool, _ scroll: NSScrollView, _ text: NSTextView) {
        guard let container = text.textContainer, container.widthTracksTextView != wrap else { return }
        container.widthTracksTextView = wrap
        text.isHorizontallyResizable = !wrap
        if wrap {
            container.containerSize = NSSize(width: scroll.contentSize.width, height: .greatestFiniteMagnitude)
            text.frame.size.width = scroll.contentSize.width
        } else {
            container.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        }
        scroll.hasHorizontalScroller = !wrap
    }
}

/// A log's text view: lines picked out of it go to an agent, widened to
/// whole lines — ⌘L (Edit's Ask an Agent About the Selection, which
/// reaches it before the terminal hidden under the page) and its
/// right-click menu. Without a selection, or a log, ⌘L goes on up the
/// responder chain: the window then asks about what its page has selected
/// (a container). Who asks scrubs the text (Docker's: `DockerSecrets`).
package final class LogLinesTextView: NSTextView {
    package var ask: ((String) -> Void)?
    package var lineActions: ((String) -> [LogLineAction])?
    package var openLink: ((String, Int) -> Bool)?
    /// Told of a person's scrolls by keys and presses (a selection dragged
    /// past the edge scrolls inside `mouseDown`'s tracking). The wheel and
    /// the trackpad are the scroll view's live-scroll notifications: an
    /// override of `scrollWheel` would take the text off responsive scrolling.
    package weak var coordinator: LogTextView.Coordinator?

    package override func mouseDown(with event: NSEvent) {
        // ⌘-click on a `file:line` (FLOW-G9): the line under the pointer and
        // the offset in it; a link taken never starts a selection.
        if event.modifierFlags.contains(.command), let openLink {
            let text = string as NSString
            let index = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
            if index <= text.length {
                let lineRange = text.lineRange(for: NSRange(location: min(index, max(text.length - 1, 0)), length: 0))
                let line = text.substring(with: lineRange).trimmingCharacters(in: .newlines)
                if openLink(line, index - lineRange.location) { return }
            }
        }
        guard let coordinator else { return super.mouseDown(with: event) }
        coordinator.byPerson { super.mouseDown(with: event) }
    }

    package override func keyDown(with event: NSEvent) {
        guard let coordinator else { return super.keyDown(with: event) }
        coordinator.byPerson { super.keyDown(with: event) }
    }

    @objc package func askAboutSelection(_ sender: Any?) {
        let range = selectedRange()
        if let ask, range.length > 0 { return ask(Self.wholeLines(of: string, range)) }
        if nextResponder?.tryToPerform(#selector(askAboutSelection(_:)), with: sender) != true { NSSound.beep() }
    }

    package override func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        menuItem.action == #selector(askAboutSelection(_:)) ? true : super.validateMenuItem(menuItem)
    }

    package override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        item.action == #selector(askAboutSelection(_:)) ? true : super.validateUserInterfaceItem(item)
    }

    /// A selection widened to the whole lines it touches. Pure.
    package nonisolated static func wholeLines(of text: String, _ range: NSRange) -> String {
        let string = text as NSString
        let clamped = NSIntersectionRange(range, NSRange(location: 0, length: string.length))
        return string.substring(with: string.lineRange(for: clamped)).trimmingCharacters(in: .newlines)
    }

    package override func menu(for event: NSEvent) -> NSMenu? {
        let menu = super.menu(for: event)
        // The lines picked, else the one clicked.
        var range = selectedRange()
        if range.length == 0 {
            let index = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
            range = NSRange(location: min(index, (string as NSString).length), length: 0)
        }
        let actions = lineActions?(Self.wholeLines(of: string, range)) ?? []
        let asks = ask != nil && selectedRange().length > 0
        guard asks || !actions.isEmpty else { return menu }
        // A copy: the text view's menu may be one it keeps.
        let shown = (menu?.copy() as? NSMenu) ?? NSMenu()
        shown.insertItem(.separator(), at: 0)
        for action in actions.reversed() {
            let item = LogLineActionItem(action)
            shown.insertItem(item, at: 0)
        }
        if asks {
            let item = NSMenuItem(title: "Ask an Agent About These Lines", action: #selector(askAboutSelection(_:)), keyEquivalent: "")
            item.target = self
            shown.insertItem(item, at: 0)
        }
        return shown
    }
}

/// Something a log's lines offer in its menu: a trace id's Open in Tempo.
package struct LogLineAction {
    package let title: String
    package let perform: @MainActor () -> Void

    package init(title: String, perform: @escaping @MainActor () -> Void) {
        self.title = title
        self.perform = perform
    }
}

/// A `LogLineAction` as a menu item.
@MainActor private final class LogLineActionItem: NSMenuItem {
    private var action_: LogLineAction?

    convenience init(_ action: LogLineAction) {
        self.init(title: action.title, action: #selector(run), keyEquivalent: "")
        action_ = action
        target = self
    }

    @objc private func run() { action_?.perform() }
}
