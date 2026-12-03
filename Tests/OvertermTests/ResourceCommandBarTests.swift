import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore
@testable import OvertermDocker

/// CON-G4: `:` on Docker's and Activity's pages — a section by name, then
/// a filter (`ResourceCommandBar`).
final class ResourceCommandBarTests: XCTestCase {
    private let sections = [
        ResourceCommandBar.Section(name: "containers", title: "Containers"),
        ResourceCommandBar.Section(name: "images", title: "Images"),
        ResourceCommandBar.Section(name: "leftbehind", title: "Left Behind", aliases: ["left"]),
    ]

    func testASectionThenAFilter() {
        typealias Command = ResourceCommandBar.Command
        XCTAssertEqual(ResourceCommandBar.parse("images", sections: sections), Command(section: "images"))
        XCTAssertEqual(ResourceCommandBar.parse(":image", sections: sections), Command(section: "images"), "the singular")
        XCTAssertEqual(ResourceCommandBar.parse("Containers status:running", sections: sections), Command(section: "containers", filter: "status:running"))
        XCTAssertEqual(ResourceCommandBar.parse("containers /name:web -is:agent", sections: sections), Command(section: "containers", filter: "name:web -is:agent"))
        XCTAssertEqual(ResourceCommandBar.parse("/web", sections: sections), Command(filter: "web"), "the section shown, filtered")
        XCTAssertEqual(ResourceCommandBar.parse("left", sections: sections), Command(section: "leftbehind"), "an alias")
        XCTAssertNil(ResourceCommandBar.parse("pods", sections: sections))
        XCTAssertNil(ResourceCommandBar.parse("  ", sections: sections))
    }

    func testTheWordCompletesToASection() {
        var bar = ResourceCommandBar(sections: sections)
        XCTAssertEqual(bar.results.map(\.text), ["containers", "images", "leftbehind"], "all of them before anything is typed")
        bar.text = "im"
        XCTAssertEqual(bar.results.map(\.text), ["images"])
        bar.complete()
        XCTAssertEqual(bar.text, "images ", "a space after it for the filter")
        XCTAssertEqual(bar.results, [], "nothing completes in the filter")
        bar.text = "con"
        XCTAssertEqual(bar.command(), .init(section: "containers"), "↩ completes a word that isn't whole yet")
        bar.text = "e"
        bar.move(1)
        XCTAssertEqual(bar.selected?.text, "images", "↓ moves")
        bar.text = "nope dangling"
        XCTAssertNil(bar.command())
        XCTAssertEqual(bar.problem, "No section called nope — containers, images, leftbehind")
        bar.text = "x"
        XCTAssertNil(bar.problem, "typing clears the problem")
    }

    @MainActor func testDockersColonGoesToASectionFiltered() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        XCTAssertTrue(page.press(":"))
        XCTAssertNotNil(page.command)
        page.command?.text = "images dangling"
        page.runCommand()
        XCTAssertNil(page.command)
        XCTAssertEqual(page.section, .images)
        XCTAssertEqual(page.filter, "dangling")
        XCTAssertTrue(page.press(":"))
        page.command?.text = "nope"
        page.runCommand()
        XCTAssertNotNil(page.command?.problem, "a word that names nothing leaves the bar open, saying why")
        XCTAssertEqual(page.section, .images)
        page.closeCommand()
        XCTAssertNil(page.command)
    }
}
