import XCTest

@testable import Overterm
@testable import OvertermCore

/// SET-N1: the selected row's verbs as ⌘K rows — the menu's list, its
/// order, greyed with why, submenus flattened.
@MainActor
final class PaletteVerbsTests: XCTestCase {
    func testRowsFollowTheMenusOrderAndRunTheVerb() {
        var ran: [String] = []
        let verbs = [
            ResourceVerb(title: "Remove", symbol: "trash", place: .remove) { ran.append("remove") },
            ResourceVerb(title: "Pause", symbol: "pause", key: "p") { ran.append("pause") },
            ResourceVerb(title: "Stop", symbol: "stop.fill", place: .button, key: "s") { ran.append("stop") },
        ]
        let items = PaletteItem.verbs(of: ResourceSelection(subject: "web-1", verbs: verbs), page: "Docker")
        XCTAssertEqual(items.map(\.title), ["Stop", "Pause", "Remove"])
        XCTAssertEqual(items.map(\.group), [.selection, .selection, .selection])
        XCTAssertEqual(items[0].subtitle, "web-1  s")
        XCTAssertEqual(items[0].id, "v.Docker.Stop")
        XCTAssertNil(items[0].unavailable)
        items[2].perform(true, [:])
        XCTAssertEqual(ran, ["remove"])
    }

    func testAVerbThatCantBeDoneIsGreyedWithWhy() {
        let verbs = [ResourceVerb(title: "Shell in a Tab", symbol: "terminal", place: .button, key: "e", unavailable: "It isn't running.")]
        let items = PaletteItem.verbs(of: ResourceSelection(subject: "db", verbs: verbs), page: "Docker")
        XCTAssertEqual(items.count, 1)
        XCTAssertEqual(items[0].unavailable, "It isn't running.")
        XCTAssertEqual(items[0].subtitle, "db — It isn't running.")
    }

    func testASubmenusItemsAreRowsOfTheirOwn() {
        let verbs = [
            ResourceVerb(
                title: "Connect to Network", symbol: "network",
                children: [
                    ResourceVerb(title: "bridge", symbol: "circle"),
                    ResourceVerb(title: "backend", symbol: "circle", unavailable: "Already connected"),
                ]),
            ResourceVerb(title: "Scout", symbol: "shield", unavailable: "Not installed", children: [ResourceVerb(title: "Scan", symbol: "circle")]),
        ]
        let items = PaletteItem.verbs(of: ResourceSelection(subject: "web-1", verbs: verbs), page: "Docker")
        XCTAssertEqual(items.map(\.title), ["Connect to Network ▸ bridge", "Connect to Network ▸ backend", "Scout"])
        XCTAssertEqual(items.map(\.symbol), ["network", "network", "shield"])
        XCTAssertEqual(items.map(\.unavailable), [nil, "Already connected", "Not installed"])
    }

    func testRankedWithTheRestByTitle() {
        let model = PaletteModel()
        let verbs = [ResourceVerb(title: "Restart", symbol: "arrow.clockwise", place: .button, key: "r")]
        let rows = PaletteItem.verbs(of: ResourceSelection(subject: "web-1", verbs: verbs), page: "Docker")
        let other = PaletteItem(id: "a.x", group: .action, title: "New Tab", subtitle: nil, symbol: "plus") { _, _ in }
        model.reset(with: rows + [other])
        model.query = "restart"
        XCTAssertEqual(model.results.first?.id, "v.Docker.Restart")
    }
}
