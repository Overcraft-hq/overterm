import XCTest

@testable import Overterm

/// The browser's history and downloads, pure (`BrowserHistory`,
/// `BrowserDownloadNaming`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserHistoryAnswerTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    func testRecords() {
        let given = [
            "https://example.com/a", "http://localhost:5173/", "HTTPS://Example.com/", "https://user:pw@example.com/x?q=1#f", "file:///tmp/a.html",
            "about:blank", "data:text/html,hi", "ftp://example.com/", "blob:https://example.com/1",
        ]
        var cases: [SharedAnswers.Case] = []
        for address in given {
            for (isPrivate, agent, enabled) in [(false, false, true), (true, false, true), (false, true, true), (false, false, false)] {
                let url = URL(string: address)
                cases.append(
                    SharedAnswers.Case(
                        ["url": address, "private": isPrivate, "agent": agent, "enabled": enabled],
                        [
                            "records": BrowserHistory.records(url, isPrivate: isPrivate, agentDriven: agent, enabled: enabled),
                            "visitable": BrowserAddressBook.visitable(url).map { $0 as Any } ?? NSNull(),
                        ]))
            }
        }
        SharedAnswers.check("browser", "history-records", cases)
    }

    func testFrecency() {
        let days: [[Double]] = [[], [0], [0, 1, 2], [5], [20], [40], [100], [0, 3.9, 4, 13.9, 14, 30.9, 31, 89.9, 90, 400, 500]]
        var cases: [SharedAnswers.Case] = []
        for ages in days {
            for (count, typed) in [(1, 0), (3, 1), (20, 20), (2, 5)] {
                let visits = ages.map { now.addingTimeInterval(-$0 * 86_400) }
                let score = BrowserHistory.frecency(visits: visits, visitCount: count, typedCount: typed, now: now)
                cases.append(SharedAnswers.Case(["ages": ages, "count": count, "typed": typed], score))
            }
        }
        SharedAnswers.check("browser", "history-frecency", cases)
    }

    private func entries() -> [BrowserHistory.Entry] {
        [
            .init(id: 1, url: "https://github.com/overcraft/overterm", title: "Overterm on GitHub", visitCount: 9, lastVisit: now.addingTimeInterval(-3600), frecency: 900),
            .init(id: 2, url: "https://www.google.com/search?q=rust", title: "rust - Google Search", visitCount: 2, lastVisit: now.addingTimeInterval(-86_400 * 20), frecency: 200),
            .init(id: 3, url: "http://localhost:5173/", title: "Vite App", visitCount: 30, lastVisit: now.addingTimeInterval(-60), frecency: 3000),
            .init(id: 4, url: "https://docs.rs/gpui/latest/gpui/", title: "gpui - Rust", visitCount: 4, lastVisit: now.addingTimeInterval(-86_400 * 100), frecency: 5000),
            .init(id: 5, url: "https://github.com/zed-industries/zed", title: "Zed", visitCount: 1, lastVisit: now.addingTimeInterval(-86_400 * 2), frecency: 100),
            .init(id: 6, url: "https://Ünicode.example/çay", title: "Çay Saati", visitCount: 1, lastVisit: now, frecency: 50),
        ]
    }

    func testMatches() {
        let typed = ["git", "github over", "over", "rust", "goo", "local 5173", "5173", "zed git", "nothing", "", "  ", "çay", "SAAT", "docs.rs/gp", "www"]
        let all = entries()
        SharedAnswers.check(
            "browser", "history-matches",
            typed.map { text in
                let words = BrowserHistory.words(text)
                return SharedAnswers.Case(
                    text,
                    [
                        "words": words, "fts": BrowserHistory.ftsQuery(words).map { $0 as Any } ?? NSNull(),
                        "matches": all.filter { BrowserHistory.matches($0, words: words) }.map(\.id),
                        "ranked": BrowserHistory.ranked(all, typed: text, now: now, limit: 3).map(\.id),
                    ])
            })
    }

    func testRanks() {
        SharedAnswers.check("browser", "history-rank", entries().map { SharedAnswers.Case($0.id, BrowserHistory.rank($0, now: now)) })
    }

    func testInlineCompletion() {
        let typed = ["g", "gi", "github.com/z", "github.com/", "Loc", "localhost:5173/", "https://git", "www.goo", "doc", "x", "", "git hub", "GITHUB.COM/O"]
        let ranked = entries().sorted { BrowserHistory.rank($0, now: now) > BrowserHistory.rank($1, now: now) }
        SharedAnswers.check(
            "browser", "history-inline",
            typed.map { text in SharedAnswers.Case(text, BrowserHistory.inlineCompletion(for: text, among: ranked).map { $0 as Any } ?? NSNull()) })
    }

    func testBare() {
        let given = ["https://www.Example.com/a", "http://x.test", "file:///tmp/a", "HTTPS://WWW.", "ftp://www.a", "www.b.c", "httpsx://a"]
        SharedAnswers.check("browser", "history-bare", given.map { SharedAnswers.Case($0, BrowserHistory.bare($0)) })
    }

    func testDownloadNames() {
        let given: [(String, String?)] = [
            ("report.pdf", nil), ("../../etc/passwd", nil), ("a/b\\c:d.txt", nil), (".hidden", nil), ("  - spaced .txt ", nil), ("", "https://a.test/files/data.csv"),
            ("", "https://a.test/"), ("", nil), ("\u{202E}gpj.exe", nil), ("tab\there\n.txt", nil), (String(repeating: "a", count: 250) + ".tar.gz", nil),
            (String(repeating: "b", count: 250) + ".averyveryverylongextension", nil), (String(repeating: "ç", count: 210), nil), ("...", "https://a.test/x%20y.zip"),
        ]
        SharedAnswers.check(
            "browser", "download-name",
            given.map { name, url in
                SharedAnswers.Case(["suggested": name, "url": url.map { $0 as Any } ?? NSNull()] as [String: Any], BrowserDownloadNaming.safeName(name, fallback: url.flatMap(URL.init(string:))))
            })
    }

    func testDownloadUnique() {
        let given: [(String, [String])] = [
            ("a.pdf", []), ("a.pdf", ["a.pdf"]), ("a.pdf", ["a.pdf", "a 2.pdf"]), ("README", ["README"]), ("x.tar.gz", ["x.tar.gz", "x.tar 2.gz"]),
        ]
        let folder = URL(fileURLWithPath: "/downloads")
        SharedAnswers.check(
            "browser", "download-unique",
            given.map { name, there in
                let place = BrowserDownloadNaming.unique(name, in: folder) { there.contains($0.lastPathComponent) }
                return SharedAnswers.Case(["name": name, "there": there], place.lastPathComponent)
            })
    }

    func testDownloadAttachment() {
        let given: [[String: String]] = [
            [:], ["Content-Disposition": "attachment; filename=a.pdf"], ["content-disposition": "  Attachment"], ["Content-Disposition": "inline"],
            ["Content-Type": "application/pdf"],
        ]
        SharedAnswers.check(
            "browser", "download-attachment",
            given.map { SharedAnswers.Case($0, BrowserDownloadNaming.isAttachment($0)) })
    }
}
