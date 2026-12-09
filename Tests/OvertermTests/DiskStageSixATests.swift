import CoreGraphics
import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDisk

/// Stage 6 of docs/design/disk/analysis.md, three of its items: the
/// treemap of one checkout (`DiskTreemap`, pure — squarified, tiles that
/// cover the rectangle by size, arrows between them; `m`), the kept scan
/// across launches (`DiskKept` — bytes by checkout and class only, 0600,
/// bounded, shown with its age until read again, never a checkpoint's).
/// New Task's Clone Dependencies is `TaskDependencyCloneTests`.
@MainActor
final class DiskStageSixATests: XCTestCase {
    private let gb: Int64 = 1_000_000_000
    private let path = "/w/shop/.worktrees/api"
    private let mainPath = "/w/shop"
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-disk6a-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
        for key in [DiskPageModel.sectionKey, DiskPageModel.scopeKey, DiskPageModel.groupingKey, DiskPageModel.extrasKey, DiskPageModel.treemapKey] {
            AppEnvironment.defaults.removeObject(forKey: key)
        }
        Settings.shared.set("disk.keptReadings", nil)
        DiskKept.forget(DiskKept.file(in: AppEnvironment.diskScansDirectory))
    }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    // MARK: The treemap

    func testTheTreemapCoversTheRectangleBySize() {
        let items = [("a", 600), ("b", 300), ("c", 60), ("d", 30), ("e", 10)].map { DiskTreemap.Item(id: $0.0, size: Int64($0.1)) }
        let rect = CGRect(x: 0, y: 0, width: 400, height: 250)
        let tiles = DiskTreemap.layout(items, in: rect)
        XCTAssertEqual(tiles.map(\.id), ["a", "b", "c", "d", "e"], "largest first")
        let total = tiles.reduce(0.0) { $0 + Double($1.rect.width * $1.rect.height) }
        XCTAssertEqual(total, 400 * 250, accuracy: 0.5, "the tiles cover it")
        for tile in tiles {
            let share = Double(items.first { $0.id == tile.id }!.size) / 1_000
            XCTAssertEqual(Double(tile.rect.width * tile.rect.height) / (400 * 250), share, accuracy: 0.001, "\(tile.id)'s area is its share")
            XCTAssertTrue(rect.insetBy(dx: -0.01, dy: -0.01).contains(tile.rect), "\(tile.id) inside")
        }
        for (i, a) in tiles.enumerated() {
            for b in tiles[(i + 1)...] {
                let overlap = a.rect.intersection(b.rect)
                XCTAssertTrue(overlap.isNull || overlap.width * overlap.height < 0.01, "\(a.id) and \(b.id) don't overlap")
            }
        }
        // Squarified: no sliver where a square fits. Ten equal items in a square: none worse than 3:1.
        let equal = (0..<9).map { DiskTreemap.Item(id: "f\($0)", size: 100) }
        for tile in DiskTreemap.layout(equal, in: CGRect(x: 0, y: 0, width: 300, height: 300)) {
            let ratio = max(tile.rect.width / tile.rect.height, tile.rect.height / tile.rect.width)
            XCTAssertLessThan(ratio, 3, "\(tile.id) \(tile.rect)")
        }
    }

    func testTheTreemapLeavesOutNothingAndEmptiness() {
        XCTAssertEqual(DiskTreemap.layout([DiskTreemap.Item(id: "a", size: 0), DiskTreemap.Item(id: "b", size: -1)], in: CGRect(x: 0, y: 0, width: 10, height: 10)), [])
        XCTAssertEqual(DiskTreemap.layout([DiskTreemap.Item(id: "a", size: 5)], in: .zero), [])
        let one = DiskTreemap.layout([DiskTreemap.Item(id: "a", size: 5)], in: CGRect(x: 0, y: 0, width: 10, height: 20))
        XCTAssertEqual(one.first?.rect, CGRect(x: 0, y: 0, width: 10, height: 20), "one item fills it")
    }

    func testArrowsGoToTheTileBeside() {
        // Two columns: a big tile left, two stacked right.
        let tiles = [
            DiskTreemap.Tile(id: "big", rect: CGRect(x: 0, y: 0, width: 200, height: 200), order: 0),
            DiskTreemap.Tile(id: "top", rect: CGRect(x: 200, y: 0, width: 100, height: 120), order: 1),
            DiskTreemap.Tile(id: "low", rect: CGRect(x: 200, y: 120, width: 100, height: 80), order: 2),
        ]
        XCTAssertEqual(DiskTreemap.neighbour(of: "big", .right, in: tiles), "top", "the nearer middle of the two beside it")
        XCTAssertEqual(DiskTreemap.neighbour(of: "low", .left, in: tiles), "big")
        XCTAssertEqual(DiskTreemap.neighbour(of: "top", .down, in: tiles), "low")
        XCTAssertEqual(DiskTreemap.neighbour(of: "low", .up, in: tiles), "top")
        XCTAssertNil(DiskTreemap.neighbour(of: "big", .left, in: tiles), "nothing that way")
        XCTAssertEqual(DiskTreemap.neighbour(of: nil, .right, in: tiles), "big", "nothing selected: the largest")
        XCTAssertEqual(DiskTreemap.tile(at: CGPoint(x: 250, y: 150), in: tiles)?.id, "low")
    }

    func testMIsTheTreemapKeyAndSaysWhyNot() {
        XCTAssertTrue(DiskKey.isWellFormed)
        XCTAssertEqual(DiskKey.of("m"), .treemap)
        let page = DiskPageModel()
        page.section = .checkouts
        XCTAssertTrue(page.press("m"))
        XCTAssertEqual(page.keySaid, DiskPageModel.treemapOnlyCheckouts, "nothing selected: why")
        page.section = .tools
        XCTAssertTrue(page.press("m"))
        XCTAssertEqual(page.keySaid, DiskPageModel.treemapOnlyCheckouts)
        page.section = .folders
        XCTAssertTrue(page.press("m"))
        XCTAssertEqual(page.keySaid, DiskPageModel.treemapOnlyCheckouts, "no checkout read in Folders")
        XCTAssertFalse(page.treemapShown)
        XCTAssertFalse(page.fold("item:/x", open: true), "← → are the list's while no treemap shows")
    }

    // MARK: The kept scan

    private func figures(build: Int64, deps: Int64, partial: Bool = false, stale: Bool = false) -> DiskCheckoutFigures {
        DiskCheckoutFigures(size: build + deps, frees: build + deps, partial: partial, build: build, dependencies: deps, files: 42, used: Date(), stale: stale)
    }

    private func page() -> DiskPageModel {
        let page = DiskPageModel()
        page.known = [
            DiskKnownCheckout(path: mainPath, repository: mainPath, branch: "main", isMain: true),
            DiskKnownCheckout(path: path, repository: mainPath, branch: "api", isMain: false),
        ]
        return page
    }

    func testOnlyWholeReadingsOfThisLaunchAreKept() {
        let at = Date()
        var kept = figures(build: gb, deps: 0)
        kept.kept = at.addingTimeInterval(-86_400)
        let readings = DiskKept.readings(
            ["/a": figures(build: gb, deps: gb), "/b": figures(build: gb, deps: 0, partial: true), "/c": figures(build: gb, deps: 0, stale: true), "/d": kept, "/e": figures(build: 1, deps: 1)],
            at: ["/a": at, "/b": at, "/c": at, "/d": at])
        XCTAssertEqual(readings.map(\.path), ["/a"], "partial, stale, kept and undated ones aren't")
        let back = readings[0].figures
        XCTAssertEqual(back.kept, at)
        XCTAssertEqual(back.size, 2 * gb)
        XCTAssertEqual(back.dependencies, gb)
        XCTAssertEqual(back.files, 0, "no file count kept")
        XCTAssertNil(back.used, "no modification time kept")
    }

    func testKeptReadingsAreMergedByPathAndBounded() {
        let now = Date()
        func reading(_ path: String, _ ago: TimeInterval, _ size: Int64 = 1) -> DiskKeptReading {
            DiskKeptReading(path: path, date: now.addingTimeInterval(-ago), figures: figures(build: size, deps: 0))
        }
        let list = [reading("/a", 3_600), reading("/old", 31 * 86_400)]
        XCTAssertNil(DiskKept.merging([], into: list, now: now))
        XCTAssertNil(DiskKept.merging([reading("/a", 7_200, 5)], into: [reading("/a", 3_600)], now: now), "an older reading never replaces a newer one")
        let merged = DiskKept.merging([reading("/a", 60, 9), reading("/b", 60)], into: list, now: now)
        XCTAssertEqual(merged?.map(\.path), ["/a", "/b"], "by path; past 30 days gone")
        XCTAssertEqual(merged?.first?.build, 9)
        let many = (0..<(DiskKept.maxCheckouts + 20)).map { reading("/c\($0)", Double($0)) }
        let bounded = DiskKept.pruned(many, now: now)
        XCTAssertEqual(bounded.count, DiskKept.maxCheckouts)
        XCTAssertTrue(bounded.contains { $0.path == "/c0" } && !bounded.contains { $0.path == "/c\(DiskKept.maxCheckouts + 19)" }, "the newest kept")
    }

    func testTheKeptFileHoldsBytesByCheckoutAndClassAndIsShownAtTheNextLaunch() async throws {
        Settings.shared.set("disk.keptReadings", .bool(true))
        let file = DiskKept.file(in: AppEnvironment.diskScansDirectory)
        DiskKept.forget(file)
        XCTAssertTrue(file.path.hasPrefix(AppEnvironment.supportDirectory.path), "the run's own support folder, never the user's")
        let read = Date().addingTimeInterval(-2 * 86_400 - 60)
        let first = page()
        first.figures = [mainPath: figures(build: gb, deps: 2 * gb), path: figures(build: 3 * gb, deps: 0)]
        first.figuresMade = [mainPath: (read, []), path: (read, [])]
        first.wantedCheckouts = [mainPath, path]
        first.keepReadings()
        let written = await eventually { FileManager.default.fileExists(atPath: file.path) && first.keptReadings.count == 2 }
        XCTAssertTrue(written, "written off the main thread")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains(path), "a checkout by its path")
        for name in ["node_modules", ".next", "dist", "files", "used"] { XCTAssertFalse(text.contains(name), "nothing but bytes by class: \(name)") }
        let attributes = try FileManager.default.attributesOfItem(atPath: file.path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600)

        // The next launch: a new page, nothing read yet.
        let next = page()
        next.wantedCheckouts = [mainPath, path]
        next.readKept()
        let shown = await eventually { next.keptRead && next.figures[path] != nil }
        XCTAssertTrue(shown, "the kept reading shown before any of this launch's")
        XCTAssertEqual(next.figures[path]?.kept.map { Int($0.timeIntervalSince1970) }, Int(read.timeIntervalSince1970))
        XCTAssertEqual(next.figures[path]?.build, 3 * gb)
        XCTAssertEqual(DiskPageModel.keptAge(read), "2 d ago")
        XCTAssertNotNil(next.keptNote)
        XCTAssertTrue(next.keptNote?.hasPrefix("2 checkouts shown as read") == true, next.keptNote ?? "")
        // Never a checkpoint's figure, nor kept again as this launch's.
        XCTAssertTrue(next.checkpointNow().checkouts.isEmpty, "What Grew never takes a kept reading for now")
        XCTAssertTrue(DiskKept.readings(next.figures, at: [path: Date()]).isEmpty)
        // A reading of this launch replaces it.
        next.figures[path] = figures(build: gb, deps: 0)
        next.showKept()
        XCTAssertNil(next.figures[path]?.kept, "never over this launch's reading")
    }

    func testWithTheSettingOffNothingIsKeptAndTheFileGoes() async {
        let file = DiskKept.file(in: AppEnvironment.diskScansDirectory)
        DiskKept.save([DiskKeptReading(path: path, date: Date(), figures: figures(build: gb, deps: 0))], to: file)
        Settings.shared.set("disk.keptReadings", .bool(false))
        let page = page()
        page.wantedCheckouts = [path]
        page.readKept()
        XCTAssertTrue(page.keptRead)
        XCTAssertTrue(page.keptReadings.isEmpty, "nothing read")
        page.figures = [path: figures(build: gb, deps: 0)]
        page.figuresMade = [path: (Date(), [])]
        page.keepReadings()
        let gone = await eventually { !FileManager.default.fileExists(atPath: file.path) }
        XCTAssertTrue(gone, "the kept file goes")
    }
}
