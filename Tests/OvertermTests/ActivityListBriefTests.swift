import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore

/// Ask an Agent About This List (ACT-N9): the busiest by CPU and memory,
/// what listens, Left Behind and the chips — names, pids, usage and ports
/// only, never a command, folder, tab title or branch, since the list
/// crosses checkouts. Every name is invented.
final class ActivityListBriefTests: XCTestCase {
    private let home = "/Users/fake"

    private func row(_ pid: pid_t, _ name: String, cpu: Double?, memory: UInt64) -> ActivityProcessRow {
        var row = ActivityProcessRow(
            id: "\(pid):1", identity: ActivityProcessID(pid: pid, start: 1), name: name, cpu: cpu, memory: memory, threads: 3, state: .running,
            started: Date(timeIntervalSince1970: 0), startedText: "10:02", user: "fake", isOwn: true, tab: UUID(), tabTitle: "secret-tab-title")
        row.command = "node server.js --token=abc123secret"
        row.checkout = "\(home)/acme-shop"
        row.branch = "feature-private"
        return row
    }

    func testTheBusiestTheirPortsAndNothingOfTheirPlace() {
        var busy = row(4242, "acme-server", cpu: 95, memory: 64 << 20)
        busy.chips = [.heldCore(since: Date(timeIntervalSince1970: 0))]
        let large = row(4243, "acme-worker", cpu: 2, memory: 2 << 30)
        let listener = ActivityPortRow(
            id: "l", port: 3000, proto: "tcp", address: "*", families: .v4, scope: .network, process: "acme-server",
            holder: ActivityProcessID(pid: 4242, start: 1))
        let brief = ActivityListBrief.make(
            section: .processes, filter: "name:acme", processes: [large, busy], ports: [listener], leftBehind: 2, selected: false,
            now: Date(timeIntervalSince1970: 600), home: home)
        XCTAssertEqual(brief.subject, "Activity's Processes list, filtered by “name:acme”")
        let all = ([brief.text] + brief.parts.map(\.text)).joined(separator: "\n")
        XCTAssertTrue(brief.text.contains("2 processes"), brief.text)
        XCTAssertTrue(brief.text.contains("Busiest by CPU"), brief.text)
        XCTAssertTrue(brief.text.contains("“acme-server” (pid 4242) — 95.0%"), brief.text)
        XCTAssertTrue(brief.text.contains("Left Behind: 2 processes"), brief.text)
        XCTAssertTrue(all.contains(":3000 TCP"), all)
        XCTAssertTrue(all.contains("reachable from the network"), all)
        XCTAssertTrue(all.contains("held a core"), all)
        for never in ["abc123secret", "server.js", "secret-tab-title", "feature-private", "acme-shop"] {
            XCTAssertFalse(all.contains(never), "\(never) in \(all)")
        }
        XCTAssertEqual(brief.outside, brief, "the same for every agent")
    }

    func testListeningsOwnQuestionAndTheSelection() {
        let listener = ActivityPortRow(
            id: "l", port: 5173, proto: "tcp", address: "127.0.0.1", families: .v4, scope: .thisMac, process: "acme-vite", holder: nil)
        let brief = ActivityListBrief.make(
            section: .listening, filter: "", processes: [], ports: [listener], leftBehind: 0, selected: true, now: Date(), home: home)
        XCTAssertEqual(brief.subject, "the rows selected in Activity's Listening list")
        XCTAssertTrue(brief.text.contains("1 listener"), brief.text)
        XCTAssertTrue(brief.message.contains("listeners"))
        XCTAssertFalse(brief.text.contains("Left Behind"))
    }
}
