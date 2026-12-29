import XCTest

@testable import Overterm

/// Where Shields apply (`BrowserShields`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserShieldsAnswerTests: XCTestCase {
    func testApplies() {
        let addresses = [
            "https://news.example.com/a", "http://example.com", "http://localhost:3000/", "http://127.0.0.1:8080", "http://192.168.1.4/",
            "http://my-mac.local/", "https://docs.rs/x", "https://api.docs.rs/", "about:blank", "file:///tmp/a.html", "https://Shop.Test/",
        ]
        let settings: [(Bool, [String], [String])] = [
            (true, [], []), (false, [], []), (true, ["docs.rs"], []), (true, [], ["*.docs.rs"]), (true, [], ["*"]), (true, ["shop.test"], ["docs.rs"]),
        ]
        var cases: [SharedAnswers.Case] = []
        for address in addresses {
            for (enabled, off, agents) in settings {
                let url = URL(string: address)
                cases.append(
                    SharedAnswers.Case(
                        ["url": address, "enabled": enabled, "off": off, "agents": agents],
                        [
                            "applies": BrowserShields.applies(to: url, enabled: enabled, siteOff: off, agentHosts: agents),
                            "site": BrowserShields.site(of: url).map { $0 as Any } ?? NSNull(),
                        ]))
            }
        }
        SharedAnswers.check("browser", "shields-applies", cases)
    }

    func testToggling() {
        let given: [(String, [String], Bool)] = [
            ("a.test", [], true), ("a.test", ["a.test"], true), ("A.test", ["a.test", "b.test"], false), ("c.test", ["a.test"], false),
        ]
        SharedAnswers.check(
            "browser", "shields-toggling",
            given.map { site, list, off in
                SharedAnswers.Case(["site": site, "list": list, "off": off], BrowserShields.toggling(site, in: list, off: off))
            })
    }
}
