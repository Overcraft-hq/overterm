import Foundation

/// The browser's page zoom (BROW-U12): ⌘+ ⌘− ⌘0 while it has the keyboard,
/// Safari's steps, remembered per site in `AppEnvironment.defaults` — a
/// level of 100% is no entry. WebKit's `pageZoom` (macOS 11), not the
/// pinch's magnification, so the page lays out again at the new size.
package enum BrowserZoom {
    /// Safari's levels.
    package static let levels: [Double] = [0.5, 0.75, 0.85, 1, 1.15, 1.25, 1.5, 1.75, 2, 2.5, 3]
    package static let key = "browser.pageZoom"

    /// The level one step in `direction` (+1 bigger, −1 smaller) from
    /// `zoom`, held at the ends; 0 is 100%. Pure.
    package static func step(_ zoom: Double, by direction: Int) -> Double {
        if direction > 0 { return levels.first { $0 > zoom + 0.001 } ?? levels[levels.count - 1] }
        if direction < 0 { return levels.last { $0 < zoom - 0.001 } ?? levels[0] }
        return 1
    }

    /// Whose zoom a page wears: its host (any port), file: pages one site;
    /// nil for a page with nowhere (about:, data:). Pure.
    package static func site(of url: URL?) -> String? {
        guard let url else { return nil }
        if url.isFileURL { return "file:" }
        return url.host?.lowercased()
    }

    package static func zoom(for site: String, in defaults: UserDefaults = AppEnvironment.defaults) -> Double {
        (defaults.dictionary(forKey: key)?[site] as? Double) ?? 1
    }

    package static func remember(_ zoom: Double, for site: String, in defaults: UserDefaults = AppEnvironment.defaults) {
        var all = defaults.dictionary(forKey: key) ?? [:]
        all[site] = abs(zoom - 1) < 0.001 ? nil : zoom
        defaults.set(all, forKey: key)
    }

    /// What the toolbar says of a level: "125%".
    package static func percent(_ zoom: Double) -> String { "\(Int((zoom * 100).rounded()))%" }
}
