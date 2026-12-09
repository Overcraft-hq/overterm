import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDisk

/// Stage 5 of docs/design/disk/analysis.md, What Grew (6.10): two fake
/// scans — the census's figures as Checkouts has them, a checkpoint taken
/// of the first — compared by checkout and class, tool and agent; the
/// checkpoints bounded (one an hour, the newest of a day after two days,
/// 90 days, a cap), kept on disk only while `disk.history` is on and never
/// with a folder's name below a class; the sentence a person reads. Files
/// in the unit test run's own support directory only.
@MainActor
final class DiskStageFiveTests: XCTestCase {
    private let gb: Int64 = 1_000_000_000
    private let path = "/w/shop/.worktrees/api"
    private let mainPath = "/w/shop"

    override func tearDown() async throws {
        for key in [DiskPageModel.sectionKey, DiskPageModel.scopeKey, DiskPageModel.groupingKey, DiskPageModel.extrasKey] {
            AppEnvironment.defaults.removeObject(forKey: key)
        }
        Settings.shared.set("disk.history", nil)
        DiskCheckpoints.forget(DiskCheckpoints.file(in: AppEnvironment.diskScansDirectory))
    }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    /// A scan's figures, as the census's reading of a checkout gives them.
    private func figures(build: Int64, deps: Int64, source: Int64 = 0, partial: Bool = false) -> DiskCheckoutFigures {
        DiskCheckoutFigures(size: build + deps + source, frees: build + deps + source, partial: partial, build: build, dependencies: deps, source: source)
    }

    private func page() -> DiskPageModel {
        let page = DiskPageModel()
        page.known = [
            DiskKnownCheckout(path: mainPath, repository: mainPath, branch: "main", isMain: true),
            DiskKnownCheckout(path: path, repository: mainPath, branch: "api", isMain: false),
        ]
        return page
    }

    private func tool(_ id: String, _ name: String, _ bytes: Int64) -> DiskCacheRow {
        DiskCacheRow(entry: DiskCacheEntry(id: id, name: name, paths: [], clean: .docker), bytes: bytes, state: .measured)
    }

    // MARK: Two fake scans

    func testTwoScansSayWhatGrewByCheckoutAndClass() {
        let page = page()
        // The first scan, as the census read it.
        page.figures = [mainPath: figures(build: 1 * gb, deps: 2 * gb, source: gb / 2), path: figures(build: 2 * gb, deps: 1 * gb)]
        // Yesterday's noon, whatever the hour now: 26 hours back was two days
        // ago between midnight and two.
        let then = page.checkpointNow(at: Calendar.current.startOfDay(for: Date()).addingTimeInterval(-12 * 3600))
        XCTAssertEqual(then.checkouts.count, 2)
        XCTAssertEqual(then.checkouts.first { $0.path == path }?.classes["build"], 2 * gb)
        XCTAssertEqual(then.checkouts.first { $0.path == path }?.name, "shop · api", "said by its repository and branch")
        // The second: api's build output grew by 9.1 GB, main's
        // dependencies shrank by 1 GB, its source by 50 MB (under the line).
        page.figures = [mainPath: figures(build: 1 * gb, deps: 1 * gb, source: gb / 2 + 50_000_000), path: figures(build: 11_100_000_000, deps: 1 * gb)]
        let now = page.checkpointNow()
        let rows = DiskGrowth.rows(now: now, since: then)
        XCTAssertEqual(rows.map(\.name), ["shop · api — Build output", "shop · main — Dependencies"], "largest growth first, under 100 MB left out")
        XCTAssertEqual(rows.first?.delta, 9_100_000_000)
        XCTAssertEqual(rows.last?.delta, -1 * gb)
        XCTAssertEqual(
            DiskGrowth.summary(rows, since: then.date, now: now.date), "+\(DiskBytes.text(9_100_000_000)) of build output since yesterday",
            "what the person reads")
        // The model's own lines are the same comparison.
        page.checkpoints = [then]
        page.checkpointsRead = true
        XCTAssertEqual(page.growthRows().map(\.id), rows.map(\.id))
        page.section = .grew
        XCTAssertEqual(page.rows(filter: "").count, 2)
        XCTAssertEqual(page.rows(filter: "dependencies").count, 1)
        XCTAssertTrue(page.grewSummary?.hasPrefix("+") == true)
    }

    /// The checkpoint's time in 24 hours, whatever the locale: an
    /// afternoon's was said "02:44" by a 12-hour field.
    func testSinceSaysTheTimeIn24Hours() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone.current
        let afternoon = calendar.date(bySettingHour: 14, minute: 44, second: 0, of: Date())!
        XCTAssertEqual(DiskGrowth.since(afternoon, now: afternoon.addingTimeInterval(60)), "since today 14:44")
        XCTAssertEqual(DiskGrowth.since(afternoon.addingTimeInterval(-86_400), now: afternoon), "since yesterday")
    }

    func testAPartialOrChangedReadingIsNeverACheckpoint() {
        let page = page()
        var stale = figures(build: 3 * gb, deps: 0)
        stale.stale = true
        page.figures = [mainPath: figures(build: gb, deps: 0, partial: true), path: stale]
        XCTAssertTrue(page.checkpointNow().checkouts.isEmpty, "a cut walk would read as shrinking; a changed one as nothing")
        XCTAssertTrue(page.checkpointNow().isEmpty)
    }

    func testToolsAgentsAndElsewhereCompareWhenBothHaveThem() {
        let then = DiskCheckpoint(
            date: Date(timeIntervalSince1970: 0), tools: [.init(id: "docker-build", name: "Docker build cache", bytes: 1 * gb)],
            agents: [.init(id: "agent:claude", name: "Claude Code transcripts", bytes: 100_000_000)], elsewhere: 300 * gb)
        let now = DiskCheckpoint(
            date: Date(timeIntervalSince1970: 86_400),
            checkouts: [.init(path: "/w/new", name: "new", classes: ["build": 2 * gb], total: 2 * gb)],
            tools: [.init(id: "docker-build", name: "Docker build cache", bytes: 7 * gb), .init(id: "npm", name: "npm cache", bytes: 3 * gb)],
            agents: [.init(id: "agent:claude", name: "Claude Code transcripts", bytes: 500_000_000)], elsewhere: 302_300_000_000)
        let rows = DiskGrowth.rows(now: now, since: then)
        XCTAssertEqual(rows.map(\.name), ["Docker build cache", "Elsewhere — not read", "Claude Code transcripts", "npm cache", "new"])
        XCTAssertNil(rows.first { $0.name == "new" }?.delta, "not listed then: its size, no change claimed")
        XCTAssertNil(rows.first { $0.name == "npm cache" }?.delta)
        XCTAssertEqual(DiskGrowth.summary(rows, since: then.date, now: now.date).hasPrefix("Docker build cache +"), true)
        // A part one side didn't measure says nothing.
        var unmeasured = then
        unmeasured.tools = nil
        unmeasured.elsewhere = nil
        XCTAssertFalse(DiskGrowth.rows(now: now, since: unmeasured).contains { $0.kind == .tool || $0.kind == .elsewhere })
        XCTAssertTrue(DiskGrowth.summary([], since: now.date, now: now.date).hasPrefix("Nothing grew or shrank"))
    }

    func testElsewhereIsOnlySaidWhenEverythingListedWasRead() {
        let page = page()
        page.figures = [mainPath: figures(build: gb, deps: 0), path: figures(build: gb, deps: 0)]
        page.setCachesForTesting([tool("npm", "npm cache", gb)])
        DiskSpaceGuard.shared.override = DiskSpace(free: 100 * gb, total: 500 * gb)
        defer { DiskSpaceGuard.shared.override = nil }
        XCTAssertNil(page.checkpointNow().elsewhere, "Tools not measured whole")
        XCTAssertNil(page.checkpointNow(paths: [path]).elsewhere, "not every checkout")
    }

    // MARK: What is kept

    func testOneAnHourTheNewestOfADayAndNinetyDays() {
        let now = Date(timeIntervalSince1970: 200 * 86_400)
        func at(_ hoursAgo: Double, build: Int64 = 1) -> DiskCheckpoint {
            DiskCheckpoint(
                date: now.addingTimeInterval(-hoursAgo * 3600), checkouts: [.init(path: path, name: "api", classes: ["build": build], total: build)])
        }
        // Within the hour: replaced, merged, and not at all when nothing changed.
        let list = [at(2)]
        let replaced = DiskCheckpoints.adding(at(1.5, build: 2), to: list)
        XCTAssertEqual(replaced?.count, 1)
        XCTAssertEqual(replaced?.last?.checkouts.first?.total, 2)
        XCTAssertNil(DiskCheckpoints.adding(at(1.2, build: 2), to: replaced ?? []), "nothing new: nothing written")
        let toolsOnly = DiskCheckpoint(date: now.addingTimeInterval(-1.1 * 3600), tools: [.init(id: "npm", name: "npm cache", bytes: 5)])
        let merged = DiskCheckpoints.adding(toolsOnly, to: replaced ?? [])?.last
        XCTAssertEqual(merged?.checkouts.count, 1, "a part the newer one didn't read is kept")
        XCTAssertEqual(merged?.tools?.count, 1)
        XCTAssertEqual(DiskCheckpoints.adding(at(0), to: list)?.count, 2, "an hour on: another")
        XCTAssertNil(DiskCheckpoints.adding(DiskCheckpoint(date: now), to: list), "an empty one is never kept")
        // Hourly for two days, then one a day, never past 90 days.
        let hourly = (0..<(24 * 100)).map { at(Double($0) * 1.0) }.reversed()
        let pruned = DiskCheckpoints.pruned(Array(hourly), now: now)
        XCTAssertLessThanOrEqual(pruned.count, DiskCheckpoints.maxCount)
        XCTAssertTrue(pruned.allSatisfy { now.timeIntervalSince($0.date) <= DiskCheckpoints.keepDays })
        XCTAssertEqual(pruned.filter { now.timeIntervalSince($0.date) <= DiskCheckpoints.hourlyFor }.count, 49)
        XCTAssertEqual(pruned.map(\.date), pruned.map(\.date).sorted(), "oldest first")
        // A checkpoint is bounded.
        let many = DiskCheckpoint(
            date: now, checkouts: (0..<500).map { .init(path: "/w/\($0)", name: "\($0)", classes: [:], total: Int64($0)) })
        XCTAssertEqual(DiskCheckpoints.bounded(many).checkouts.count, DiskCheckpoints.maxCheckouts)
        XCTAssertEqual(DiskCheckpoints.bounded(many).checkouts.first?.total, 499, "the largest kept")
        // The baseline: the newest a day old, else the oldest.
        XCTAssertEqual(DiskCheckpoints.baseline(in: [at(50), at(30), at(2)], now: now)?.date, at(30).date)
        XCTAssertEqual(DiskCheckpoints.baseline(in: [at(5), at(2)], now: now)?.date, at(5).date)
    }

    func testTheKeptFileHoldsBytesByCheckoutAndClassOnly() async throws {
        Settings.shared.set("disk.history", .bool(true))
        let file = DiskCheckpoints.file(in: AppEnvironment.diskScansDirectory)
        DiskCheckpoints.forget(file)
        XCTAssertTrue(file.path.hasPrefix(AppEnvironment.supportDirectory.path), "the run's own support folder, never the user's")
        let page = page()
        page.figures = [mainPath: figures(build: gb, deps: 2 * gb), path: figures(build: 3 * gb, deps: 0)]
        page.wantedCheckouts = [mainPath, path]
        page.takeCheckpoint()
        let written = await eventually { page.checkpoints.count == 1 && FileManager.default.fileExists(atPath: file.path) }
        XCTAssertTrue(written, "taken off the main thread, kept on disk")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains(path), "a checkout by its path")
        for name in ["node_modules", ".next", "dist", "Pods"] {
            XCTAssertFalse(text.contains(name), "no folder below a class: \(name)")
        }
        let attributes = try FileManager.default.attributesOfItem(atPath: file.path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600)
        XCTAssertEqual(DiskCheckpoints.load(from: file).first?.checkouts.count, 2)
        // A new page reads it back.
        let again = self.page()
        again.readCheckpoints()
        let read = await eventually { again.checkpointsRead }
        XCTAssertTrue(read)
        XCTAssertEqual(again.checkpoints.count, 1)
    }

    /// D-14 narrowed: Folders' scans of a folder inside a checkout are kept
    /// 90 days, and none at all with `disk.history` off.
    func testFoldersHistoryIsNarrowedToNinetyDaysAndTheSetting() throws {
        let directory = AppEnvironment.diskScansDirectory.appendingPathComponent("stage5-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let now = Date()
        let old = DiskSnapshot(date: now.addingTimeInterval(-100 * 86_400), sizes: ["": 1])
        let recent = DiskSnapshot(date: now.addingTimeInterval(-86_400), sizes: ["": 2])
        DiskHistory.save([old, recent], for: "/w/shop", in: directory)
        XCTAssertEqual(DiskHistory.load(for: "/w/shop", in: directory, now: now).map(\.sizes), [recent.sizes], "past 90 days: dropped")
        DiskHistory.save([recent], for: "/w/other", in: directory)
        let stale = DiskHistory.file(for: "/w/other", in: directory)
        try FileManager.default.setAttributes([.modificationDate: now.addingTimeInterval(-91 * 86_400)], ofItemAtPath: stale.path)
        try Data("{}".utf8).write(to: directory.appendingPathComponent("unrelated.json"))
        XCTAssertEqual(DiskHistory.sweep(in: directory, all: false, now: now), 1, "a file untouched for 90 days goes")
        XCTAssertTrue(FileManager.default.fileExists(atPath: DiskHistory.file(for: "/w/shop", in: directory).path))
        XCTAssertEqual(DiskHistory.sweep(in: directory, all: true, now: now), 1, "history off: every kept scan goes")
        XCTAssertTrue(FileManager.default.fileExists(atPath: directory.appendingPathComponent("unrelated.json").path), "nothing but its own files")
    }

    func testWithHistoryOffNothingIsKeptOnDisk() async {
        let file = DiskCheckpoints.file(in: AppEnvironment.diskScansDirectory)
        DiskCheckpoints.save([DiskCheckpoint(date: Date(), elsewhere: 1)], to: file)
        Settings.shared.set("disk.history", .bool(false))
        let page = page()
        page.figures = [path: figures(build: gb, deps: 0)]
        page.wantedCheckouts = [path]
        page.takeCheckpoint()
        let taken = await eventually { page.checkpoints.count == 1 }
        XCTAssertTrue(taken, "the session's, in memory")
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "the kept file goes")
        page.readCheckpoints()
        XCTAssertEqual(page.checkpoints.count, 1, "nothing read from disk")
    }

    func testHidingThePageTakesACheckpointOfWhatItFollowed() async {
        Settings.shared.set("disk.history", .bool(false))
        let page = page()
        page.actions.knownCheckouts = { [mainPath, path] done in
            done([
                DiskKnownCheckout(path: mainPath, repository: mainPath, branch: "main", isMain: true),
                DiskKnownCheckout(path: path, repository: mainPath, branch: "api", isMain: false),
            ])
        }
        page.census = DiskCensus()
        page.section = .grew
        page.visible = true
        XCTAssertEqual(page.wantedCheckouts, [mainPath, path], "What Grew is the Mac's: every known checkout wanted")
        XCTAssertEqual(page.emptySentence, DiskPageModel.noCheckpoint)
        // As if the census had read them whole.
        page.figures = [mainPath: figures(build: gb, deps: 0), path: figures(build: 2 * gb, deps: 0)]
        page.visible = false
        XCTAssertTrue(page.census.wanted(by: page.checkoutsOwner).isEmpty, "hidden: given back")
        let taken = await eventually { page.checkpoints.count == 1 }
        XCTAssertTrue(taken)
        XCTAssertEqual(page.checkpoints.first?.checkouts.count, 2)
        // Keys: < and > step between checkpoints; elsewhere they say where they work.
        XCTAssertEqual(page.stepCheckpoint(later: true), "Already the latest checkpoint")
        page.section = .tools
        XCTAssertTrue(page.press("<"))
        XCTAssertEqual(page.keySaid, DiskPageModel.checkpointKeys)
        XCTAssertTrue(page.press("6") && page.section == .grew)
        page.visible = false
    }
}
