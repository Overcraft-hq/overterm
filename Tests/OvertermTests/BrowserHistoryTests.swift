import AppKit
import XCTest

@testable import Overterm

/// Browser history: what is recorded, frecency, matching, the inline
/// completion, retention and the store's queries.
final class BrowserHistoryTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private func days(_ n: Double) -> Date { now.addingTimeInterval(-n * 86_400) }

    func testOnlyAPersonsWebPagesAreRecorded() {
        let web = URL(string: "https://news.example.com/a")!
        XCTAssertTrue(BrowserHistory.records(web, isPrivate: false, agentDriven: false))
        XCTAssertFalse(BrowserHistory.records(web, isPrivate: true, agentDriven: false), "never a Private Page")
        XCTAssertFalse(BrowserHistory.records(web, isPrivate: false, agentDriven: true), "never a page an agent drove")
        XCTAssertFalse(BrowserHistory.records(web, isPrivate: false, agentDriven: false, enabled: false), "history off")
        XCTAssertFalse(BrowserHistory.records(URL(string: "file:///tmp/a.html"), isPrivate: false, agentDriven: false))
        XCTAssertFalse(BrowserHistory.records(URL(string: "about:blank"), isPrivate: false, agentDriven: false))
    }

    func testFrecencyFavoursFrequentAndRecent() {
        let often = BrowserHistory.frecency(visits: [days(1), days(2), days(3)], visitCount: 3, typedCount: 0, now: now)
        let once = BrowserHistory.frecency(visits: [days(1)], visitCount: 1, typedCount: 0, now: now)
        let old = BrowserHistory.frecency(visits: [days(200), days(201), days(202)], visitCount: 3, typedCount: 0, now: now)
        let typed = BrowserHistory.frecency(visits: [days(1)], visitCount: 1, typedCount: 1, now: now)
        XCTAssertGreaterThan(often, once)
        XCTAssertGreaterThan(often, old, "the same visits, months ago, rank lower")
        XCTAssertGreaterThan(typed, once, "typed counts double")
        XCTAssertEqual(BrowserHistory.frecency(visits: [], visitCount: 0, typedCount: 0, now: now), 0)
        let stale = BrowserHistory.Entry(url: "https://a.com/", lastVisit: days(120), frecency: 1000)
        let fresh = BrowserHistory.Entry(url: "https://b.com/", lastVisit: days(1), frecency: 600)
        XCTAssertGreaterThan(BrowserHistory.rank(fresh, now: now), BrowserHistory.rank(stale, now: now), "a page left for months sinks")
    }

    func testMatchingOnWordsAndPrefixes() {
        let entry = BrowserHistory.Entry(url: "https://github.com/Overcraft-hq/overterm/pull/463", title: "Browser UX by someone", lastVisit: now)
        XCTAssertTrue(BrowserHistory.matches(entry, words: ["git"]), "an address prefix")
        XCTAssertTrue(BrowserHistory.matches(entry, words: ["brow", "ux"]), "title words' starts, all of them")
        XCTAssertTrue(BrowserHistory.matches(entry, words: ["pull/46"]), "anywhere in the address")
        XCTAssertFalse(BrowserHistory.matches(entry, words: ["rowser"]), "inside a title word: no")
        XCTAssertFalse(BrowserHistory.matches(entry, words: ["git", "gitlab"]))
        XCTAssertEqual(BrowserHistory.ftsQuery(["git", "pull/46"]), "\"git\"* AND \"pull\"* AND \"46\"*")
        let ranked = BrowserHistory.ranked(
            [
                BrowserHistory.Entry(id: 1, url: "https://docs.github.com/", title: "Docs", lastVisit: now, frecency: 900),
                BrowserHistory.Entry(id: 2, url: "https://github.com/", title: "GitHub", lastVisit: now, frecency: 100),
            ], typed: "github", now: now, limit: 5)
        XCTAssertEqual(ranked.map(\.id), [2, 1], "an address starting with what was typed first, then by rank")
    }

    func testInlineCompletionCompletesTheHostThenTheAddress() {
        let entries = [
            BrowserHistory.Entry(url: "https://github.com/Overcraft-hq/overterm", lastVisit: now),
            BrowserHistory.Entry(url: "https://www.gitlab.com/x", lastVisit: now),
        ]
        XCTAssertEqual(BrowserHistory.inlineCompletion(for: "git", among: entries), "github.com", "the host first")
        XCTAssertEqual(BrowserHistory.inlineCompletion(for: "GitHub.com/o", among: entries), "GitHub.com/overcraft-hq/overterm", "what was typed, as typed")
        XCTAssertEqual(BrowserHistory.inlineCompletion(for: "gitl", among: entries), "gitlab.com", "without www.")
        XCTAssertNil(BrowserHistory.inlineCompletion(for: "github.com/Overcraft-hq/overterm", among: entries), "nothing left to add")
        XCTAssertNil(BrowserHistory.inlineCompletion(for: "git hub", among: entries), "words: no completion")
        XCTAssertNil(BrowserHistory.inlineCompletion(for: "", among: entries))
    }

    func testDaysAndRanges() {
        let calendar = Calendar(identifier: .gregorian)
        let entries = [
            BrowserHistory.Entry(id: 1, url: "https://a.com/", lastVisit: now), BrowserHistory.Entry(id: 2, url: "https://b.com/", lastVisit: days(1)),
            BrowserHistory.Entry(id: 3, url: "https://c.com/", lastVisit: now.addingTimeInterval(-60)),
        ]
        let grouped = BrowserHistory.days(entries, calendar: calendar)
        XCTAssertEqual(grouped.map { $0.entries.map(\.id) }, [[1, 3], [2]])
        XCTAssertEqual(BrowserHistory.dayTitle(grouped[0].day, now: now, calendar: calendar), "Today")
        XCTAssertEqual(BrowserHistory.dayTitle(grouped[1].day, now: now, calendar: calendar), "Yesterday")
        XCTAssertEqual(BrowserHistory.Range.lastHour.start(now: now), now.addingTimeInterval(-3600))
        XCTAssertNil(BrowserHistory.Range.all.start(now: now))
        XCTAssertEqual(BrowserHistory.retentionCutoff(days: 90, now: now), days(90))
    }

    private func store() -> BrowserHistoryStore {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("history-\(UUID().uuidString).sqlite")
        addTeardownBlock { try? FileManager.default.removeItem(at: file) }
        return BrowserHistoryStore(url: file)
    }

    func testTheStoreRecordsRanksAndFinds() throws {
        let history = store()
        XCTAssertTrue(history.isOpen)
        let attributes = try FileManager.default.attributesOfItem(atPath: history.url.path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600, "readable by its owner alone")
        history.record(url: "https://github.com/a", title: "", profile: "default", at: days(3))
        history.record(url: "https://github.com/a", title: "Repo A", profile: "default", at: days(3).addingTimeInterval(5))
        history.record(url: "https://github.com/a", title: "Repo A", profile: "default", at: days(1))
        history.record(url: "https://github.com/b", title: "Repo B", profile: "default", at: days(2))
        history.record(url: "https://mail.example/inbox", title: "Inbox", profile: "WORK", at: days(1))
        let found = history.suggestions(for: "repo", profile: "default", now: now)
        XCTAssertEqual(found.map(\.url), ["https://github.com/a", "https://github.com/b"], "two visits before one")
        XCTAssertEqual(found.first?.visitCount, 2, "a load within the window is one visit, its title kept")
        XCTAssertEqual(found.first?.title, "Repo A")
        XCTAssertEqual(history.suggestions(for: "github.com/b", profile: "default", now: now).first?.url, "https://github.com/b", "an address prefix")
        XCTAssertEqual(history.suggestions(for: "inbox", profile: "default", now: now), [], "per profile")
        XCTAssertEqual(history.suggestions(for: "inbox", profile: nil, now: now).count, 1, "every profile's")
        XCTAssertEqual(history.recent(profile: "default").map(\.url), ["https://github.com/a", "https://github.com/b"], "newest first")
        XCTAssertEqual(history.recent(profile: nil, search: "inb").count, 1)
    }

    func testClearingAndRetention() {
        let history = store()
        history.record(url: "https://old.example/", title: "Old", profile: "default", at: days(100))
        history.record(url: "https://new.example/", title: "New", profile: "default", at: now.addingTimeInterval(-60))
        history.record(url: "https://work.example/", title: "Work", profile: "WORK", at: now.addingTimeInterval(-60))
        history.prune(before: BrowserHistory.retentionCutoff(days: 90, now: now), now: now)
        XCTAssertEqual(history.recent(profile: nil).map(\.url).sorted(), ["https://new.example/", "https://work.example/"], "older than 90 days: gone")
        history.clear(since: BrowserHistory.Range.lastHour.start(now: now), profile: "default", now: now)
        XCTAssertEqual(history.recent(profile: nil).map(\.url), ["https://work.example/"], "the last hour of one profile")
        history.record(url: "https://a.site.com/1", title: "1", profile: "WORK", at: now)
        history.deleteSite("a.site.com", profile: "WORK")
        XCTAssertEqual(history.count(), 1)
        let id = history.recent(profile: "WORK").first!.id
        history.delete(id)
        XCTAssertEqual(history.count(), 0)
    }

    func testOmniboxOrder() {
        let typed = "git"
        let rows = BrowserOmnibox.rows(
            typed: typed, pages: [.init(title: "GitHub issues", url: URL(string: "https://github.com/issues"))],
            servers: [.init(url: URL(string: "http://localhost:4000/")!, endpoint: "localhost:4000", process: "gitea", port: 4000, kind: .process)],
            saved: [BrowserAddressBook.Entry(url: "https://gitlab.com/", title: "GitLab", date: now)],
            history: [BrowserHistory.Entry(id: 7, url: "https://git-scm.com/docs", title: "Git docs", lastVisit: now)],
            search: URL(string: "https://duckduckgo.com/?q=git"), engine: "DuckDuckGo")
        XCTAssertEqual(rows.map(\.kind), [.page(0), .server, .saved, .history(7), .search])
        XCTAssertEqual(rows.first?.detail, "Switch to Page")
        XCTAssertEqual(BrowserOmnibox.rows(typed: " ", pages: [], servers: [], saved: [], history: [], search: nil, engine: ""), [])
    }

    @MainActor
    func testTheSettings() {
        XCTAssertEqual(SettingsSchema.byKey["browser.history"]?.defaultValue, .bool(true))
        XCTAssertEqual(SettingsSchema.byKey["browser.historyDays"]?.defaultValue, .int(90))
        XCTAssertEqual(Settings.shared.browserHistoryDays, 90)
        XCTAssertEqual(KeyCommands.byID["browser.history"]?.defaultKey, "cmd+y")
        XCTAssertTrue(AppEnvironment.browserHistoryFile.path.hasPrefix(AppEnvironment.supportDirectory.path), "an isolated run's own")
    }

    /// The suggestions panel in the chrome's colours, whatever the system's
    /// appearance: opaque, the theme's light or dark, the grey line 4.5:1
    /// on the background and on the picked row (7:1 at high contrast).
    @MainActor
    func testTheSuggestionsReadInEveryTheme() {
        func rgb(_ hex: Int) -> NSColor {
            NSColor(srgbRed: CGFloat(hex >> 16 & 0xff) / 255, green: CGFloat(hex >> 8 & 0xff) / 255, blue: CGFloat(hex & 0xff) / 255, alpha: 1)
        }
        let themes: [(String, Int, Int, Bool)] = [
            ("Catppuccin Mocha", 0x1e1e2e, 0xcdd6f4, true), ("Catppuccin Latte", 0xeff1f5, 0x4c4f69, false),
            ("dim grey on black", 0x000000, 0x5a5a5a, true), ("Solarized Light", 0xfdf6e3, 0x657b83, false), ("blue, light to the chrome as the window is", 0x0000aa, 0xaaaaaa, false),
        ]
        for (name, background, foreground, dark) in themes {
            for high in [false, true] {
                let chrome = ChromeTheme(background: rgb(background), foreground: rgb(foreground), highContrast: high)
                let colors = BrowserOmniboxPanel.Colors(chrome)
                XCTAssertEqual(colors.isDark, dark, name)
                XCTAssertEqual(colors.isDark, chrome.isDark, "\(name): the window's appearance")
                XCTAssertEqual(colors.appearance?.name, dark ? .darkAqua : .aqua, name)
                XCTAssertEqual(colors.background.alphaComponent, 1, name)
                let ground = BrowserOmniboxPanel.Colors.rgb(colors.background)
                let picked = BrowserOmniboxPanel.Colors.rgb(colors.highlight)
                XCTAssertNotEqual(ground, picked, "\(name): the picked row shows")
                let floor = high ? 7.0 : 4.5
                for (what, color) in [("title", colors.text), ("detail", colors.detail)] {
                    let alpha = Double(color.alphaComponent)
                    let c = BrowserOmniboxPanel.Colors.rgb(color)
                    for (on, g) in [("background", ground), ("picked row", picked)] {
                        let ratio = ChromeContrast.ratio(c.over(g, alpha: alpha), g)
                        XCTAssertGreaterThanOrEqual(ratio, min(floor, ChromeContrast.reachable(on: [ground, picked])) - 0.01, "\(name) \(what) on the \(on), high \(high)")
                    }
                }
            }
        }
    }
}
