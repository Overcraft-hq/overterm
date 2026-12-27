import XCTest

@testable import Overterm
@testable import OvertermCore

/// The rules about the sites a web extension asks for
/// (`BrowserExtensionSites`: match patterns, what a page's site is
/// granted, an answer kept, a day's grant gone), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). Every site here is made up.
final class BrowserExtensionSitesAnswerTests: XCTestCase {
    static let now = Date(timeIntervalSince1970: 1_800_000_000)

    static let urls = [
        "https://example.test/", "http://example.test:8080/a/b?x=1", "https://a.example.test/path/page.html", "https://example.test.evil/",
        "file:///Users/me/a.html", "ws://localhost:9000/s", "wss://x.test/", "about:blank", "ftp://example.test/", "https://EXAMPLE.test/Docs",
        "http://[::1]:3000/", "https://example.test/p%20q", "data:text/html,x",
    ]

    func testPatterns() {
        let patterns = [
            "<all_urls>", "*://*/*", "https://*/*", "http://example.test/*", "*://example.test/*", "*://*.example.test/*", "https://example.test/a/*",
            "*://example.test:443/*", "https://*.example.test/path*", "*://example.test", "file:///*", "ws://*/*", "example.test", "*://[::1]/*",
            "*://example.test/*x=1", "https://example.test/Docs", "*://*/*.html",
        ]
        var cases: [SharedAnswers.Case] = []
        for text in Self.urls {
            let url = URL(string: text)!
            cases.append(
                SharedAnswers.Case(
                    text,
                    [
                        "matches": patterns.filter { BrowserExtensionSites.matches($0, url) }, "pattern": BrowserExtensionSites.pattern(for: url) ?? NSNull(),
                        "site": BrowserExtensionSites.site(of: url) ?? NSNull(),
                    ] as [String: Any]))
        }
        SharedAnswers.check("browser", "extension-patterns", cases)
    }

    static func json(_ record: BrowserExtensionRecord) -> [String: Any] {
        [
            "grants": record.grants.map { ["pattern": $0.pattern, "until": $0.until.map { $0.timeIntervalSince1970 } ?? NSNull()] as [String: Any] },
            "denied": record.denied,
        ]
    }

    func testAccessAndAnswers() {
        let records: [(String, [BrowserSiteGrant], [String])] = [
            ("none", [], []),
            (
                "granted", [BrowserSiteGrant(pattern: "*://example.test/*"), BrowserSiteGrant(pattern: "*://old.test/*", until: Self.now.addingTimeInterval(-1))],
                ["evil.test"]
            ),
            ("day", [BrowserSiteGrant(pattern: "*://example.test/*", until: Self.now.addingTimeInterval(3600))], ["a.example.test", "example.test"]),
            ("exact end", [BrowserSiteGrant(pattern: "<all_urls>", until: Self.now)], []),
        ]
        let requests: [[String]] = [[], ["<all_urls>"], ["*://*.example.test/*"], ["https://other.test/*"]]
        var cases: [SharedAnswers.Case] = []
        for (name, grants, denied) in records {
            let record = BrowserExtensionRecord(id: "x", path: "/x", name: name, grants: grants, denied: denied, added: Self.now)
            for text in Self.urls {
                let url = URL(string: text)!
                for requested in requests {
                    cases.append(
                        SharedAnswers.Case(
                            ["record": name, "url": text, "requested": requested],
                            "\(BrowserExtensionSites.access(record, requested: requested, url: url, now: Self.now))"))
                }
                for choice in BrowserSiteChoice.allCases {
                    cases.append(
                        SharedAnswers.Case(
                            ["record": name, "url": text, "choice": choice.rawValue],
                            Self.json(BrowserExtensionSites.answering(record, choice, for: url, now: Self.now))))
                }
            }
            cases.append(SharedAnswers.Case(["record": name, "pruned": true], Self.json(BrowserExtensionSites.pruned(record, now: Self.now))))
        }
        SharedAnswers.check("browser", "extension-access", cases)
    }
}
