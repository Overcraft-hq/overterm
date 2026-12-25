import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDisk

/// pnpm's store in Disk ▸ Tools: a folder per store layout (`v3`, `v10`,
/// `v11`), `pnpm store prune` reaching only the current one — so the old
/// ones are their own row, to the Trash, and the current never is —, and
/// a store file hard-linked into a project's node_modules not counted in
/// what cleaning frees. A home of the test's own under `diskHome`: nothing
/// of the user's pnpm is read, nothing runs, nothing goes to the Trash.
final class DiskPnpmStoreTests: XCTestCase {
    private var home: URL!

    override func setUpWithError() throws {
        home = AppEnvironment.diskHome.appendingPathComponent("pnpm-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        DiskCensus.forgetSizes()
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: home)
        DiskCensus.forgetSizes()
    }

    private var store: String { home.standardizedFileURL.path + "/Library/pnpm/store" }

    @discardableResult
    private func file(_ relative: String, bytes: Int) throws -> String {
        let url = home.standardizedFileURL.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(repeating: 1, count: bytes).write(to: url)
        return url.path
    }

    private func link(_ target: String, at relative: String) throws {
        let url = home.standardizedFileURL.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.linkItem(atPath: target, toPath: url.path)
    }

    private func allocated(_ path: String) -> Int64 {
        var info = stat()
        return lstat(path, &info) == 0 ? Int64(info.st_blocks) * 512 : 0
    }

    func testTheCurrentStoreIsPrunedAndTheOldOnesGoToTheTrash() throws {
        let v3 = try file("Library/pnpm/store/v3/files/aa/one", bytes: 64_000)
        let v10 = try file("Library/pnpm/store/v10/files/bb/two", bytes: 128_000)
        let v10Linked = try file("Library/pnpm/store/v10/files/bb/three", bytes: 256_000)
        let v11Linked = try file("Library/pnpm/store/v11/files/cc/four", bytes: 32_000)
        let v11 = try file("Library/pnpm/store/v11/index/five", bytes: 16_000)
        try link(v10Linked, at: "project/node_modules/.pnpm/three")
        try link(v11Linked, at: "project/node_modules/.pnpm/four")
        // Neither a layout nor a folder: never a row's.
        try file("Library/pnpm/store/v12-tmp/x", bytes: 4_096)
        try FileManager.default.createSymbolicLink(atPath: store + "/v99", withDestinationPath: store + "/v10")

        let entries = DiskCaches.catalog(home: home, docker: false)
        let current = try XCTUnwrap(entries.first { $0.id == "pnpm" })
        let old = try XCTUnwrap(entries.first { $0.id == "pnpm-old" })
        XCTAssertEqual(entries.filter { $0.id.hasPrefix("pnpm") }.map(\.id), ["pnpm", "pnpm-old"], "two rows, the current first")

        XCTAssertEqual(current.name, "pnpm store (v11)", "the highest layout, the one pnpm store path names")
        XCTAssertEqual(current.paths, [store + "/v11"])
        XCTAssertEqual(current.clean, .command("pnpm store prune"), "the command unchanged")
        XCTAssertFalse(current.removesWhole, "prune keeps what projects use: said up to")

        XCTAssertEqual(old.name, "Old pnpm stores (v3, v10)", "by number, not text; the link and the stray folder left out")
        XCTAssertEqual(old.clean, .trash([store + "/v3", store + "/v10"]))
        XCTAssertTrue(old.note.contains("no longer uses these"))
        for path in old.paths { XCTAssertTrue(DiskPaths.isInside(path, store) && path != store, "strictly inside the store") }
        for entry in entries {
            guard case .trash(let paths) = entry.clean else { continue }
            XCTAssertFalse(paths.contains { DiskPaths.isInside(store + "/v11", $0) }, "the current store is never offered to the Trash")
        }

        // Each old store may go to the Trash as the catalogue's row; the
        // current one has no Trash row to ask about.
        let context = DiskReclaimContext(home: home.standardizedFileURL.path, checkouts: [], source: .catalog)
        for path in old.paths {
            XCTAssertNil(DiskReclaimCheck.refusal(DiskReclaimItem(path: path), facts: DiskPathFacts.read(path), context: context), path)
        }

        // Sizes: the whole, and what goes — never a file a project links.
        let oldRow = DiskPageModel.measured(old, fresh: true)
        XCTAssertEqual(oldRow.bytes, allocated(v3) + allocated(v10) + allocated(v10Linked))
        XCTAssertEqual(oldRow.frees, allocated(v3) + allocated(v10), "the linked file stays: node_modules holds it")
        XCTAssertEqual(oldRow.reclaimable, allocated(v3) + allocated(v10))
        XCTAssertTrue(oldRow.sizeText.hasSuffix(", frees up to " + DiskBytes.text(allocated(v3) + allocated(v10))), oldRow.sizeText)

        let currentRow = DiskPageModel.measured(current, fresh: true)
        XCTAssertEqual(currentRow.bytes, allocated(v11) + allocated(v11Linked))
        XCTAssertEqual(currentRow.frees, allocated(v11))
        XCTAssertEqual(currentRow.reclaimableText, "up to " + DiskBytes.text(allocated(v11)))
    }

    func testOnlyTheCurrentLayoutIsOneRowWithNoTrash() throws {
        try file("Library/pnpm/store/v10/files/aa/one", bytes: 8_192)
        let entries = DiskCaches.catalog(home: home, docker: false).filter { $0.id.hasPrefix("pnpm") }
        XCTAssertEqual(entries.map(\.id), ["pnpm"])
        XCTAssertEqual(entries.first?.paths, [store + "/v10"])
        let row = DiskPageModel.measured(try XCTUnwrap(entries.first), fresh: true)
        XCTAssertEqual(row.frees, row.bytes, "nothing linked: frees all of it")
        XCTAssertFalse(row.sizeText.contains("frees"), "said once, as the size")
    }

    func testAStoreWithoutLayoutsIsOneRowAsBefore() throws {
        try file("Library/pnpm/store/files/aa/one", bytes: 8_192)
        let entries = DiskCaches.catalog(home: home, docker: false).filter { $0.id.hasPrefix("pnpm") }
        XCTAssertEqual(entries.map(\.id), ["pnpm"])
        XCTAssertEqual(entries.first?.paths, [store])
        XCTAssertEqual(entries.first?.clean, .command("pnpm store prune"))
    }

    func testAFileLinkedOnlyInsideTheWalkIsFreed() throws {
        let one = try file("cache/a/one", bytes: 40_000)
        try link(one, at: "cache/b/one")
        let outside = try file("cache/a/two", bytes: 40_000)
        try link(outside, at: "elsewhere/two")
        let total = try XCTUnwrap(DiskWalk.total([home.standardizedFileURL.path + "/cache"], deadline: .distantFuture))
        XCTAssertEqual(total.bytes, allocated(one) + allocated(outside), "a file of two names counted once")
        XCTAssertEqual(total.frees, allocated(one), "both names inside: it goes; one outside: it stays")
    }
}
