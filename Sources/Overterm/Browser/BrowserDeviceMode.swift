import AppKit
import WebKit

/// One row of Device Mode's device menu: a viewport in CSS pixels, held
/// upright, the device's pixel ratio, and which of Develop ▸ User Agent's
/// rows its Safari is (`BrowserUserAgents`).
package struct BrowserDevicePreset: Equatable, Sendable {
    package let id: String
    package let title: String
    package let width: Int
    package let height: Int
    package let pixelRatio: Int
    package let userAgent: String
}

/// Device Mode's devices (docs/design/browser/analysis.md, decision 8 as
/// reversed): the sizes Safari reports for each in portrait. Pure.
package enum BrowserDevicePresets {
    package static let all: [BrowserDevicePreset] = [
        .init(id: "iPhoneSE", title: "iPhone SE", width: 375, height: 667, pixelRatio: 2, userAgent: "safariIPhone"),
        .init(id: "iPhone", title: "iPhone", width: 393, height: 852, pixelRatio: 3, userAgent: "safariIPhone"),
        .init(id: "iPhoneProMax", title: "iPhone Pro Max", width: 430, height: 932, pixelRatio: 3, userAgent: "safariIPhone"),
        .init(id: "iPadMini", title: "iPad mini", width: 744, height: 1133, pixelRatio: 2, userAgent: "safariIPad"),
        .init(id: "iPad", title: "iPad", width: 820, height: 1180, pixelRatio: 2, userAgent: "safariIPad"),
        // A Mac's two common widths (BROW-N4): Capture All Sizes' larger ones.
        .init(id: "laptop", title: "Laptop", width: 1280, height: 800, pixelRatio: 2, userAgent: "safariMac"),
        .init(id: "desktop", title: "Desktop", width: 1920, height: 1080, pixelRatio: 1, userAgent: "safariMac"),
    ]
    /// The row a size typed by hand is.
    package static let customID = "custom"
    /// What Device Mode opens at.
    package static let defaultID = "iPhone"
    /// A size typed by hand: no smaller than a watch, no larger than a big screen.
    package static let sizes = 100...4096
    package static let pixelRatios = [1, 2, 3]

    package static func preset(_ id: String) -> BrowserDevicePreset? { all.first { $0.id == id } }
}

/// The page's `prefers-color-scheme`, by the web view's appearance.
package enum BrowserColorScheme: String, CaseIterable, Sendable {
    /// The window's own appearance, which follows Overterm's theme.
    case auto, light, dark

    package var title: String {
        switch self {
        case .auto: "Follow Overterm"
        case .light: "Light"
        case .dark: "Dark"
        }
    }

    /// nil: the column's own.
    @MainActor package var appearance: NSAppearance? {
        switch self {
        case .auto: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }
}

/// Device Mode for one page: what the page is shown as. Held by the page
/// (`BrowserSession.device`) for as long as it lives, never saved, as
/// Develop's switches are. Pure.
package struct BrowserDeviceMode: Equatable, Sendable {
    /// A preset's id, or `BrowserDevicePresets.customID`.
    package var presetID: String
    /// The size upright, in CSS pixels; `viewport` turns it.
    package var width: Int
    package var height: Int
    package var landscape = false
    package var pixelRatio: Int
    /// The device's Safari user agent rather than what User Agent says.
    package var deviceUserAgent = false
    package var colorScheme: BrowserColorScheme = .auto
    /// CSS print media (`WKWebView.mediaType`).
    package var printMedia = false

    package init(preset: BrowserDevicePreset = BrowserDevicePresets.preset(BrowserDevicePresets.defaultID)!) {
        presetID = preset.id
        width = preset.width
        height = preset.height
        pixelRatio = preset.pixelRatio
    }

    /// The page's viewport as shown: the size, turned when landscape.
    package var viewport: (width: Int, height: Int) { landscape ? (height, width) : (width, height) }

    package var preset: BrowserDevicePreset? { BrowserDevicePresets.preset(presetID) }

    /// A preset chosen: its size and its pixel ratio; the orientation kept.
    package mutating func choose(_ preset: BrowserDevicePreset) {
        presetID = preset.id
        width = preset.width
        height = preset.height
        pixelRatio = preset.pixelRatio
    }

    /// A size typed by hand, as the viewport is shown: Custom from then on.
    /// false, and nothing changed, when it is out of `BrowserDevicePresets.sizes`.
    @discardableResult
    package mutating func setCustom(width: Int, height: Int) -> Bool {
        guard BrowserDevicePresets.sizes.contains(width), BrowserDevicePresets.sizes.contains(height) else { return false }
        guard (width, height) != viewport else { return true }
        presetID = BrowserDevicePresets.customID
        self.width = width
        self.height = height
        landscape = false
        return true
    }

    package mutating func rotate() { landscape.toggle() }

    /// Develop ▸ User Agent's row the device's Safari is: the preset's; a
    /// custom size a phone's under 600 wide upright, else a tablet's.
    package var userAgentID: String {
        if let preset { return preset.userAgent }
        return min(width, height) < 600 ? "safariIPhone" : "safariIPad"
    }

    /// What the bar says the device is: "iPhone — 393 × 852".
    package var title: String {
        let size = "\(viewport.width) × \(viewport.height)"
        return "\(preset?.title ?? "Custom") — \(size)"
    }

    /// A size field's text as a number of CSS pixels; nil when it isn't one.
    package static func size(_ text: String) -> Int? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard let value = Int(trimmed), sizes.contains(value) else { return nil }
        return value
    }

    private static var sizes: ClosedRange<Int> { BrowserDevicePresets.sizes }
}

/// What a page's web view is told it is, with Device Mode and Develop ▸
/// User Agent together. Pure.
package enum BrowserDeviceUserAgent {
    /// The device's Safari while Device Mode is on with its user agent;
    /// else what User Agent says (nil, WebKit's own).
    package static func effective(develop: String?, device: BrowserDeviceMode?, safariVersion: String) -> String? {
        guard let device, device.deviceUserAgent else { return develop }
        return BrowserUserAgents.presets(safariVersion: safariVersion).joined().first { $0.id == device.userAgentID }?.value ?? develop
    }
}

/// Where the page goes in the column, and at what scale. Pure.
package enum BrowserDeviceFit {
    /// The space kept round the device while it fits.
    package static let margin: CGFloat = 12
    /// Never smaller than this: a page at a tenth is no page.
    package static let minimumScale: CGFloat = 0.1

    /// The web view's frame in `area` (AppKit's, unflipped) and the scale
    /// the page is drawn at: 1 when it fits, else the largest that fits —
    /// the frame's width whole points and the scale that width over the
    /// viewport's exactly, so the page lays out at the viewport's width.
    /// Without a way to scale, 1 always: centred when it fits, else its top
    /// left showing and the rest cut off.
    package static func layout(viewport: CGSize, in area: CGSize, canScale: Bool) -> (frame: CGRect, scale: CGFloat) {
        guard viewport.width > 0, viewport.height > 0 else { return (CGRect(origin: .zero, size: area), 1) }
        let room = CGSize(width: max(1, area.width - 2 * margin), height: max(1, area.height - 2 * margin))
        var scale: CGFloat = 1
        var size = viewport
        if canScale, viewport.width > room.width || viewport.height > room.height {
            let fit = max(minimumScale, min(room.width / viewport.width, room.height / viewport.height))
            let width = max(1, (viewport.width * fit).rounded(.down))
            scale = width / viewport.width
            size = CGSize(width: width, height: (viewport.height * scale).rounded())
        }
        let x = size.width <= area.width ? ((area.width - size.width) / 2).rounded(.down) : 0
        let y = size.height <= area.height ? ((area.height - size.height) / 2).rounded(.down) : area.height - size.height
        return (CGRect(origin: CGPoint(x: x, y: y), size: size), scale)
    }

    /// What the bar says of the scale: nil at 100%.
    package static func scaleText(_ scale: CGFloat) -> String? {
        guard scale < 0.995 else { return nil }
        return "\(Int((scale * 100).rounded()))% to fit"
    }
}

/// The calls Device Mode makes on a web view. The viewport is the web
/// view's frame (public); the pixel ratio WebKit's private
/// `_setOverrideDeviceScaleFactor:` and the scale its private
/// `_setViewScale:`, each through `responds(to:)` — without one, its
/// control is greyed and says why. Spike R7: the page read 390 for a 390
/// frame and 3 for a ratio of 3; a view scale multiplies the ratio the
/// page reads, so the override is the ratio over the scale.
@MainActor
package enum BrowserDeviceEmulation {
    /// Overridable by a scenario, to see the greyed controls.
    package static var scaleFactorSelector = "_setOverrideDeviceScaleFactor:"
    package static var viewScaleSelector = "_setViewScale:"
    /// The web views Device Mode has changed, so a page off goes back to
    /// WebKit's own once, and a parked one keeps its size.
    package static let emulated = NSHashTable<WKWebView>.weakObjects()

    private typealias Setter = @convention(c) (AnyObject, Selector, CGFloat) -> Void
    private typealias Getter = @convention(c) (AnyObject, Selector) -> CGFloat

    package static func canSetPixelRatio(_ web: WKWebView) -> Bool { web.responds(to: NSSelectorFromString(scaleFactorSelector)) }
    package static func canScale(_ web: WKWebView) -> Bool { web.responds(to: NSSelectorFromString(viewScaleSelector)) }

    /// The page drawn at `scale`, reading `ratio` (nil: the screen's).
    package static func apply(_ web: WKWebView, scale: CGFloat, ratio: Int?) {
        emulated.add(web)
        if canScale(web) { set(web, viewScaleSelector, scale, getter: "_viewScale") }
        if canSetPixelRatio(web) { set(web, scaleFactorSelector, ratio.map { CGFloat($0) / scale } ?? 0, getter: "_overrideDeviceScaleFactor") }
    }

    /// WebKit's own again: scale 1, the screen's ratio.
    package static func reset(_ web: WKWebView) {
        guard emulated.contains(web) else { return }
        emulated.remove(web)
        if canScale(web) { set(web, viewScaleSelector, 1, getter: "_viewScale") }
        if canSetPixelRatio(web) { set(web, scaleFactorSelector, 0, getter: "_overrideDeviceScaleFactor") }
    }

    /// Set only when it differs: each set lays the page out again.
    private static func set(_ web: WKWebView, _ name: String, _ value: CGFloat, getter: String) {
        let read = NSSelectorFromString(getter)
        if web.responds(to: read), let method = web.method(for: read) {
            let current = unsafeBitCast(method, to: Getter.self)(web, read)
            if abs(current - value) < 0.0001 { return }
        }
        let selector = NSSelectorFromString(name)
        guard let method = web.method(for: selector) else { return }
        unsafeBitCast(method, to: Setter.self)(web, selector, value)
    }
}

/// The page area's frame-based container, the inspector's attachment view
/// (`BrowserViewController.pageContainer`). Without Device Mode its web
/// view fills it; with it, the web view is the device's size, centred and
/// scaled to fit. A docked inspector resizes this view, never the web view
/// inside it, so the device keeps its size while the inspector is docked
/// (Spike R7's 1100 × 100 was the web view itself as the attachment view).
@MainActor
package final class BrowserPageContainer: NSView {
    /// The page's Device Mode; nil, the page fills the area.
    package var device: BrowserDeviceMode? {
        didSet { if device != oldValue { layoutPage() } }
    }
    /// The scale the device is drawn at (1 without Device Mode).
    package private(set) var deviceScale: CGFloat = 1
    /// Told the scale after every layout: the bar says it.
    package var onLayout: ((CGFloat) -> Void)?
    /// Behind the device: the column's strip colour.
    package var backdrop: NSColor = .clear

    package var webView: WKWebView? { subviews.lazy.compactMap { $0 as? WKWebView }.first }

    package override func resizeSubviews(withOldSize oldSize: NSSize) { layoutPage() }

    package override func didAddSubview(_ subview: NSView) {
        super.didAddSubview(subview)
        if subview is WKWebView { layoutPage() }
    }

    package func layoutPage() {
        wantsLayer = true
        layer?.backgroundColor = device == nil ? nil : backdrop.cgColor
        guard let web = webView else { return }
        guard let device else {
            BrowserDeviceEmulation.reset(web)
            web.autoresizingMask = [.width, .height]
            web.frame = bounds
            deviceScale = 1
            onLayout?(1)
            return
        }
        let viewport = CGSize(width: device.viewport.width, height: device.viewport.height)
        let placed = BrowserDeviceFit.layout(viewport: viewport, in: bounds.size, canScale: BrowserDeviceEmulation.canScale(web))
        web.autoresizingMask = []
        web.frame = placed.frame
        BrowserDeviceEmulation.apply(web, scale: placed.scale, ratio: device.pixelRatio)
        deviceScale = placed.scale
        onLayout?(placed.scale)
    }
}

extension BrowserSession {
    /// Device Mode on with its defaults — the page's colour scheme kept —, or off.
    package func toggleDeviceMode() {
        guard device == nil else { return setDeviceMode(nil) }
        var mode = BrowserDeviceMode()
        mode.colorScheme = colorScheme
        setDeviceMode(mode)
    }

    /// Light, dark or Overterm's for this page (View ▸ Develop ▸
    /// Appearance, Device Mode's bar): the web view's appearance, so the
    /// page's `prefers-color-scheme` follows at once, without a reload.
    package func setColorScheme(_ scheme: BrowserColorScheme) {
        colorScheme = scheme
        if device != nil, device?.colorScheme != scheme { device?.colorScheme = scheme }
        webView.appearance = scheme.appearance
    }

    /// Device Mode set, changed or ended (nil): colour scheme, print media
    /// and user agent here — the frame, scale and ratio are the column's
    /// (`BrowserPageContainer`). Off gives back exactly what was: screen
    /// media, User Agent's choice; the colour scheme is the page's and
    /// stays. The page loads again only when its user agent changed, so its
    /// server hears it.
    package func setDeviceMode(_ mode: BrowserDeviceMode?) {
        device = mode
        if mode == nil, !(webView.superview is BrowserPageContainer) {
            // Off while away from the column (parked): WebKit's own again here.
            BrowserDeviceEmulation.reset(webView)
            if let place = webView.superview?.bounds {
                webView.frame = place
                webView.autoresizingMask = [.width, .height]
            }
        }
        if let mode { colorScheme = mode.colorScheme }
        webView.appearance = colorScheme.appearance
        webView.mediaType = mode?.printMedia == true ? "print" : nil
        // Develop ▸ User Agent's, else `browser.userAgent`'s custom text.
        let fallback = BrowserUserAgents.fallback(Settings.shared.browserUserAgent, custom: Settings.shared.browserUserAgentCustom)
        let agent = BrowserDeviceUserAgent.effective(
            develop: develop.userAgent ?? fallback, device: mode, safariVersion: BrowserUserAgents.installedSafariVersion)
        if (webView.customUserAgent ?? "") != (agent ?? "") {
            webView.customUserAgent = agent
            reloadForDevelop()
        }
    }
}
