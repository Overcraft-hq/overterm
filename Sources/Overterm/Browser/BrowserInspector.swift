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
