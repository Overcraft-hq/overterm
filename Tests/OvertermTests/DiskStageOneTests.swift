import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermDisk
@testable import OvertermShell

/// Builds a tree in the test's own folder from a description (design
/// 10.2): files of a size, hard links, clones, symlinks pointing outside,
/// marker files. Never the person's home: `AppEnvironment.diskHome` is the
/// test run's.
struct DiskTreeBuilder {
    let base: URL

    init(_ name: String) throws {
        base = AppEnvironment.diskHome.appendingPathComponent("\(name)-\(UUID().uuidString)", isDirectory: true).standardizedFileURL
        try FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
    }

    func path(_ relative: String) -> String { base.appendingPathComponent(relative).path }

    @discardableResult
    func file(_ relative: String, bytes: Int = 4_096) throws -> String {
        let url = base.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        // Random bytes: a file of zeros may be stored sparse or compressed.
        var data = Data(count: bytes)
        if bytes > 0 { data.withUnsafeMutableBytes { buffer in arc4random_buf(buffer.baseAddress!, bytes) } }
        try data.write(to: url)
        return url.path
    }

    func folder(_ relative: String) throws {
        try FileManager.default.createDirectory(at: base.appendingPathComponent(relative), withIntermediateDirectories: true)
    }

    func hardLink(_ existing: String, _ relative: String) throws {
        let url = base.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard link(path(existing), url.path) == 0 else { throw CocoaError(.fileWriteUnknown) }
    }

    /// A clone, or false when the volume can't make one (the test says so and skips).
    func clone(_ existing: String, _ relative: String) throws -> Bool {
        let url = base.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        return clonefile(path(existing), url.path, 0) == 0
    }

    func symlink(_ relative: String, to target: String) throws {
        let url = base.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(atPath: url.path, withDestinationPath: target)
    }

    func remove() { try? FileManager.default.removeItem(at: base) }
}

/// Stage 1 of docs/design/disk/analysis.md (10.2): one walker under the
/// three readers, Size and Frees without counting twice, the classes, one
/// census, and what Tab Info and the removals' questions say.
@MainActor
final class DiskStageOneTests: XCTestCase {
    private var trees: [DiskTreeBuilder] = []

    override func tearDown() async throws {
        for tree in trees { tree.remove() }
        trees = []
    }

    private func tree(_ name: String) throws -> DiskTreeBuilder {
        let tree = try DiskTreeBuilder(name)
        trees.append(tree)
        return tree
    }

    private func scan(_ root: String, clones: Bool = true) -> DiskScanResult? {
        DiskWalk.scan(root: root, options: DiskWalk.Options(home: AppEnvironment.diskHome.path, clones: clones))
    }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    // MARK: DiskWalk

    func testAHardLinkedFileIsCountedOnceAndFreesOnlyWithAllItsNames() throws {
        let tree = try tree("links")
        try tree.file("store/blob.bin", bytes: 2 * 1_048_576)
        try tree.hardLink("store/blob.bin", "project/node_modules/blob.bin")
        guard let result = scan(tree.base.path) else { return XCTFail("scanned") }
        XCTAssertLessThan(result.root.size, 3 * 1_048_576, "two names, one file: counted once (\(result.root.size))")
        XCTAssertGreaterThanOrEqual(result.root.size, 2 * 1_048_576)
        let project = result.root.folder(at: tree.path("project"))?.size ?? 0
        XCTAssertEqual(max(0, project - DiskSizes.unfreed([tree.path("project")], in: result.shared)), 0, "its other name is outside: it frees nothing")
        XCTAssertEqual(DiskSizes.unfreed([tree.base.path], in: result.shared), 0, "both names inside: the whole frees")
        let total = DiskWalk.total([tree.path("store"), tree.path("project")], deadline: .distantFuture)?.bytes ?? 0
        XCTAssertLessThan(total, 3 * 1_048_576, "a total across paths counts the link once too")
    }

    func testASymlinkToTheRootChangesNothing() throws {
        let tree = try tree("symlink")
        try tree.file("a/x.bin", bytes: 1_048_576)
        guard let before = scan(tree.base.path) else { return XCTFail("scanned") }
        try tree.symlink("a/root", to: "/")
        try tree.symlink("out", to: AppEnvironment.diskHome.path)
        guard let after = scan(tree.base.path) else { return XCTFail("scanned") }
        XCTAssertEqual(after.root.fileCount, before.root.fileCount, "the links are never followed, nor counted as files (as `DiskUsage` was)")
        XCTAssertLessThan(after.root.size - before.root.size, 64 * 1_024)
    }

    func testEveryBoundGivesAPartialResult() throws {
        let tree = try tree("bounds")
        for index in 0..<30 { try tree.file("f/\(index).bin", bytes: 1_024) }
        let entries = DiskWalk.scan(root: tree.base.path, options: DiskWalk.Options(limits: DiskScanner.Limits(seconds: 60, entries: 5, depth: 48)))
        XCTAssertEqual(entries?.partial, true, "entries")
        let time = DiskWalk.scan(root: tree.base.path, options: DiskWalk.Options(limits: DiskScanner.Limits(seconds: 0, entries: 1_000, depth: 48)))
        XCTAssertEqual(time?.partial, true, "time")
        let depth = DiskWalk.scan(root: tree.base.path, options: DiskWalk.Options(limits: DiskScanner.Limits(seconds: 60, entries: 1_000, depth: 0)))
        XCTAssertEqual(depth?.partial, true, "depth")
        XCTAssertFalse(entries?.freesKnown ?? true, "past a bound nothing is said to free")
    }

    func testClonesAreSizedInFullAndFreedOnceTogether() throws {
        let tree = try tree("clones")
        let size = 2 * 1_048_576
        try tree.file("trio/a.bin", bytes: size)
        guard try tree.clone("trio/a.bin", "trio/b.bin"), try tree.clone("trio/a.bin", "trio/c.bin") else {
            throw XCTSkip("the test's volume makes no clones (VOL_CAP_INT_CLONE)")
        }
        try tree.file("solo/x.bin", bytes: size)
        guard try tree.clone("solo/x.bin", "other/y.bin") else { throw XCTSkip("no clones here") }
        guard let result = scan(tree.base.path) else { return XCTFail("scanned") }
        guard let trio = result.root.folder(at: tree.path("trio")) else { return XCTFail("trio kept") }
        XCTAssertGreaterThanOrEqual(trio.size, Int64(3 * size), "a clone in full, as du counts")
        XCTAssertEqual(Double(trio.frees), Double(size), accuracy: Double(size) * 0.05, "the family's blocks once, all its members here")
        guard let solo = result.root.folder(at: tree.path("solo")) else { return XCTFail("solo kept") }
        XCTAssertEqual(solo.frees, 0, "its clone is outside: removing it alone gives back nothing")
        XCTAssertEqual(
            Double(DiskSizes.of([tree.path("solo"), tree.path("other")], size: solo.size * 2, in: result.shared).frees), Double(size),
            accuracy: Double(size) * 0.05, "together, Frees of the union: the family once")
        let plain = scan(tree.base.path, clones: false)
        XCTAssertTrue(plain?.shared.families.isEmpty ?? false, "a walk told not to read clone facts reads none")
    }

    // MARK: DiskSizes, 7.4's table

    func testSizesTable() {
        var table = DiskSharedTable()
        let root = "/r"
        for (index, folder) in ["/r/a", "/r/a", "/r/a"].enumerated() {
            table.clone(7, count: 3, member: DiskSharedTable.Clone(folder: folder, bytes: 20, privateBytes: 0, whole: true))
            _ = index
        }
        XCTAssertEqual(DiskSizes.of(["/r/a"], size: 60, in: table).frees, 20, "three clones in one folder: Size 60, Frees 20")
        var one = DiskSharedTable()
        one.clone(8, count: 3, member: DiskSharedTable.Clone(folder: "/r/b", bytes: 20, privateBytes: 0, whole: true))
        XCTAssertEqual(DiskSizes.of(["/r/b"], size: 20, in: one).frees, 0, "one of them alone: Size 20, Frees 0")
        var partly = DiskSharedTable()
        partly.clone(9, count: 1, member: DiskSharedTable.Clone(folder: "/r/c", bytes: 20, privateBytes: 1, whole: false))
        XCTAssertEqual(DiskSizes.of(["/r/c"], size: 20, in: partly).frees, 1, "a changed clone: its private bytes only (measured, 3.13)")
        var links = DiskSharedTable()
        links.link(.init(device: 1, inode: 5), bytes: 100, count: 2, folder: "/r/store")
        links.link(.init(device: 1, inode: 5), bytes: 100, count: 2, folder: "/r/node_modules")
        XCTAssertEqual(DiskSizes.of(["/r/store"], size: 100, in: links).frees, 0, "a store's link outside: nothing")
        XCTAssertEqual(DiskSizes.of(["/r/store", "/r/node_modules"], size: 100, in: links).frees, 100, "with the store: the whole")
        XCTAssertEqual(DiskSizes.common(["/r/a/b", "/r/a/c/d"]), "/r/a")
        XCTAssertEqual(DiskSizes.common(["/a", "/b"]), "/")
        _ = root
        // The tree's annotation says what the table says, folder by folder.
        let top = DiskFolder(path: "/r")
        let store = DiskFolder(name: "store", parent: top)
        let modules = DiskFolder(name: "node_modules", parent: top)
        top.children = [store, modules]
        store.size = 100
        top.size = 100
        DiskSizes.annotate(top, with: links)
        XCTAssertEqual(store.unfreed, DiskSizes.unfreed(["/r/store"], in: links))
        XCTAssertEqual(top.unfreed, DiskSizes.unfreed(["/r"], in: links))
        XCTAssertEqual(DiskBytes.frees(900_000_000, of: 1_000_000_000), "frees about 900 MB")
        XCTAssertNil(DiskBytes.frees(980_000_000, of: 1_000_000_000), "within 5%: not said")
    }

    // MARK: DiskRules

    func testEveryRuleWantsItsMarkerAndGitDecides() {
        func rule(_ name: String, beside: Set<String>, inside: Set<String> = [], above: [Set<String>] = [], parent: String = "app", terraform: Bool = false) -> DiskRule? {
            DiskRules.rule(for: DiskRules.Facts(name: name, beside: beside, parentName: parent, inside: inside, above: above, inTerraform: terraform))
        }
        XCTAssertEqual(rule(".build", beside: ["Package.swift"])?.diskClass, .build)
        XCTAssertNil(rule(".build", beside: []), "no marker: not a rule")
        XCTAssertEqual(rule("target", beside: ["Cargo.toml"])?.comesBack, "cargo build")
        XCTAssertEqual(rule("node_modules", beside: ["package.json"])?.diskClass, .dependencies)
        XCTAssertNil(rule("node_modules", beside: ["README.md"]))
        XCTAssertEqual(rule(".venv", beside: [], inside: ["pyvenv.cfg"])?.diskClass, .dependencies)
        XCTAssertEqual(rule("__pycache__", beside: [], above: [["pyproject.toml"]])?.diskClass, .build, "a Python tool's cache anywhere under the project")
        XCTAssertEqual(rule("DerivedData", beside: [], parent: "ios")?.diskClass, .build)
        XCTAssertEqual(rule("cmake-build-debug", beside: ["CMakeLists.txt"])?.diskClass, .build)
        XCTAssertEqual(rule("whatever", beside: [], inside: ["CACHEDIR.TAG"])?.diskClass, .cache)
        XCTAssertEqual(rule("providers", beside: ["main.tf"], terraform: true)?.diskClass, .dependencies)
        XCTAssertNil(rule("providers", beside: ["main.tf"]), "Terraform's two only inside .terraform")
        for generic in ["dist", "build", "out", "bin", "obj", "deps"] {
            XCTAssertNil(rule(generic, beside: ["README.md"]), "\(generic) without its marker is Not recognised")
        }
        for notRules in ["env", "Library", "Logs", "coverage"] {
            XCTAssertNil(rule(notRules, beside: ["package.json", "pyproject.toml"]), "kondo's and npkill's \(notRules) is not a rule here")
        }
        guard let build = rule("dist", beside: ["package.json"]) else { return XCTFail("dist with package.json") }
        XCTAssertEqual(DiskRules.decide(build, tracksInside: true, ignored: true), .source, "a tracked file inside: Source")
        XCTAssertEqual(DiskRules.decide(build, tracksInside: false, ignored: false), .notRecognised, "not ignored by git: not recognised")
        XCTAssertEqual(DiskRules.decide(build, tracksInside: false, ignored: true), .build)
        XCTAssertTrue(DiskRules.isState(".git"))
        XCTAssertTrue(DiskRules.isState(".env.local"))
        XCTAssertTrue(DiskRules.isState("terraform.tfstate"))
        XCTAssertFalse(DiskRules.isState("src"))
    }

    func testACheckoutIsClassedAgainstGit() async throws {
        let tree = try tree("classed")
        try tree.file("package.json", bytes: 100)
        try tree.file(".gitignore", bytes: 0)
        try "node_modules\n.next\ndist\n".write(toFile: tree.path(".gitignore"), atomically: true, encoding: .utf8)
        try tree.file("src/app.ts", bytes: 1_200_000)
        try tree.file("node_modules/pkg/index.js", bytes: 1_300_000)
        try tree.file(".next/cache/a.bin", bytes: 1_500_000)
        try tree.file("data/blob.bin", bytes: 1_100_000)
        try tree.file("tracked-dist/dist/kept.js", bytes: 1_100_000)
        try tree.file("tracked-dist/package.json", bytes: 10)
        let top = tree.base.path
        func git(_ arguments: [String]) throws { _ = try Git.runBlocking(Git.executable, arguments, in: tree.base, success: [0], timeout: 20) }
        try git(["init", "-q", "-b", "main"])
        try git(["-c", "user.email=t@t", "-c", "user.name=t", "add", "-f", "package.json", ".gitignore", "src", "tracked-dist"])
        try git(["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "init"])
        let census = DiskCensus()
        census.want(top, as: .checkout(top: top), owner: self)
        let read = await eventually { census.reading(of: top) != nil }
        XCTAssertTrue(read)
        guard let reading = census.reading(of: top), let report = reading.report else { return XCTFail("classed") }
        XCTAssertEqual(reading.diskClass(of: tree.path(".next")), .build)
        XCTAssertEqual(reading.diskClass(of: tree.path("node_modules")), .dependencies)
        XCTAssertEqual(reading.diskClass(of: tree.path("data")), .state, "data: State, never offered")
        XCTAssertEqual(reading.diskClass(of: tree.path("tracked-dist/dist")), .source, "a tracked file inside: Source")
        XCTAssertEqual(report.rows.first?.title, "Build output")
        XCTAssertEqual(report.rows.first?.folders, [".next"])
        XCTAssertTrue(report.rows.contains { $0.diskClass == .dependencies && $0.folders == ["node_modules"] })
        XCTAssertTrue(report.rows.contains { $0.title == "Source and git" })
        XCTAssertEqual(report.rows.reduce(0) { $0 + $1.bytes }, report.total, "every byte in one class")
        XCTAssertTrue(report.removalLine.hasPrefix("Frees about "), report.removalLine)
        XCTAssertTrue(report.removalLine.contains("of it build output"), report.removalLine)
        census.unwant(self)
    }

    // MARK: DiskCensus

    func testTwoOwnersWantingOneRootCauseOneWalk() async throws {
        let tree = try tree("census")
        try tree.file("a/x.bin", bytes: 1_048_576)
        let census = DiskCensus()
        let gate = DispatchSemaphore(value: 0)
        let calls = Counter()
        census.walker = { root, kind, isCancelled, progress in
            calls.add()
            gate.wait()
            return DiskWalk.scan(root: root, options: DiskWalk.Options(limits: kind.limits), isCancelled: isCancelled)
        }
        let first = NSObject()
        let second = NSObject()
        census.want(tree.base.path, as: .folder(), owner: first)
        census.want(tree.base.path, as: .folder(), owner: second)
        gate.signal()
        let done = await eventually { census.reading(of: tree.base.path) != nil }
        XCTAssertTrue(done)
        XCTAssertEqual(census.walks, 1, "two windows' wants: one walk, one tree")
        XCTAssertEqual(calls.value, 1)
        census.want(tree.base.path, as: .folder(), owner: first)
        XCTAssertEqual(census.walks, 1, "a fresh reading is shared, not walked again")
        census.markStale(tree.path("a/x.bin"))
        XCTAssertEqual(census.reading(of: tree.base.path)?.stale, true, "a change under it: stale")
        XCTAssertEqual(census.walks, 1, "stale never starts a walk by itself")
        gate.signal()
        census.want(tree.base.path, as: .folder(), owner: second)
        XCTAssertEqual(census.walks, 2, "wanted while stale: read again")
        _ = await eventually { census.reading(of: tree.base.path)?.stale == false }
    }

    func testUnwantedNothingReadsAndAWalkNobodyWantsStops() async throws {
        let census = DiskCensus()
        let started = Counter()
        let stopped = Counter()
        census.walker = { _, _, isCancelled, _ in
            started.add()
            while !isCancelled() { usleep(5_000) }
            stopped.add()
            return nil
        }
        try? await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(census.walks, 0, "nothing wanted: nothing read")
        let owner = NSObject()
        census.want("/nonexistent-\(UUID().uuidString)", as: .folder(), owner: owner)
        XCTAssertEqual(census.walks, 1)
        census.unwant(owner)
        // Unwanted before its queue got to it, it never starts; started, it stops.
        try? await Task.sleep(for: .milliseconds(300))
        let ended = await eventually { stopped.value == started.value }
        XCTAssertTrue(ended, "unwanted: its walk stopped")
        XCTAssertTrue(census.progress.isEmpty)
    }

    func testAQuestionWaitsAtMostItsSeconds() async throws {
        let census = DiskCensus()
        census.walker = { _, _, isCancelled, _ in
            while !isCancelled() { usleep(5_000) }
            return nil
        }
        var answer: DiskCensus.Reading?? = .none
        let started = Date()
        census.await("/nowhere-\(UUID().uuidString)", as: .folder(), within: 0.2) { answer = .some($0) }
        let answered = await eventually(3) { answer != nil }
        XCTAssertTrue(answered)
        XCTAssertNil(answer ?? nil, "no reading in time: the line is left out")
        XCTAssertLessThan(Date().timeIntervalSince(started), 2)
    }

    func testEveryCensusWalkRunsOnAGCDQueue() async throws {
        let tree = try tree("queue")
        try tree.file("x.bin", bytes: 1_024)
        let census = DiskCensus()
        let seen = Counter()
        census.walkStarted = { onQueue in if onQueue { seen.add() } }
        census.want(tree.base.path, as: .folder(), owner: self)
        census.size([tree.base.path], key: "q")
        let done = await eventually { seen.value == 2 && census.sizes["q"] != nil && census.reading(of: tree.base.path) != nil }
        XCTAssertTrue(done, "a walk never holds a Swift-concurrency thread")
        census.unwant(self)
    }

    // MARK: Move to Trash reads a stale scan again (6.1, 1)

    func testAScanOlderThanTenMinutesIsReadAgainBeforeTrashAsks() async throws {
        let tree = try tree("stale")
        try tree.file("scan/heavy/blob.bin", bytes: 2 * 1_048_576)
        let root = tree.path("scan")
        let census = DiskCensus()
        let calls = Counter()
        census.walker = { root, kind, isCancelled, progress in
            calls.add()
            guard let result = DiskWalk.scan(root: root, options: DiskWalk.Options(limits: kind.limits), isCancelled: isCancelled) else { return nil }
            // The first scan is made to look eleven minutes old.
            guard calls.value == 1 else { return result }
            return DiskScanResult(
                root: result.root, unreadable: result.unreadable, partial: result.partial, date: Date().addingTimeInterval(-660), passedOver: result.passedOver,
                shared: result.shared, top: result.top, dataless: result.dataless)
        }
        let disk = DiskPageModel()
        disk.census = census
        disk.section = .folders
        var asked: [String] = []
        disk.actions.trash = { request, done in
            asked.append(request.title)
            done([])
        }
        disk.scanFolder(root)
        _ = await eventually { disk.scanned != nil && disk.scanning == nil }
        guard let row = disk.rows(filter: "").compactMap({ row -> DiskItemRow? in if case .item(let item) = row { return item } else { return nil } }).first
        else { return XCTFail("a row") }
        disk.trash(row)
        XCTAssertTrue(asked.isEmpty, "not asked from an old scan")
        let readAgain = await eventually { !asked.isEmpty }
        XCTAssertTrue(readAgain, "read again, then asked")
        XCTAssertEqual(calls.value, 2)
        XCTAssertEqual(asked, ["Move “heavy” to the Trash?"])
        disk.stopScan()
    }

    func testBigFilesRowsInsideACheckoutCarryClassAndFrees() {
        var row = DiskItemRow(id: "item:/r/.next", name: ".next", path: "/r/.next", kind: .folder, size: 2_000_000_000, share: 0.5, delta: nil)
        row.diskClass = .build
        row.frees = 1_000_000_000
        XCTAssertEqual(row.classText, "Build output")
        XCTAssertEqual(row.freesText, "about 1 GB")
        row.frees = 1_990_000_000
        XCTAssertNil(row.freesText, "within 5% of its size: not said")
        let columns = DiskPageModel().columns.map(\.id)
        XCTAssertTrue(columns.contains("class") || DiskPageModel().section == .tools)
    }

    // MARK: What it says

    func testTabInfosWordsAndTheRemovalsLine() {
        func b(_ bytes: Int64) -> String { DiskBytes.text(bytes) }
        XCTAssertEqual(DiskText.header(total: 5_200_000_000, frees: 4_900_000_000, files: 12_034, partial: false), "\(b(5_200_000_000)) · frees about \(b(4_900_000_000)) · 12,034 files")
        XCTAssertEqual(DiskText.header(total: 5_200_000_000, frees: 5_150_000_000, files: 3, partial: false), "\(b(5_200_000_000)) · 3 files")
        XCTAssertEqual(DiskText.header(total: 5_200_000_000, frees: nil, files: 3, partial: true), "≥ \(b(5_200_000_000)) · 3 files")
        XCTAssertEqual(DiskText.volume(DiskSpace(free: 40_000_000_000, total: 994_000_000_000), name: "Macintosh HD"), "Macintosh HD: \(b(40_000_000_000)) available of \(b(994_000_000_000))")
        let report = DiskClassReport(
            total: 5_000_000_000, frees: 3_900_000_000, partial: false,
            rows: [
                .init(diskClass: .build, bytes: 3_200_000_000, frees: nil, folders: [".next"]),
                .init(diskClass: .source, bytes: 1_800_000_000, frees: nil, folders: []),
            ])
        XCTAssertEqual(report.removalLine, "Frees about \(b(3_900_000_000)); \(b(3_200_000_000)) of it build output.")
        XCTAssertEqual(DiskClassReport.removalLine([report, report]), "Frees about \(b(7_800_000_000)); \(b(6_400_000_000)) of it build output.")
        var partial = report
        partial.partial = true
        XCTAssertTrue(partial.removalLine.hasPrefix("Frees at least"), "a partial read: at least")
        var agents = DiskAgentLines(worktrees: 3, worktreesSize: DiskTotal(bytes: 11_000_000_000, files: 9, partial: false), transcriptsExist: true)
        XCTAssertEqual(agents.lines, ["Claude's transcripts for this checkout: measuring…", "Made by an agent: 3 worktrees, 11 GB"])
        agents.transcripts = DiskTotal(bytes: 410_000_000, files: 4, partial: false)
        XCTAssertEqual(agents.lines.first, "Claude's transcripts for this checkout: 410 MB")
        XCTAssertEqual(DiskAgentLines(worktrees: 0).lines, [], "nothing of the agents': no line")
    }

    func testFinishAndArchiveSayWhatTheyFree() {
        let line = "Frees about 3.9 GB; 3.2 GB of it build output."
        var facts = FinishTask.Facts(name: "feat", path: "/r/feat", branch: "feat")
        facts.frees = line
        let row = FinishTask.rows(facts).first { $0.step == .worktree }
        XCTAssertTrue(row?.detail.contains(line) ?? false, row?.detail ?? "no row")
        let archive = TaskArchive.question(TaskArchive.Facts(name: "feat", branch: "feat", frees: line))
        XCTAssertTrue(archive.detail.contains(line), archive.detail)
        XCTAssertFalse(TaskArchive.question(TaskArchive.Facts(name: "feat", branch: "feat")).detail.contains("Frees"), "not read in time: left out")
    }

    // MARK: The guard (6.9)

    func testTheGuardReadsOnlyWhileAWindowIsVisible() {
        let guarded = DiskSpaceGuard()
        let window = NSObject()
        XCTAssertFalse(guarded.isTicking)
        guarded.window(window, visible: true)
        XCTAssertTrue(guarded.isTicking, "a window on screen: a read a minute")
        guarded.window(window, visible: false)
        XCTAssertFalse(guarded.isTicking, "none on screen: nothing read")
    }
}

private final class Counter: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    var value: Int { lock.withLock { count } }
    func add() { lock.withLock { count += 1 } }
}
