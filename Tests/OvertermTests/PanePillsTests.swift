import Foundation
import XCTest

@testable import Overterm
@testable import OvertermShell

/// A pane header's port pills (ACT-U10) and Open This Pane's Server
/// (ACT-U9): at most three pills, past that two and a "+N"; one server
/// opened at once, several chosen among. Every name is invented.
final class PanePillsTests: XCTestCase {
    private func port(_ number: Int, host: String? = "localhost") -> ListeningPort {
        ListeningPort(pid: pid_t(4000 + number), process: "acme-\(number)", port: number, address: "127.0.0.1", start: 1, host: host)
    }

    func testThreePillsFitAndMoreFoldIntoPlusN() {
        let three = [port(3000), port(3001), port(3002)]
        XCTAssertEqual(PanePills.split(three).shown.map(\.port), [3000, 3001, 3002])
        XCTAssertTrue(PanePills.split(three).more.isEmpty)
        let five = three + [port(3003), port(3004)]
        let split = PanePills.split(five)
        XCTAssertEqual(split.shown.map(\.port), [3000, 3001])
        XCTAssertEqual(split.more.map(\.port), [3002, 3003, 3004])
        XCTAssertEqual(PanePills.moreTitle(split.more), "+3")
    }

    func testAPortBeingFreedStaysInSight() {
        let five = [port(3000), port(3001), port(3002), port(3003), port(3004)]
        let freeing = PortFreeing(pane: ObjectIdentifier(self), port: 3004, proto: "tcp", state: .freeing)
        let split = PanePills.split(five, freeing: [freeing])
        XCTAssertEqual(split.shown.map(\.port), [3000, 3004], "in the list's order, the freed one among them")
        XCTAssertEqual(split.more.map(\.port), [3001, 3002, 3003])
    }

    func testOpeningThePanesServer() {
        XCTAssertEqual(PanePills.open([]), .none)
        XCTAssertEqual(PanePills.open([port(3000, host: nil)]), .none, "a link-local address has no URL")
        XCTAssertEqual(PanePills.open([port(3000), port(3001, host: nil)]), .one(port(3000)))
        XCTAssertEqual(PanePills.open([port(3000), port(3001)]), .choose([port(3000), port(3001)]))
        XCTAssertEqual(PanePills.choiceTitle(port(3000)), ":3000 acme-3000 — http://localhost:3000")
    }
}
