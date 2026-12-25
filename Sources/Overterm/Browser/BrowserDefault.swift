import AppKit

/// Overterm as the Mac's default browser (browser, daily driver): the
/// bundle lists http and https at Alternate rank, so nothing changes until
/// the person presses Make Overterm the Default Browser; macOS asks them
/// itself. An isolated run never asks to be the default, nor takes a link.
@MainActor
package enum BrowserDefault {
    /// The schemes a browser is the default for.
    package nonisolated static let schemes = ["http", "https"]

    /// What an outside link list holds: the web's links, and the rest
    /// (files, folders) for Open With. Pure.
    package nonisolated static func split(_ urls: [URL]) -> (web: [URL], other: [URL]) {
        var web: [URL] = []
        var other: [URL] = []
        for url in urls {
            if let scheme = url.scheme?.lowercased(), schemes.contains(scheme) { web.append(url) } else { other.append(url) }
        }
        return (web, other)
    }

    /// Whether this run takes outside links: never an isolated one.
    package nonisolated static func takesLinks(isolated: Bool) -> Bool { !isolated }

    /// Whether macOS opens web links with this app now.
    package static var isDefault: Bool {
        guard let url = URL(string: "https://example.com"), let app = NSWorkspace.shared.urlForApplication(toOpen: url) else { return false }
        return app.standardizedFileURL.resolvingSymlinksInPath() == Bundle.main.bundleURL.standardizedFileURL.resolvingSymlinksInPath()
    }

    /// Asks macOS to make this app the default for http and https — macOS
    /// confirms with the person. Nil when done, else why not.
    package static func make() async -> String? {
        guard !AppEnvironment.isIsolated else { return "An isolated run never becomes the default browser." }
        let app = Bundle.main.bundleURL
        for scheme in schemes {
            do {
                try await NSWorkspace.shared.setDefaultApplication(at: app, toOpenURLsWithScheme: scheme)
            } catch {
                return error.localizedDescription
            }
        }
        return nil
    }
}
