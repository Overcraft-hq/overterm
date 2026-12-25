import AppKit

/// Each host's icon, for history's rows and the address field's
/// suggestions: the page's own `<link rel=icon>` or `/favicon.ico`, fetched
/// once a host with no cookies, at most 256 KB, kept as a 32-point PNG in
/// the history file. Never for a Private Page or a page an agent drives.
@MainActor
package enum BrowserFavicons {
    private static var asked: Set<String> = []
    private static var images: [String: NSImage] = [:]

    package static let script = """
        (() => { const l = [...document.querySelectorAll('link[rel~="icon"], link[rel="apple-touch-icon"]')].map(e => e.href).filter(Boolean); return l[0] || ""; })()
        """

    /// The page finished loading: its host's icon fetched if none is kept.
    package static func pageLoaded(_ page: BrowserSession) {
        guard !page.isPrivate, page.driving == nil, let url = page.url, let host = url.host?.lowercased(), let scheme = url.scheme,
            scheme == "http" || scheme == "https", asked.insert(host).inserted
        else { return }
        BrowserHistoryService.shared.hasIcon(host: host) { kept in
            guard !kept else { return }
            Task { @MainActor in
                let declared = (try? await page.evaluate(script))?.trimmingCharacters(in: CharacterSet(charactersIn: "\" ")) ?? ""
                let iconURL =
                    URL(string: declared).flatMap { $0.scheme == "http" || $0.scheme == "https" ? $0 : nil }
                    ?? URL(string: "\(scheme)://\(url.host ?? host)\(url.port.map { ":\($0)" } ?? "")/favicon.ico")
                guard let iconURL, let png = await fetch(iconURL) else { return }
                BrowserHistoryService.shared.setIcon(png, host: host)
            }
        }
    }

    /// A host's icon, from memory or the history file; nil until one is kept.
    package static func image(host: String, _ done: @escaping @MainActor (NSImage?) -> Void) {
        let host = host.lowercased()
        if let image = images[host] { return done(image) }
        BrowserHistoryService.shared.icon(host: host) { data in
            let image = data.flatMap(NSImage.init(data:))
            if let image { images[host] = image }
            done(image)
        }
    }

    /// An icon's bytes as a 32-point PNG; nil when it isn't an image.
    private static func fetch(_ url: URL) async -> Data? {
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        request.httpShouldHandleCookies = false
        guard let (data, response) = try? await URLSession(configuration: .ephemeral).data(for: request),
            (response as? HTTPURLResponse).map({ (200..<300).contains($0.statusCode) }) ?? false, data.count <= 256 * 1024,
            let image = NSImage(data: data), image.isValid
        else { return nil }
        let size = NSSize(width: 32, height: 32)
        let small = NSImage(size: size)
        small.lockFocus()
        image.draw(in: NSRect(origin: .zero, size: size), from: .zero, operation: .copy, fraction: 1)
        small.unlockFocus()
        guard let tiff = small.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff) else { return nil }
        return bitmap.representation(using: .png, properties: [:])
    }
}
