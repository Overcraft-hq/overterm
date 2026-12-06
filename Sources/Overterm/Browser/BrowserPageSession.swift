import Foundation

/// What the session file keeps of a window's Browser Page (browser Stage 3,
/// `WorkspaceOverlay.browser`): its pages' addresses, which one showed, and
/// whether the page was in the strip. A Private Page is never in it, nor a
/// file, `about:` or `data:` page — the same rule as a tab's browser.
package struct BrowserPageSession: Codable, Equatable, Sendable {
    /// Each page's address, in the strip's order.
    package var pages: [String]
    /// Which of `pages` showed.
    package var active: Int
    /// The page was in the tab strip: it comes back there, not shown.
    package var open: Bool

    package init(pages: [String], active: Int, open: Bool) {
        self.pages = pages
        self.active = active
        self.open = open
    }

    /// Nil when there is nothing to bring back: no page, not in the strip.
    package init?(saved: (urls: [URL], active: Int)?, open: Bool) {
        let urls = saved?.urls ?? []
        guard open || !urls.isEmpty else { return nil }
        self.init(pages: urls.map(\.absoluteString), active: saved?.active ?? 0, open: open)
    }

    /// The addresses that still read as URLs, and which shows among them.
    package var restorable: (urls: [URL], active: Int)? {
        let urls = pages.compactMap(URL.init(string:))
        guard !urls.isEmpty else { return nil }
        return (urls, min(max(active, 0), urls.count - 1))
    }

    /// One page as the session judges it: its address, and whether it is private.
    package struct Page: Equatable, Sendable {
        package let url: URL?
        package let isPrivate: Bool

        package init(url: URL?, isPrivate: Bool) {
            self.url = url
            self.isPrivate = isPrivate
        }
    }

    /// What a browser's pages leave in the session file: every page but a
    /// private one, a page with no address, a file's and `about:`/`data:`
    /// pages; the one showing kept showing — or, if it isn't kept, the kept
    /// page before it. Nil when none is kept.
    package static func kept(_ pages: [Page], active: Int) -> (urls: [URL], active: Int)? {
        var urls: [URL] = []
        var shown = 0
        for (index, page) in pages.enumerated() {
            guard !page.isPrivate, let url = page.url, !url.isFileURL, url.scheme != "about", url.scheme != "data" else { continue }
            if index <= active { shown = urls.count }
            urls.append(url)
        }
        return urls.isEmpty ? nil : (urls, min(shown, urls.count - 1))
    }
}
