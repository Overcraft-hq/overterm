import XCTest

@testable import OvertermDatabase

/// What a label's or a tag's value in the panel queries
/// (`DatabaseSession.selector`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). Every name and value here is made up.
final class DatabaseObservabilitySelectorAnswerTests: XCTestCase {
    func testSelectors() {
        let kinds: [(String, DatabaseKind)] = [("prometheus", .prometheus), ("loki", .loki), ("tempo", .tempo)]
        let pairs = [
            ("app", "api"), ("service.name", "shop"), ("resource.service.name", "shop"), ("status", "error"), ("span:status", "ok"),
            ("kind", "server"), ("span:name", "GET /"), ("job", "a\"b\\c"), ("env", ""),
        ]
        var cases: [SharedAnswers.Case] = []
        for (raw, kind) in kinds {
            for (name, value) in pairs {
                cases.append(
                    SharedAnswers.Case(["kind": raw, "name": name, "value": value], DatabaseSession.selector(kind, name: name, value: value)))
            }
        }
        SharedAnswers.check("database", "observability-selector", cases)
    }
}
