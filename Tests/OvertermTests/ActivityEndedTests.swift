import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore

/// The tabs' processes that ended (ACT-N6): the last 15 minutes', newest
/// first, none twice, bounded; peaks the higher of the rows' and the
/// history's. Names are invented.
final class ActivityEndedTests: XCTestCase {
    private func ended(_ pid: pid_t, at seconds: TimeInterval) -> ActivityEndedProcess {
        ActivityEndedProcess(
            process: ActivityTabProcess(
                identity: ActivityProcessID(pid: pid, start: 1), name: "acme-\(pid)", tab: UUID(), tabTitle: "web", started: Date(timeIntervalSince1970: 0)),
            ended: Date(timeIntervalSince1970: seconds))
    }

    func testTheLastFifteenMinutesNewestFirstNoneTwice() {
        let now = Date(timeIntervalSince1970: 2_000)
        let old = ended(1, at: 2_000 - 16 * 60)
        let kept = ended(2, at: 1_500)
        let new = ended(3, at: 1_990)
        let list = ActivityEndedProcess.kept([kept, old], adding: [new, kept], now: now)
        XCTAssertEqual(list.map(\.process.identity.pid), [3, 2], "the old one gone, the kept one once")
        let many = (0..<400).map { ended(pid_t(10 + $0), at: 1_900) }
        XCTAssertEqual(ActivityEndedProcess.kept([], adding: many, now: now).count, ActivityEndedProcess.limit)
    }

    func testItsWords() {
        XCTAssertEqual(ActivityEndedProcess.duration(45), "45 s")
        XCTAssertEqual(ActivityEndedProcess.duration(200), "3 min 20 s")
        XCTAssertEqual(ActivityEndedProcess.duration(120), "2 min")
        XCTAssertEqual(ActivityEndedProcess.duration(7_500), "2 h 5 min")
        var item = ended(4, at: 200)
        item.process.peakCPU = 98
        item.process.peakMemory = 3 << 20
        XCTAssertTrue(item.summary.hasPrefix("lived 3 min 20 s · ended "), item.summary)
        XCTAssertTrue(item.summary.contains("CPU at most 98.0%"), item.summary)
        XCTAssertTrue(item.summary.contains("memory at most"), item.summary)
    }

    func testPeaksRaisedByTheHistory() {
        let process = ActivityTabProcess(
            identity: ActivityProcessID(pid: 5, start: 1), name: "acme", tab: nil, tabTitle: nil, started: Date(), peakCPU: 20, peakMemory: 1 << 20)
        let point = ActivityRing.Point(time: 1, cpu: 75, memory: Float32(4 << 20), energy: .nan, idleWakeups: .nan, diskRead: .nan, diskWritten: .nan)
        let gap = ActivityRing.Point(time: 2, cpu: .nan, memory: .nan, energy: .nan, idleWakeups: .nan, diskRead: .nan, diskWritten: .nan)
        let raised = process.raised(by: [point, gap])
        XCTAssertEqual(raised.peakCPU, 75)
        XCTAssertEqual(raised.peakMemory, 4 << 20)
        XCTAssertEqual(process.raised(by: []).peakCPU, 20)
    }
}
