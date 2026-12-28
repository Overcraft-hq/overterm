import XCTest

@testable import Overterm

/// What a site may use and what a page's request gets
/// (`BrowserSitePermissions`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserSitePermissionsAnswerTests: XCTestCase {
    func testOutcomes() {
        let given: [([String], Bool)] = [
            ([], false), ([], true), (["allow"], false), (["allow"], true), (["block"], false), (["ask"], false), (["allow", "allow"], false),
            (["allow", "ask"], false), (["allow", "block"], false), (["ask", "block"], true),
        ]
        SharedAnswers.check(
            "browser", "permission-outcome",
            given.map { decisions, driving in
                let outcome = BrowserSitePermissions.outcome(
                    decisions.map { BrowserSitePermissions.Decision(rawValue: $0)! }, agentDriving: driving)
                let said: String
                switch outcome {
                case .grant: said = "grant"
                case .deny: said = "deny"
                case .ask: said = "ask"
                case .refusedForAgent: said = "refusedForAgent"
                }
                return SharedAnswers.Case(["decisions": decisions, "driving": driving], said)
            })
    }

    func testSites() {
        let given = [
            "https://Meet.Example.com/room", "http://localhost:3000/", "https://a.test:443/", "http://a.test:80/x", "https://a.test:8443",
            "file:///tmp/a", "about:blank", "http://[::1]:8080/", "data:text/html,hi",
        ]
        SharedAnswers.check(
            "browser", "permission-site",
            given.map { SharedAnswers.Case($0, BrowserSitePermissions.site(of: URL(string: $0)) ?? NSNull()) })
    }

    func testRefusals() {
        SharedAnswers.check(
            "browser", "permission-refusal",
            BrowserSitePermissions.Kind.allCases.map {
                SharedAnswers.Case(
                    $0.rawValue, ["refusal": BrowserSitePermissions.agentRefusal($0, site: "https://meet.test"), "title": $0.title, "noun": $0.noun])
            })
    }

    func testBook() {
        var book = BrowserSitePermissions.Book()
        let steps: [[String]] = [
            ["set", "allow", "camera", "https://b.test", "default"], ["set", "block", "microphone", "https://a.test", "default"],
            ["set", "allow", "camera", "https://a.test", "default"], ["set", "allow", "camera", "https://a.test", "work"],
            ["set", "ask", "camera", "https://b.test", "default"], ["set", "block", "camera", "https://a.test", "default"],
            ["forget", "https://a.test", "work"], ["set", "allow", "notifications", "https://c.test", "default"],
            ["forget", "https://a.test", "default"],
        ]
        var cases: [SharedAnswers.Case] = []
        for (at, step) in steps.enumerated() {
            if step[0] == "set" {
                book.set(
                    BrowserSitePermissions.Decision(rawValue: step[1])!, BrowserSitePermissions.Kind(rawValue: step[2])!, site: step[3],
                    profile: step[4])
            } else {
                book.forget(site: step[1], profile: step[2])
            }
            func entries(_ profile: String) -> [[String]] {
                book.entries(profile: profile).map { [$0.site, $0.kind.rawValue, $0.decision.rawValue] }
            }
            cases.append(
                SharedAnswers.Case(
                    ["step": at, "do": step],
                    [
                        "default": entries("default"), "work": entries("work"),
                        "camera a": book.decision(.camera, site: "https://a.test", profile: "default").rawValue,
                    ]))
        }
        SharedAnswers.check("browser", "permission-book", cases)
    }
}
