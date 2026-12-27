import XCTest

@testable import OvertermCore

/// Which links Overterm's browser takes, what was typed in its address as
/// a URL, where a link goes among a tab's pages (`BrowserLinks`) and the
/// search engines' addresses (`BrowserSearchEngine`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). Every address here is made up.
final class BrowserLinksAnswerTests: XCTestCase {
    static let links = [
        "http://localhost:3000/", "https://LOCALHOST/", "http://127.0.0.1:8080", "http://127.9.9.9/", "http://0.0.0.0:4000", "http://[::1]:5173/",
        "http://[::]:1/", "http://app.localhost/", "http://printer.local", "http://site.test/", "http://10.1.2.3/", "http://172.16.0.1/",
        "http://172.31.255.255/", "http://172.32.0.1/", "http://192.168.0.10/", "http://192.169.0.1/", "http://8.8.8.8/", "https://example.test.com/",
        "https://example.com/docs", "ftp://localhost/", "file:///tmp/x.html", "mailto:x@example.com", "about:blank", "http://1.2.3/",
        "http://01.2.3.4/", "http://10.0.0.1.5/", "localhost:3000", "http://", "https://user@localhost/",
    ]

    func testWhichLinksOpenInside() {
        SharedAnswers.check(
            "browser", "links",
            Self.links.map { text in
                guard let url = URL(string: text) else { return SharedAnswers.Case(text, NSNull()) }
                var answer: [String: Any] = ["isLocal": BrowserLinks.isLocal(url)]
                for policy in BrowserLinks.Policy.allCases { answer[policy.rawValue] = BrowserLinks.opensInside(url, policy: policy) }
                return SharedAnswers.Case(text, answer)
            })
    }

    func testTypedAddresses() {
        let typed = [
            "", "   ", "localhost:3000", "localhost", "localhost/app", ":3000", ":abc", "example.com", "example.com:8443", "example.com/a b",
            "docs.rs/serde", "https://example.com/x?y=1", "HTTP://LOCALHOST:1/", "file:///Users/me/a.html", "about:blank", "ftp://x.test/",
            "192.168.1.5:8000", "10.0.0.1", "app.local", "how to center a div", "rust & go = ?", "c++ #include", "100%", "ünicode arama",
            "foo:bar", "mailto:me@example.com", "javascript:alert(1)", "a.b", "[::1]:3000", "  example.org  ", "x", "emoji 🎉", "café.test",
        ]
        var cases: [SharedAnswers.Case] = []
        for text in typed {
            cases.append(SharedAnswers.Case(["typed": text], BrowserLinks.url(fromTyped: text)?.absoluteString ?? NSNull()))
        }
        for engine in BrowserSearchEngine.allCases {
            cases.append(
                SharedAnswers.Case(["typed": "how to center a div", "engine": engine.rawValue], BrowserLinks.url(fromTyped: "how to center a div", engine: engine)?.absoluteString ?? NSNull()))
            cases.append(SharedAnswers.Case(["label": engine.rawValue], engine.label))
            cases.append(SharedAnswers.Case(["search": "a&b=c?d#e+f/g:h@i ~!'()*,;$%", "engine": engine.rawValue], engine.url(for: "a&b=c?d#e+f/g:h@i ~!'()*,;$%")?.absoluteString ?? NSNull()))
        }
        SharedAnswers.check("browser", "typed-url", cases)
    }

    func testPlacement() {
        let pagesSets: [[String?]] = [
            [], [nil], ["http://localhost:3000/"], ["https://docs.example.test/a", "http://localhost:3000/app"],
            ["http://localhost:3000/x", "http://localhost:3000/y"], ["https://docs.example.test:443/guide", nil, "http://localhost:80/"],
            ["file:///tmp/a.html", "http://LOCALHOST:3000/"],
        ]
        let links = [
            "http://localhost:3000/", "http://localhost:3000/app", "https://docs.example.test/guide", "http://localhost/", "http://localhost:4000/",
            "file:///tmp/b.html", "https://docs.example.test:8443/",
        ]
        var cases: [SharedAnswers.Case] = []
        for pages in pagesSets {
            for active in [-1, 0, 1, 5] {
                for link in links {
                    let placement = BrowserLinks.placement(for: URL(string: link)!, pages: pages.map { $0.flatMap(URL.init(string:)) }, active: active)
                    let said: Any
                    switch placement {
                    case .load(let index): said = ["load": index]
                    case .show(let index): said = ["show": index]
                    case .new: said = "new"
                    }
                    cases.append(SharedAnswers.Case(["pages": pages.map { $0 ?? NSNull() as Any }, "active": active, "link": link] as [String: Any], said))
                }
            }
        }
        SharedAnswers.check("browser", "placement", cases)
    }
}
