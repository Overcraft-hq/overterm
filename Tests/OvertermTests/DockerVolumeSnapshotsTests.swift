import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// A volume's snapshots and Restore… (DOCK-N3): named, dated, sized
/// copies found by their labels; the question says what is overwritten.
final class DockerVolumeSnapshotsTests: XCTestCase {
    private func volume(_ name: String, labels: [String: String]? = nil) -> VolumeSummary {
        VolumeSummary(Name: name, Driver: "local", Mountpoint: "/var/lib/docker/volumes/\(name)/_data", CreatedAt: nil, Labels: labels)
    }

    func testANameDockerTakes() {
        let date = ISO8601DateFormatter().date(from: "2026-12-08T10:42:01Z")!
        let name = DockerVolumeSnapshots.name(for: "shop_pg data", at: date)
        XCTAssertTrue(name.hasPrefix("shop_pg-data-snapshot-20261208-"), name)
        XCTAssertNil(name.range(of: #"[^a-zA-Z0-9_.-]"#, options: .regularExpression), name)
    }

    func testSnapshotsFoundByTheirLabelsNewestFirst() {
        let early = ISO8601DateFormatter().date(from: "2026-12-01T09:00:00Z")!
        let late = ISO8601DateFormatter().date(from: "2026-12-08T09:00:00Z")!
        let volumes = [
            volume("pgdata"),
            volume("a", labels: DockerVolumeSnapshots.labels(of: "pgdata", at: early, bytes: 1_000)),
            volume("b", labels: DockerVolumeSnapshots.labels(of: "pgdata", at: late, bytes: 2_000_000)),
            volume("c", labels: DockerVolumeSnapshots.labels(of: "redis", at: late, bytes: 5)),
            volume("d", labels: ["overterm.imported": "1"]),
        ]
        let found = DockerVolumeSnapshots.snapshots(of: "pgdata", among: volumes)
        XCTAssertEqual(found.map(\.name), ["b", "a"])
        XCTAssertEqual(found.first?.bytes, 2_000_000)
        XCTAssertEqual(found.first?.at, late)
        XCTAssertTrue(found.first?.title(now: late).hasSuffix(" · b") == true)
        XCTAssertNil(DockerVolumeSnapshots.snapshot(volumes[0]))
    }

    func testTheQuestionSaysWhatIsOverwrittenAndWhatStops() {
        let snapshot = DockerVolumeSnapshots.Snapshot(name: "pgdata-snapshot-1", of: "pgdata", at: nil, bytes: nil)
        let question = DockerVolumeSnapshots.question(restoring: snapshot, into: "pgdata", running: ["shop-db-1"], stopped: ["old-db"])
        XCTAssertEqual(question.title, "Restore “pgdata” from pgdata-snapshot-1?")
        XCTAssertTrue(question.detail.contains("Every file now in pgdata is deleted"))
        XCTAssertTrue(question.detail.contains("Stopped first, started again after: shop-db-1."))
        XCTAssertTrue(question.detail.contains("not running: old-db."))
        XCTAssertNil(DockerVolumeSnapshots.inUseNote([]))
        XCTAssertNotNil(DockerVolumeSnapshots.inUseNote(["shop-db-1"]))
    }

    func testARestoreThatEmptiedAndFailedSaysWhoIsLeftStopped() {
        let one = DockerVolumeSnapshots.partlyEmptied("pgdata", stopped: ["db"], because: "no space")
        XCTAssertEqual(one, "db is stopped: pgdata is partly emptied; Restore again. (no space)")
        let two = DockerVolumeSnapshots.partlyEmptied("pgdata", stopped: ["db", "worker"], because: "x")
        XCTAssertTrue(two.hasPrefix("db, worker are stopped: pgdata is partly emptied; Restore again."), two)
        XCTAssertTrue(DockerVolumeSnapshots.partlyEmptied("pgdata", stopped: [], because: "x").contains("partly emptied; Restore again"))
    }
}
