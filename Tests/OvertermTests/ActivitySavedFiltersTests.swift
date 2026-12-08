import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore

/// Saved filters (ACT-N8) and the listeners another machine can reach
/// (ACT-N10): kept by name in a file of their own, Overterm's own never
/// written nor removed; `is:exposed` and `is:awake` as the built-ins use
/// them. Names are invented.
final class ActivitySavedFiltersTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("activity-filters-\(UUID().uuidString)")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: folder)
    }

    @MainActor
    func testKeptByNameReadAgainAndRemoved() throws {
        let file = folder.appendingPathComponent("filters.json")
        let store = ActivitySavedFilters(file: file)
        XCTAssertEqual(store.all.map(\.id), ActivitySavedFilter.builtIns.map(\.id), "Overterm's own, nothing of the person's yet")
        XCTAssertNil(store.save(name: "  ", section: .processes, filter: "name:node"), "no name")
        XCTAssertNil(store.save(name: "node", section: .processes, filter: " "), "no text")
        XCTAssertNil(store.save(name: "Strays", section: .processes, filter: "name:node"), "a built-in's name")
        let first = try XCTUnwrap(store.save(name: "acme", section: .processes, filter: "name:acme-server"))
        let again = try XCTUnwrap(store.save(name: "acme", section: .listening, filter: "port:3000"))
        XCTAssertEqual(first.id, again.id, "the same name replaced in place")
        XCTAssertEqual(store.saved.count, 1)
        XCTAssertEqual(again.pageSection, .listening)
        XCTAssertEqual(again.said, "Listening · port:3000")

        let read = ActivitySavedFilters(file: file)
        XCTAssertEqual(read.saved, store.saved, "read again from its file")
        let written = try String(contentsOf: file, encoding: .utf8)
        XCTAssertFalse(written.contains("builtin"), "Overterm's own are never written")

        read.remove(ActivitySavedFilter.exposed.id)
        XCTAssertEqual(read.all.count, ActivitySavedFilter.builtIns.count + 1, "a built-in isn't removed")
        read.remove(again.id)
        XCTAssertTrue(ActivitySavedFilters(file: file).saved.isEmpty)
    }

    func testTheBuiltInsAreTheIssuesFive() {
        XCTAssertTrue(ActivitySavedFilter.builtIns.allSatisfy(\.builtIn))
        XCTAssertEqual(ActivitySavedFilter.strays.pageSection, .leftBehind)
        XCTAssertEqual(ActivitySavedFilter.strays.said, "Left Behind")
        XCTAssertEqual(ActivitySavedFilter.exposed.pageSection, .listening)
        XCTAssertEqual(Set(ActivitySavedFilter.builtIns.map(\.id)).count, ActivitySavedFilter.builtIns.count)
        // Each one's words are the filter language's.
        for saved in ActivitySavedFilter.builtIns where !saved.filter.isEmpty {
            XCTAssertFalse(ActivityFilter(saved.filter).isEmpty, saved.filter)
        }
    }

    private func port(_ id: String, scope: ListeningPort.Scope, forwardedBy: String? = nil, kind: ActivityPortRow.Kind = .listener) -> ActivityPortRow {
        ActivityPortRow(
            id: id, kind: kind, port: 3000, proto: "tcp", address: scope == .thisMac ? "127.0.0.1" : "*", families: .v4, scope: scope,
            process: "acme-server", holder: nil, forwardedBy: forwardedBy)
    }

    func testExposedIsPastLoopbackOrPublished() {
        let loopback = port("a", scope: .thisMac)
        let wildcard = port("b", scope: .network)
        let lan = port("c", scope: .oneAddress)
        let tunnelled = port("d", scope: .thisMac, forwardedBy: "cloudflared (pid 4242)")
        let connection = port("e", scope: .network, kind: .connection)
        XCTAssertFalse(loopback.isExposed)
        XCTAssertTrue(wildcard.isExposed)
        XCTAssertTrue(lan.isExposed)
        XCTAssertTrue(tunnelled.isExposed, "published by a tunnel client")
        XCTAssertFalse(connection.isExposed, "a connection is no listener")
        let filter = ActivityFilter(ActivitySavedFilter.exposed.filter)
        XCTAssertEqual(
            [loopback, wildcard, lan, tunnelled, connection].filter { filter.matches($0) }.map(\.id), ["b", "c", "d"],
            "the built-in lists what the sidebar counts")
    }

    func testAwakeIsAPowerAssertion() {
        var row = ActivityProcessRow(
            id: "4242:1", identity: ActivityProcessID(pid: 4242, start: 1), name: "acme-player", cpu: 1, memory: 1 << 20, threads: 3, state: .running,
            started: Date(timeIntervalSince1970: 0), startedText: "10:02", user: "fake", isOwn: true, tab: nil, tabTitle: nil)
        let filter = ActivityFilter("is:awake")
        XCTAssertFalse(filter.matches(row, now: Date()), "nothing read")
        row.sleepHold = []
        XCTAssertFalse(filter.matches(row, now: Date()))
        row.sleepHold = .display
        XCTAssertTrue(filter.matches(row, now: Date()))
    }
}
