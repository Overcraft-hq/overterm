import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermKubernetes

/// Older in Loki (K8S-N7): the LogQL a pod's and a workload's Logs tab
/// ask, the window before the oldest line shown, Loki's lines as the
/// feed's, a line's trace ids, the connections a context's settings name.
final class KubeLokiLogsTests: XCTestCase {
    func testSelectorOfOnePod() {
        XCTAssertEqual(
            KubeLokiLogs.selector(namespace: "shop", pods: ["billing-7f"], container: "app"), #"{namespace="shop", pod="billing-7f", container="app"}"#)
        XCTAssertEqual(KubeLokiLogs.selector(namespace: "shop", pods: ["web-1"], container: nil), #"{namespace="shop", pod="web-1"}"#)
    }

    func testSelectorOfAWorkloadsPodsEscaped() {
        XCTAssertEqual(
            KubeLokiLogs.selector(namespace: "shop", pods: ["web-b", "web-a", "web-a"], container: nil), #"{namespace="shop", pod=~"^(web-a|web-b)$"}"#)
        // A regex character in a name is escaped, then the LogQL string's backslash.
        XCTAssertEqual(KubeLokiLogs.selector(namespace: "n", pods: ["a.b", "c"], container: nil), #"{namespace="n", pod=~"^(a\\.b|c)$"}"#)
        XCTAssertEqual(KubeLokiLogs.quoted(#"x"y\z"#), #""x\"y\\z""#)
    }

    func testPlanEndsAtTheOldestLineShown() throws {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let oldest = now.addingTimeInterval(-600)
        let plan = try XCTUnwrap(KubeLokiLogs.plan(connection: "Logs", namespace: "shop", pods: ["p"], container: "app", oldest: oldest, now: now))
        XCTAssertEqual(plan.end, oldest)
        XCTAssertEqual(plan.start, oldest.addingTimeInterval(-KubeLokiLogs.window))
        XCTAssertEqual(plan.limit, KubeLokiLogs.limit)
        let said = plan.said(now: now)
        XCTAssertTrue(said.contains("Loki connection “Logs”") && said.contains("6 hours before the oldest line shown"), said)
        XCTAssertTrue(said.hasSuffix(#"{namespace="shop", pod="p", container="app"}"#), said)
        XCTAssertTrue(try XCTUnwrap(KubeLokiLogs.plan(connection: "L", namespace: "s", pods: ["p"], container: nil, oldest: nil, now: now)).said(now: now).contains("before now"))
        XCTAssertNil(KubeLokiLogs.plan(connection: "L", namespace: "s", pods: [], container: nil, oldest: nil, now: now))
    }

    func testLokisLinesBeforeTheOldestOldestFirstMarked() {
        let end = Date(timeIntervalSince1970: 1_800_000_000)
        let ns = Int64(end.timeIntervalSince1970 * 1e9)
        let found = [
            LokiLine(nanos: ns - 1_000_000_000, labels: ["pod": "web-a"], line: "second"),
            LokiLine(nanos: ns - 5_000_000_000, labels: ["pod": "web-b"], line: "level=error msg=first"),
            LokiLine(nanos: ns, labels: ["pod": "web-a"], line: "already shown"),
        ]
        let lines = KubeLokiLogs.lines(found, before: end, merged: false)
        XCTAssertEqual(lines.map(\.message), ["level=error msg=first", "second"].map { LogLine.parse($0, stream: .stdout, timestamps: false).message })
        XCTAssertEqual(lines.map(\.source), ["loki", "loki"])
        XCTAssertEqual(lines.first.flatMap(KubeLokiLogs.time(of:))?.timeIntervalSince1970 ?? 0, end.timeIntervalSince1970 - 5, accuracy: 0.01)
        XCTAssertEqual(KubeLokiLogs.lines(found, before: end, merged: true).map(\.source), ["loki · web-b", "loki · web-a"])
    }

    func testTraceIDsInLines() {
        let text = """
            level=error msg="payment failed" traceID=4bf92f3577b34da6a3ce929d0e0e4736
            {"trace_id":"0af7651916cd43dd8448eb211c80319c","msg":"x"}
            no trace here
            again traceID=4bf92f3577b34da6a3ce929d0e0e4736
            """
        XCTAssertEqual(KubeLokiLogs.traceIDs(in: text), ["4bf92f3577b34da6a3ce929d0e0e4736", "0af7651916cd43dd8448eb211c80319c"])
        XCTAssertEqual(KubeLokiLogs.traceIDs(in: "trace=xyz"), [])
    }

    func testConnectionsByNameAndKind() {
        let loki = DatabaseConnection(name: "Logs", kind: .loki)
        let tempo = DatabaseConnection(name: "Logs", kind: .tempo)
        XCTAssertEqual(KubeLokiLogs.connection(named: "Logs", kind: .loki, in: [tempo, loki])?.id, loki.id)
        XCTAssertEqual(KubeLokiLogs.connection(named: " Logs ", kind: .tempo, in: [loki, tempo])?.id, tempo.id)
        XCTAssertNil(KubeLokiLogs.connection(named: "", kind: .loki, in: [loki]))
        XCTAssertNil(KubeLokiLogs.connection(named: "Other", kind: .loki, in: [loki]))
    }

    func testSettingsKeepLokiAndTempo() {
        let settings = KubeContextSettings(fields: ["loki": .string(" Logs "), "tempo": .string("Traces")])
        XCTAssertEqual(settings.loki, "Logs")
        XCTAssertEqual(settings.tempo, "Traces")
        XCTAssertNil(KubeContextSettings(fields: ["loki": .string(" ")]).loki)
    }
}
