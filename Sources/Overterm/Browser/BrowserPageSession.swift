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
    /// Each page's own marks — a name given, pinned, suspended — in
    /// `pages`' order; absent when no page has one (and in older files).
    package var marks: [BrowserPageMark]?

    package init(pages: [String], active: Int, open: Bool, marks: [BrowserPageMark]? = nil) {
        self.pages = pages
        self.active = active
        self.open = open
        self.marks = marks
    }

    /// Nil when there is nothing to bring back: no page, not in the strip.
    package init?(saved: BrowserSavedPages?, open: Bool) {
        let urls = saved?.urls ?? []
        guard open || !urls.isEmpty else { return nil }
        self.init(pages: urls.map(\.absoluteString), active: saved?.active ?? 0, open: open, marks: saved?.savedMarks)
    }

    /// The addresses that still read as URLs, and which shows among them;
    /// each kept with its own marks.
    package var restorable: BrowserSavedPages? {
        var urls: [URL] = []
        var kept: [BrowserPageMark] = []
        for (index, text) in pages.enumerated() {
            guard let url = URL(string: text) else { continue }
            urls.append(url)
            kept.append(marks.flatMap { $0.indices.contains(index) ? $0[index] : nil } ?? BrowserPageMark())
        }
        guard !urls.isEmpty else { return nil }
        return BrowserSavedPages(urls: urls, active: min(max(active, 0), urls.count - 1), marks: kept.allSatisfy(\.isEmpty) ? [] : kept)
    }

    /// One page as the session judges it: its address, whether it is
    /// private, and what the person gave it — a name, a pin — and whether
    /// it is suspended.
    package struct Page: Equatable, Sendable {
        package let url: URL?
        package let isPrivate: Bool
        package let mark: BrowserPageMark

        package init(url: URL?, isPrivate: Bool, mark: BrowserPageMark = BrowserPageMark()) {
            self.url = url
            self.isPrivate = isPrivate
            self.mark = mark
        }
    }

    /// What a browser's pages leave in the session file: every page but a
    /// private one, a page with no address, a file's and `about:`/`data:`
    /// pages; the one showing kept showing — or, if it isn't kept, the kept
    /// page before it. Nil when none is kept.
    package static func kept(_ pages: [Page], active: Int) -> BrowserSavedPages? {
        var urls: [URL] = []
        var marks: [BrowserPageMark] = []
        var shown = 0
        for (index, page) in pages.enumerated() {
            guard !page.isPrivate, let url = page.url, !url.isFileURL, url.scheme != "about", url.scheme != "data" else { continue }
            if index <= active { shown = urls.count }
            urls.append(url)
            marks.append(page.mark)
        }
        guard !urls.isEmpty else { return nil }
        // The page that shows comes back loaded: never suspended.
        let showing = min(shown, urls.count - 1)
        marks[showing].suspended = nil
        return BrowserSavedPages(urls: urls, active: showing, marks: marks.allSatisfy(\.isEmpty) ? [] : marks)
    }
}

/// A browser's pages as a session keeps them (a tab's or the Browser
/// Page's): their addresses, which shows, and each one's marks.
package struct BrowserSavedPages: Equatable, Sendable {
    package var urls: [URL]
    package var active: Int
    /// In `urls`' order; empty when no page has one.
    package var marks: [BrowserPageMark]

    package init(urls: [URL], active: Int, marks: [BrowserPageMark] = []) {
        self.urls = urls
        self.active = active
        self.marks = marks
    }

    /// The marks of the page at `index`: none when there are none.
    package func mark(at index: Int) -> BrowserPageMark { marks.indices.contains(index) ? marks[index] : BrowserPageMark() }

    /// The session file's words for them: absent when no page has a mark.
    package var savedMarks: [BrowserPageMark]? { marks.allSatisfy(\.isEmpty) ? nil : marks }

    /// A session file's pages back: its addresses that read as URLs, each
    /// with its marks; nil when none does.
    package init?(pages: [String], active: Int?, marks: [BrowserPageMark]?) {
        let saved = BrowserPageSession(pages: pages, active: active ?? 0, open: false, marks: marks).restorable
        guard let saved else { return nil }
        self = saved
    }
}

/// What the person gave a page that a session keeps (never a Private
/// Page's — none of it is kept): the name it shows instead of the page's
/// title, whether it is pinned first in the strip, whether it was
/// suspended. Each absent when not set, so a session file says only what
/// was done.
package struct BrowserPageMark: Codable, Equatable, Sendable {
    package var title: String?
    package var pinned: Bool?
    package var suspended: Bool?
    /// Its browser profile; absent for Default's — and in older files,
    /// whose pages are Default's.
    package var profile: String?

    package init(title: String? = nil, pinned: Bool = false, suspended: Bool = false, profile: String? = nil) {
        self.title = title.flatMap { $0.isEmpty ? nil : $0 }
        self.pinned = pinned ? true : nil
        self.suspended = suspended ? true : nil
        self.profile = profile == BrowserProfile.defaultID ? nil : profile
    }

    package var isPinned: Bool { pinned == true }
    package var isSuspended: Bool { suspended == true }
    package var isEmpty: Bool { title == nil && !isPinned && !isSuspended && profile == nil }
}
