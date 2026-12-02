import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore
@testable import OvertermDocker

/// Copy Rows and Export List as CSV… in the shared table (CON-G2): the
/// shown columns and rows as the list draws them, on Docker's and
/// Activity's lists as on Kubernetes'. Every name is invented.
final class ResourceListExportTests: XCTestCase {
    func testThePickedRowsElseEveryShownOne() {
        let list = ResourceListText(columns: ["Name", "State"], ids: ["a", "b", "c"], rows: [["a", "up"], ["=b", "up"], ["c", "down"]])
        XCTAssertEqual(list.text(.csv), "Name,State\na,up\n'=b,up\nc,down\n", "every cell inert")
        XCTAssertEqual(list.text(.tsv, ids: ["c"]), "Name\tState\nc\tdown")
        XCTAssertEqual(list.text(.csv, ids: ["hidden"]), list.text(.csv), "rows the list doesn't show: the shown ones")
        XCTAssertEqual(list.text(.csv, ids: []), list.text(.csv))
    }

    @MainActor
    func testTheThreeVerbsWordedAlike() {
        var copied: [String] = []
        var saved: [(String, String)] = []
        let export = ResourceListExport(
            list: { ResourceListText(columns: ["Name"], ids: ["a", "b"], rows: [["a"], ["b"]]) }, fileName: { "x.csv" },
            copy: { copied.append($0) }, save: { saved.append(($0, $1)) })
        XCTAssertEqual(export.verbs(for: ["a"]).map(\.title), ["Copy Row as TSV", "Copy Row as CSV", "Export List as CSV…"])
        XCTAssertEqual(export.verbs(for: ["a", "b"]).map(\.title), ["Copy Rows as TSV", "Copy Rows as CSV", "Export List as CSV…"])
        export.verbs(for: ["b"])[1].perform()
        XCTAssertEqual(copied, ["Name\nb\n"])
        export.verbs(for: ["b"])[2].perform()
        XCTAssertEqual(saved.first?.0, "x.csv")
        XCTAssertEqual(saved.first?.1, "Name\na\nb\n", "the whole list")
        let none = ResourceListExport(
            list: { ResourceListText(columns: [], rows: []) }, fileName: { "" }, copy: { copied.append($0) }, save: { _, _ in },
            unavailable: { "Nothing listed" })
        XCTAssertTrue(none.verbs(for: []).allSatisfy { $0.unavailable == "Nothing listed" })
        XCTAssertNil(none.copyRows(.csv))
        XCTAssertEqual(ResourceListExport.fileName(["docker", "my containers"]), "docker-my_containers.csv")
    }

    /// Docker's row: its own columns, never its command or environment.
    func testADockerRowAsItsRowSaysIt() throws {
        let json = """
            {"Id":"abc","Names":["/shop-web-1"],"Image":"nginx:1.27","Command":"nginx --password=hunter2","Created":0,
             "Ports":[{"IP":"0.0.0.0","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}],"State":"exited","Status":"Exited (0) 2 minutes ago"}
            """
        let container = try JSONDecoder().decode(ContainerSummary.self, from: Data(json.utf8))
        let cells = DockerPageModel.cells(container, project: "shop", usage: nil)
        XCTAssertEqual(cells, ["shop-web-1", "shop", "nginx:1.27", "exited", "Exited (0) 2 minutes ago", "8080→80", "", ""])
        XCTAssertEqual(cells.count, DockerPageModel.listColumns.count)
        XCTAssertFalse(cells.joined().contains("hunter2"))
    }

    /// Activity's: the cells drawn, the strip left out, a group's own row
    /// no line — and the command only ever as masked: no row holds the raw
    /// argv, so no export can.
    func testAnActivityExportNeverHoldsARawCommandLine() {
        let raw = ["node", "server.js", "--token=abc123secret", "--db=postgres://admin:hunter2@db:5432/x"]
        var row = ActivityProcessRow(
            id: "4242:1", identity: ActivityProcessID(pid: 4242, start: 1), name: "acme-server", cpu: 12.34, memory: 64 << 20, threads: 7, state: .running,
            started: Date(timeIntervalSince1970: 0), startedText: "10:02", user: "fake", isOwn: true, tab: nil, tabTitle: nil)
        row.command = ActivityText.command(raw)
        let group = ActivityGroupRow(id: "checkout:shop", kind: .checkout, title: "shop")
        let container = ActivityGroupRow(id: "container:web", kind: .container, title: "web", cpu: 3, memory: 1 << 20)
        let columns = ActivityColumns.processes.filter { ["name", "pid", "cpu15", "command"].contains($0.id) }
        let text = ActivityListExport.text([.group(group), .process(row), .group(container)], columns: columns)
        XCTAssertEqual(text.columns, ["Name", "PID", "Command"], "the strip is a picture")
        XCTAssertEqual(text.ids, ["4242:1", "container:web"], "a checkout's own row is no line")
        XCTAssertEqual(text.rows.first?.prefix(2), ["acme-server", "4242"])
        let csv = text.text(.csv)
        XCTAssertTrue(csv.contains("--token=••••••"), csv)
        for secret in ["abc123secret", "hunter2"] { XCTAssertFalse(csv.contains(secret), "\(secret) in \(csv)") }
        XCTAssertEqual(text.rows.first?.last, ActivityCells.plain(.process(row), "command")?.text, "as the list draws it")
    }
}
