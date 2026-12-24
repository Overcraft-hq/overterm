import XCTest

@testable import Overterm
@testable import OvertermKubernetes

/// The lists' look (docs/design-system.md, Lists and charts): which columns
/// are numbers, which statuses are coloured, where a header's title stands.
final class KubeListCellsTests: XCTestCase {
    private func kind(_ group: String, _ plural: String) -> KubeResourceKind {
        KubeResourceKind(group: group, version: "v1", resource: plural, kind: "X", singular: "x", namespaced: true, verbs: ["get", "list"])
    }

    func testNumbersAreToldByTypeThenByName() {
        let pods = kind("", "pods")
        let custom = kind("example.com", "widgets")
        XCTAssertTrue(KubeListCells.isNumeric(KubeColumn(name: "Replicas", type: "integer"), of: custom))
        XCTAssertTrue(KubeListCells.isNumeric(KubeColumn(name: "Ready"), of: pods), "1/1")
        XCTAssertFalse(KubeListCells.isNumeric(KubeColumn(name: "Ready"), of: custom), "True")
        XCTAssertTrue(KubeListCells.isNumeric(KubeColumn(name: "Age"), of: custom))
        XCTAssertFalse(KubeListCells.isNumeric(KubeColumn(name: "Status"), of: pods))
    }

    func testOnlyWhatIsWrongOrWaitsIsColoured() {
        let nodes = kind("", "nodes")
        XCTAssertEqual(KubeStatusTone(status: "Ready", of: nodes), .good)
        XCTAssertEqual(KubeStatusTone(status: "Ready,SchedulingDisabled", of: nodes), .waiting)
        XCTAssertEqual(KubeStatusTone(status: "NotReady", of: nodes), .failed)
        XCTAssertEqual(KubeStatusTone(status: "NotReady,SchedulingDisabled", of: nodes), .failed)
        XCTAssertEqual(KubeStatusTone(status: "Complete", of: kind("batch", "jobs")), .done)
        XCTAssertEqual(KubeStatusTone(status: "Failed", of: kind("batch", "jobs")), .failed)
        XCTAssertNil(KubeStatusTone(status: "Whatever", of: kind("example.com", "widgets")), "a word nobody knows gets no dot")
        XCTAssertEqual(KubeStatusTone(helm: "deployed"), .good)
        XCTAssertEqual(KubeStatusTone(helm: "failed"), .failed)
        XCTAssertEqual(KubeStatusTone(helm: "pending-upgrade"), .waiting)
        XCTAssertEqual(KubeStatusTone(helm: "superseded"), .done)
    }

    func testAHeadersTitleStandsOverItsColumnsWords() {
        let frame = CGRect(x: 100, y: 0, width: 80, height: 32)
        let title = CGSize(width: 30, height: 14)
        let words = ResourceHeaderView.place(title: title, mark: 0, in: frame, numeric: false)
        XCTAssertEqual(words.title.minX, 108)
        XCTAssertNil(words.mark)
        let number = ResourceHeaderView.place(title: title, mark: 7, in: frame, numeric: true)
        XCTAssertEqual(number.title.maxX, 172, "over the numbers' right edge, sorted by or not")
        XCTAssertEqual(number.mark?.maxX, number.title.minX - 4, "the mark before it")
    }

    func testANarrowNumericTitleReachesOverTheColumnBefore() {
        let narrow = CGRect(x: 100, y: 0, width: 40, height: 32)
        let title = CGSize(width: 50, height: 14)
        XCTAssertEqual(ResourceHeaderView.place(title: title, mark: 0, in: narrow, numeric: true).title.width, 24, "cut where there is no room")
        let reached = ResourceHeaderView.place(title: title, mark: 0, in: narrow, spill: 60, numeric: true).title
        XCTAssertEqual(reached.width, 50)
        XCTAssertEqual(reached.maxX, 132)
        XCTAssertEqual(ResourceHeaderView.place(title: title, mark: 0, in: narrow, spill: 60, numeric: false).title.width, 24, "words never do")
    }
}
