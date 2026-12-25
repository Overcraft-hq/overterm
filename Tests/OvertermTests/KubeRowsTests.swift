import XCTest

@testable import OvertermKubernetes

/// A large list kept in order as it changes, and read a row at a time.
@MainActor
final class KubeRowsTests: XCTestCase {
    private let columns = ["Name", "Ready", "Status", "Restarts"].map { KubeColumn(name: $0) }

    private func pod(_ number: Int, _ status: String = "Running") -> KubeRow {
        KubeRow(id: KubeRowID(namespace: "ns-\(number % 7)", name: "pod-\(number)"), cells: [.text("pod-\(number)"), .text("1/1"), .text(status), .integer(0)])
    }

    private func same(_ rows: KubeRows, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertEqual(rows.sorted, rows.rows.values.sorted { $0.id < $1.id }, file: file, line: line)
        XCTAssertEqual(rows.stamps.count, rows.sorted.count, file: file, line: line)
        XCTAssertEqual(Set(rows.stamps).count, rows.stamps.count, "each its own", file: file, line: line)
    }

    func testTheOrderIsKeptWhateverChanges() {
        var rows = KubeRows(KubeTable(columns: columns, rows: (0..<200).map { pod($0) }))
        same(rows)
        var next = 200
        for step in 0..<300 {
            var changes: [KubeRowChange] = []
            // Now and then more than are put in one by one.
            for index in 0..<(step % 50 == 0 ? 600 : step % 9) {
                switch (step + index) % 4 {
                case 0:
                    changes.append(.added(pod(next)))
                    next += 1
                case 1: changes.append(.deleted(pod((step * 13 + index) % next).id))
                default: changes.append(.modified(pod((step * 31 + index) % next, "Pending")))
                }
            }
            rows.apply(.changed(changes, resourceVersion: "\(step)"))
            same(rows)
        }
    }

    func testOnlyTheRowsThatChangeGetAnotherStamp() {
        var rows = KubeRows(KubeTable(columns: columns, rows: (0..<50).map { pod($0) }))
        let (stamps, version) = (rows.stamps, rows.version)
        rows.apply(.bookmark("9"))
        XCTAssertEqual(rows.version, version, "nothing but how far the watch got")
        rows.apply(.changed([.modified(pod(3, "Pending"))], resourceVersion: "10"))
        XCTAssertNotEqual(rows.version, version)
        XCTAssertEqual(zip(stamps, rows.stamps).filter { $0 != $1 }.count, 1)
        XCTAssertNotEqual(rows, KubeRows(KubeTable(columns: columns, rows: (0..<50).map { pod($0) })))
    }

    func testARowIsReadOnceUntilItChanges() {
        let read = KubeReadRows()
        var rows = KubeRows(KubeTable(columns: columns, rows: (0..<500).map { pod($0) }))
        func list(_ filter: String = "", byAge: Bool = false) -> [KubeListRow] {
            read.rows(of: rows, kind: .pods, filter: filter, byAge: byAge) {
                KubeListRow(row: $0, summary: KubePodSummary(row: $0, columns: columns))
            } matches: {
                filter.isEmpty || $0.summary?.status == filter
            }
        }
        XCTAssertEqual(list().count, 500)
        XCTAssertEqual(list().map(\.id), rows.sorted.map(\.id.description))
        XCTAssertEqual(read.made, 500)
        rows.apply(.changed([.modified(pod(3, "Error")), .deleted(pod(4).id)], resourceVersion: "2"))
        XCTAssertEqual(list().count, 499)
        XCTAssertEqual(read.made, 501)
        XCTAssertEqual(list("Error").map(\.id), ["ns-3/pod-3"], "another filter: every row asked")
        rows.apply(.changed([.modified(pod(3)), .modified(pod(5, "Error"))], resourceVersion: "3"))
        XCTAssertEqual(list("Error").map(\.id), ["ns-5/pod-5"])
    }

    func testALargeListIsDrawnLessOften() {
        XCTAssertEqual(KubernetesModel.pace(.milliseconds(120), rows: 800), .milliseconds(120))
        XCTAssertEqual(KubernetesModel.pace(.milliseconds(120), rows: 2500), .milliseconds(300))
        XCTAssertEqual(KubernetesModel.pace(.milliseconds(120), rows: 50_000), .milliseconds(500))
        XCTAssertEqual(KubernetesModel.pace(.seconds(1), rows: 50_000), .seconds(1), "never sooner than asked")
    }
}
