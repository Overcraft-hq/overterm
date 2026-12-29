import XCTest

@testable import OvertermDatabase

/// What a connection lets agents do (`DatabaseAgentAccess`): its words, its
/// class's default, and whether a read goes ahead, is asked or is refused,
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseAgentAccessAnswerTests: XCTestCase {
    func testAccess() {
        var cases: [SharedAnswers.Case] = []
        for access in DatabaseAgentAccess.allCases {
            for (what, name) in [("a query", "Shop"), ("its server's sessions and statements", "Prod “main”")] {
                let gate: Any =
                    switch access.gate(reading: what, on: name) {
                    case .allowed: "allowed"
                    case .asked: "asked"
                    case .refused(let words): ["refused": words]
                    }
                cases.append(
                    SharedAnswers.Case(["access": access.rawValue, "what": what, "name": name], ["title": access.title, "said": access.said, "gate": gate]))
            }
        }
        for production in [false, true] {
            cases.append(SharedAnswers.Case(["standard": production], DatabaseAgentAccess.standard(production: production).rawValue))
        }
        cases.append(SharedAnswers.Case(["closed": "Billing"], DatabaseAgentAccess.closed("Billing")))
        SharedAnswers.check("database", "agent-access", cases)
    }
}
