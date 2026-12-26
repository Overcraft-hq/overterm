import AppKit
import WebKit

/// Where the Web Inspector may dock, and what follows (docs/design/browser/
/// spikes.md, 2.5). WebKit keeps the side and the size, one of each for the
/// app; Overterm only looks at what it got. Pure.
package enum BrowserInspectorPlace {
    /// Under this width WebKit doesn't dock at all: it opens its own window.
    package static let dockWidth: CGFloat = 500
    /// What the page needs left beside or above a docked inspector.
    package static let pageWidth: CGFloat = 320
    package static let pageHeight: CGFloat = 160
    /// The least height WebKit gives an inspector docked below.
    package static let inspectorHeight: CGFloat = 250

    /// Before `show`, in a place `width` wide.
    package enum Before: Equatable {
        /// Show it here.
        case show
        /// Too narrow to dock: the column goes wide first, then `show`.
        case widenFirst
        /// Too narrow and not to be widened (a page shown again, not the
        /// person's press): left closed, still wanted.
        case wait
    }

    package static func before(width: CGFloat, isWide: Bool, mayWiden: Bool) -> Before {
        guard width < dockWidth, !isWide else { return .show }
        return mayWiden ? .widenFirst : .wait
    }

    /// What WebKit did, read from the attachment container's frame against
    /// the place's: shorter is docked below, narrower docked to a side,
    /// unchanged WebKit's own window.
    package enum Docked: Equatable {
        case window
        case below(page: CGSize)
        case side(page: CGSize)

        package var page: CGSize? {
            switch self {
            case .window: nil
            case .below(let page), .side(let page): page
            }
        }
    }

    package static func docked(place: CGSize, page: CGSize) -> Docked {
        if page.width < place.width - 0.5 { return .side(page: page) }
        if page.height < place.height - 0.5 { return .below(page: page) }
        return .window
    }

    /// After `show`.
    package enum After: Equatable {
        /// It fits (or it is WebKit's window): left as it is.
        case keep
        /// The page is left too small: the column goes wide, where there is
        /// room for either side.
        case widen
        /// Too small, and not to be widened: closed again, still wanted.
        case close
    }

    package static func after(_ docked: Docked, isWide: Bool, mayWiden: Bool) -> After {
        guard let page = docked.page, page.width < pageWidth || page.height < pageHeight, !isWide else { return .keep }
        return mayWiden ? .widen : .close
    }

    /// The size an inspector docked below comes back with where the one
    /// WebKit gave it leaves the page too short, and a smaller one fits
    /// both: a low window's inspector is made smaller, not closed — the
    /// page's `own` size where that fits. Nil where there is no room for
    /// the two, or it isn't docked below.
    package static func fitting(_ docked: Docked, place: CGSize, own: BrowserInspectorSize?) -> BrowserInspectorSize? {
        guard case .below(let page) = docked, page.width >= pageWidth, page.height < pageHeight else { return nil }
        let depth = (place.height - pageHeight).rounded(.down)
        guard depth >= inspectorHeight else { return nil }
        if let own, own.axis == .height, own.depth >= inspectorHeight, own.depth <= depth { return own }
        return BrowserInspectorSize(axis: .height, depth: depth)
    }
}

/// How big a docked inspector is, remembered per page in memory (the box's
/// "open or shut, and its size"): WebKit keeps one size for the app — and
/// writes it to the app's defaults when the person drags the divider —, so
/// a page shown again would take the last page's size. Read off the frames
/// when the page leaves the screen; given back once WebKit has docked it
/// again, by setting the two frames the way WebKit itself lays them out
/// (it reads the inspector's own frame the next time the page area moves).
/// Nothing written anywhere. Pure.
package struct BrowserInspectorSize: Equatable {
    package enum Axis: Equatable {
        /// Docked below (or above): its height.
        case height
        /// Docked to a side: its width.
        case width
    }

    package let axis: Axis
    package let depth: CGFloat

    package init(axis: Axis, depth: CGFloat) {
        self.axis = axis
        self.depth = depth
    }

    /// What `docked` takes of `place`; nil for WebKit's own window.
    package init?(_ docked: BrowserInspectorPlace.Docked, place: CGSize) {
        switch docked {
        case .window: return nil
        case .below(let page): self.init(axis: .height, depth: (place.height - page.height).rounded())
        case .side(let page): self.init(axis: .width, depth: (place.width - page.width).rounded())
        }
    }

    /// The page's and the inspector's frames in `place` that give the
    /// inspector this size again — the page keeping at least
    /// `BrowserInspectorPlace.pageWidth` × `pageHeight` —, or nil when it is
    /// docked the other way, or already that size.
    package func frames(place: CGRect, page: CGRect, inspector: CGRect) -> (page: CGRect, inspector: CGRect)? {
        switch axis {
        case .height:
            guard page.height < place.height - 0.5, inspector.width >= place.width - 0.5 else { return nil }
            let depth = max(1, min(self.depth, place.height - BrowserInspectorPlace.pageHeight)).rounded()
            guard abs(depth - inspector.height) > 0.5 else { return nil }
            if inspector.midY <= page.midY {
                // Below, the views unflipped: the inspector from the bottom.
                let bottom = place.minY + depth
                return (
                    CGRect(x: page.minX, y: bottom, width: page.width, height: max(0, page.maxY - bottom)),
                    CGRect(x: inspector.minX, y: place.minY, width: inspector.width, height: depth)
                )
            }
            let top = place.maxY - depth
            return (
                CGRect(x: page.minX, y: page.minY, width: page.width, height: max(0, top - page.minY)),
                CGRect(x: inspector.minX, y: top, width: inspector.width, height: depth)
            )
        case .width:
            guard page.width < place.width - 0.5, inspector.height >= place.height - 0.5 else { return nil }
            let depth = max(1, min(self.depth, place.width - BrowserInspectorPlace.pageWidth)).rounded()
            guard abs(depth - inspector.width) > 0.5 else { return nil }
            if inspector.midX >= page.midX {
                let left = place.maxX - depth
                return (
                    CGRect(x: page.minX, y: page.minY, width: max(0, left - page.minX), height: page.height),
                    CGRect(x: left, y: inspector.minY, width: depth, height: inspector.height)
                )
            }
            let right = place.minX + depth
            return (
                CGRect(x: right, y: page.minY, width: max(0, page.maxX - right), height: page.height),
                CGRect(x: place.minX, y: inspector.minY, width: depth, height: inspector.height)
            )
        }
    }
}

/// Whether a page's inspector is open, remembered per page: read from the
/// inspector itself whenever the page leaves the screen (parked, the column
/// shut or narrowed), so a close by its own × is remembered too. Pure.
package enum BrowserInspectorMemory {
    /// The page goes off screen: what to remember, and whether to close it
    /// first — a docked inspector left open holds the column's width and is
    /// left behind in the window. `held`: it is shut because Overterm shut
    /// it (no room, or an earlier leaving), so still wanted; shut otherwise
    /// is the person's own ×.
    package static func leaving(isOpen: Bool, held: Bool) -> (wanted: Bool, close: Bool) { (isOpen || held, isOpen) }

    /// The page is on screen again: open it again when it was open.
    package static func returning(wanted: Bool, isOpen: Bool) -> Bool { wanted && !isOpen }

    /// The person's toggle: the state it leaves wanted.
    package static func toggled(isOpen: Bool) -> Bool { !isOpen }
}

/// WebKit's own Web Inspector for one page, through the private `_inspector`
/// (`_WKInspector`) — every call guarded by `responds(to:)`, nothing from a
/// "for testing" header (decision 5), never `attach` or `detach`: they write
/// the side into the app's defaults, which only the inspector's own dock
/// buttons should.
@MainActor
package struct BrowserInspector {
    package let webView: WKWebView

    package init(_ webView: WKWebView) { self.webView = webView }

    /// The selectors, overridable by a scenario to try the fallback.
    package static var inspectorSelector = "_inspector"
    package static var attachmentSelector = "_setInspectorAttachmentView:"

    private var object: NSObject? {
        let selector = NSSelectorFromString(Self.inspectorSelector)
        guard webView.responds(to: selector) else { return nil }
        return webView.perform(selector)?.takeUnretainedValue() as? NSObject
    }

    /// Whether WebKit answers at all.
    package var isAvailable: Bool { object != nil }

    /// Open: the inspector says so, else the web view does.
    package var isOpen: Bool {
        if let object, object.responds(to: NSSelectorFromString("isVisible")) {
            return (object.value(forKey: "visible") as? Bool) == true
        }
        guard webView.responds(to: NSSelectorFromString("_isBeingInspected")) else { return false }
        return (webView.value(forKey: "_isBeingInspected") as? Bool) == true
    }

    /// Docks it beside `container` when it opens; false when WebKit has no
    /// such call — it then docks where it likes, or opens its own window.
    @discardableResult
    package func attach(to container: NSView) -> Bool {
        let selector = NSSelectorFromString(Self.attachmentSelector)
        guard webView.responds(to: selector) else { return false }
        webView.perform(selector, with: container)
        return true
    }

    @discardableResult
    private func send(_ name: String) -> Bool {
        let selector = NSSelectorFromString(name)
        guard let object, object.responds(to: selector) else { return false }
        object.perform(selector)
        return true
    }

    @discardableResult package func show() -> Bool { send("show") }
    @discardableResult package func close() -> Bool { send("close") }
    @discardableResult package func showConsole() -> Bool { send("showConsole") }
    /// Its Sources (WebKit names the tab Resources): where a stack frame not
    /// placed in the checkout is shown (Stage 8 (a)).
    @discardableResult package func showResources() -> Bool { send("showResources") }
    @discardableResult package func toggleElementSelection() -> Bool { send("toggleElementSelection") }
    /// Develop ▸ Start Timeline Recording: the Timelines tab recording the
    /// page, or stopped when it is.
    @discardableResult package func togglePageProfiling() -> Bool { send("togglePageProfiling") }

    /// Whether a timeline recording of the page runs.
    package var isProfilingPage: Bool {
        guard let object, object.responds(to: NSSelectorFromString("isProfilingPage")) else { return false }
        return (object.value(forKey: "profilingPage") as? Bool) == true
    }

    package var isSelectingElement: Bool {
        guard let object, object.responds(to: NSSelectorFromString("isElementSelectionActive")) else { return false }
        return (object.value(forKey: "elementSelectionActive") as? Bool) == true
    }
}
