import Foundation

/// Settings ▸ Browser's two postures (browser, daily driver): one browser,
/// set up as a main browser or as a dev side browser. A preset writes
/// ordinary settings at once — nothing in the code is a mode — and the page
/// shows which one the settings match, or Custom. Pure.
package enum BrowserPreset: String, CaseIterable, Sendable {
    case main, dev

    package var title: String {
        switch self {
        case .main: "Use as My Main Browser"
        case .dev: "Dev Side Browser"
        }
    }

    package var summary: String {
        switch self {
        case .main: "Full size with its tabs in the sidebar, Shields on, background pages suspended after 30 minutes, links from a terminal full size."
        case .dev: "Beside the terminal, tabs in the row, Shields off, nothing suspended, the status line always shown."
        }
    }

    /// What it writes.
    package var values: [String: SettingValue] {
        switch self {
        case .main:
            [
                "browser.opensIn": .string("page"), "browser.linksOpenIn": .string("full"), "browser.newPageAccess": .string("tab"),
                "browser.shields": .bool(true), "browser.suspendAfter": .int(30), "browser.statusLine": .string("auto"),
                "browser.tabRow": .string("compact"), "browser.userAgent": .string("safari"), "browser.tabLayout": .string("sidebar"),
            ]
        case .dev:
            [
                "browser.opensIn": .string("column"), "browser.linksOpenIn": .string("beside"), "browser.newPageAccess": .string("tab"),
                "browser.shields": .bool(false), "browser.suspendAfter": .int(0), "browser.statusLine": .string("always"),
                "browser.tabRow": .string("compact"), "browser.userAgent": .string("safari"), "browser.tabLayout": .string("row"),
            ]
        }
    }

    /// The preset the settings match now — each key's value as set, else its
    /// default — or nil: Custom.
    package static func matching(_ value: (String) -> SettingValue?) -> BrowserPreset? {
        allCases.first { preset in preset.values.allSatisfy { key, wanted in same(value(key), wanted) } }
    }

    /// Numbers compare as numbers: settings.json may say 30 or 30.0.
    private static func same(_ a: SettingValue?, _ b: SettingValue) -> Bool {
        if let x = a?.number, let y = b.number { return x == y }
        return a == b
    }
}
