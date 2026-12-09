import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermDisk
@testable import OvertermDocker
@testable import OvertermShell

/// The Disk page (Signalbox's disk manager): the cache catalog over a
/// home of the test's own, the bounded size walk, Folders' scan, its
/// ranking and what grew, the low-disk level, Activity's `4` and what its
/// questions say. Temporary folders only: nothing of the user's home
/// is read, and nothing goes to the Trash.
@MainActor
final class DiskPageTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-disk-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
        AppEnvironment.defaults.removeObject(forKey: DiskPageModel.sectionKey)
        ActivityPageModel.forgetView()
    }

    /// A file of `bytes` at `relative`, its folders made.
    @discardableResult
    private func file(_ relative: String, bytes: Int = 4_096, modified: Date? = nil) throws -> URL {
        let url = folder.appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(count: bytes).write(to: url)
        if let modified { try FileManager.default.setAttributes([.modificationDate: modified], ofItemAtPath: url.path) }
        return url
    }

    private func mkdir(_ relative: String) throws {
        try FileManager.default.createDirectory(at: folder.appendingPathComponent(relative), withIntermediateDirectories: true)
    }

    // MARK: The catalog

    func testTheCatalogListsOnlyWhatIsThereAndSaysWhatCleanDoes() throws {
        let now = Date()
        try file(".npm/_cacache/index-v5/aa", bytes: 10_000)
        try file("Library/Developer/Xcode/DerivedData/Shop-abc/Build/x.o", bytes: 20_000)
        try file("Library/Developer/Xcode/DerivedData/Lib-def/Build/y.o")
        try mkdir(".gradle/caches/modules-2")
        try file("Downloads/old.dmg", modified: now.addingTimeInterval(-40 * 86_400))
        try file("Downloads/new.dmg", modified: now.addingTimeInterval(-2 * 86_400))
        try file("Downloads/notes.txt", modified: now.addingTimeInterval(-90 * 86_400))
        let entries = DiskCaches.catalog(home: folder, docker: false, now: now, downloads: true)
        let ids = entries.map(\.id)
        XCTAssertEqual(ids, ["npm", "gradle", "xcode-derived", "downloads-installers"], "only the tools whose folders are there, none of Docker's")
        let home = folder.standardizedFileURL.path
        XCTAssertEqual(entries[0].clean, .command("npm cache clean --force"), "the tool's own command, typed as shown")
        XCTAssertEqual(entries[1].clean, .trash([home + "/.gradle/caches"]), "a folder goes to the Trash, never rm")
        guard case .trash(let derived) = entries[2].clean else { return XCTFail("DerivedData's projects to the Trash") }
        XCTAssertEqual(derived.map { ($0 as NSString).lastPathComponent }, ["Lib-def", "Shop-abc"], "each project in it, the folder kept")
        XCTAssertEqual(entries[3].clean, .trash([home + "/Downloads/old.dmg"]), "an installer a month old, not a new one nor another file")
        XCTAssertTrue(entries[3].strong)
        XCTAssertEqual(entries[1].clean.said(home: home), "Move ~/.gradle/caches to the Trash")
        XCTAssertEqual(DiskCacheClean.none("why").cleans, false)

        let docker = DiskCaches.catalog(home: folder, docker: true, now: now)
        XCTAssertEqual(docker.prefix(4).map(\.id), ["docker-build", "docker-images", "docker-containers", "docker-volumes"])
        XCTAssertTrue(docker.prefix(4).allSatisfy { $0.clean == .docker && $0.paths.isEmpty }, "Docker's through its page, sized by its engine")
    }

    func testMiseKeepsEachToolsNewestByNumber() throws {
        for version in ["9.0.0", "18.20.1", "20.1.0"] { try mkdir(".local/share/mise/installs/node/\(version)") }
        try mkdir(".local/share/mise/installs/python/3.12.1")
        let installs = folder.appendingPathComponent(".local/share/mise/installs/node")
        try FileManager.default.createSymbolicLink(atPath: installs.appendingPathComponent("latest").path, withDestinationPath: installs.appendingPathComponent("20.1.0").path)
        let old = DiskCaches.miseOldVersions(root: folder.appendingPathComponent(".local/share/mise/installs").path)
        XCTAssertEqual(old.map(\.version), ["9.0.0", "18.20.1"], "numeric order, not text's; mise's alias links left out; python's only one kept")
        XCTAssertEqual(DiskCaches.miseUninstall(old), "mise uninstall node@9.0.0 node@18.20.1")
        XCTAssertEqual(ShellWord.quoted("odd name"), "'odd name'", "quoted by the one ShellWord (design 9.7)")
        XCTAssertEqual(ShellWord.quoted("it's"), "'it'\\''s'")
    }

    func testTheSizeWalkIsBounded() throws {
        for index in 0..<50 { try file("cache/\(index % 5)/\(index).bin", bytes: 8_192) }
        let path = folder.appendingPathComponent("cache").path
        let whole = try XCTUnwrap(DiskSizer.measure([path], deadline: .distantFuture))
        XCTAssertEqual(whole.files, 50)
        XCTAssertGreaterThanOrEqual(whole.bytes, 50 * 8_192, "allocated bytes, at least the files' own")
        XCTAssertFalse(whole.partial)
        let short = try XCTUnwrap(DiskSizer.measure([path], deadline: .distantFuture, maxEntries: 10))
        XCTAssertTrue(short.partial, "stopped at its bound: said as at least")
        XCTAssertLessThan(short.files, 50)
        XCTAssertNil(DiskSizer.measure([folder.appendingPathComponent("absent").path], deadline: .distantFuture), "nothing there: no size")

        let entry = DiskCacheEntry(id: "x", name: "X cache", paths: [path], clean: .trash([path]))
        let row = DiskPageModel.measured(entry)
        XCTAssertEqual(row.state, .measured)
        XCTAssertEqual(row.reclaimable, row.bytes)
        XCTAssertEqual(DiskCacheRow(entry: entry, bytes: 5_000_000_000, partial: true, state: .measured).sizeText, "≥ " + DiskBytes.text(5_000_000_000))
    }

    // MARK: Big Files

    func testAScanRanksFoldersAndFoldsTheSmallOnes() throws {
        try file("big/a.bin", bytes: 3 * 1_048_576)
        try file("big/inner/b.bin", bytes: 2 * 1_048_576)
        try file("mid/c.bin", bytes: 2 * 1_048_576)
        try file("tiny/d.txt", bytes: 100)
        try file("top.bin", bytes: 1_200_000)
        let root = folder.standardizedFileURL.path
        let result = try XCTUnwrap(DiskScanner.scan(root: root, home: root))
        XCTAssertFalse(result.partial)
        XCTAssertEqual(result.root.children.map(\.name), ["big", "mid"], "largest first; the tiny folder folded")
        XCTAssertEqual(result.root.otherCount, 1, "tiny/ is one of the smaller items")
        XCTAssertEqual(result.root.files.map(\.name), ["top.bin"])
        let big = try XCTUnwrap(result.root.folder(at: root + "/big"))
        XCTAssertEqual(big.size, big.children.reduce(0) { $0 + $1.size } + big.files.reduce(0) { $0 + $1.size } + big.otherBytes, "a folder is what is under it")
        XCTAssertEqual(result.root.fileCount, 5)

        // A Move to Trash: the size off every folder above, no new scan.
        let before = result.root.size
        let inner = try XCTUnwrap(result.root.folder(at: root + "/big/inner"))
        XCTAssertTrue(result.root.remove(inner.path, size: inner.size))
        XCTAssertEqual(result.root.size, before - inner.size)
        XCTAssertNil(result.root.folder(at: root + "/big/inner"))
        XCTAssertFalse(result.root.remove(root + "/nowhere", size: 1), "what the scan doesn't know")
    }

    func testAScanPassesOverTheSandboxesAndLinks() throws {
        try file("Library/Containers/com.acme.app/Data/blob.bin", bytes: 4 * 1_048_576)
        try file("Library/Group Containers/group.acme/blob.bin", bytes: 4 * 1_048_576)
        try file("work/w.bin", bytes: 2 * 1_048_576)
        try FileManager.default.createSymbolicLink(atPath: folder.appendingPathComponent("link").path, withDestinationPath: folder.appendingPathComponent("work").path)
        let home = folder.standardizedFileURL.path
        let result = try XCTUnwrap(DiskScanner.scan(root: home, home: home))
        XCTAssertNil(result.root.folder(at: home + "/Library/Containers"), "the apps' sandboxes, not named: passed over")
        XCTAssertNil(result.root.folder(at: home + "/link"), "a link is never followed")
        XCTAssertEqual(result.root.children.map(\.name), ["work"])
        // Named: read.
        let named = try XCTUnwrap(DiskScanner.scan(root: home + "/Library/Containers", home: home))
        XCTAssertEqual(named.root.children.map(\.name), ["com.acme.app"])
        XCTAssertEqual(DiskScanner.skipped(home: "/Users/a", root: "/Users/a"), Set(DiskScanner.protectedFolders.map { "/Users/a/" + $0 }))
        XCTAssertFalse(DiskScanner.skipped(home: "/Users/a", root: "/Users/a/Library/Containers").contains("/Users/a/Library/Containers"), "started inside: read")
    }

    func testAScanStopsAtItsBoundsAndSaysSo() throws {
        for index in 0..<20 { try file("deep/\(index)/x/y/z.bin", bytes: 1_048_576) }
        let root = folder.standardizedFileURL.path
        let shallow = try XCTUnwrap(DiskScanner.scan(root: root, home: root, limits: DiskScanner.Limits(seconds: 60, entries: 1_000_000, depth: 2)))
        XCTAssertTrue(shallow.partial, "past its depth: at least this much")
        XCTAssertTrue(shallow.root.unread)
        let few = try XCTUnwrap(DiskScanner.scan(root: root, home: root, limits: DiskScanner.Limits(seconds: 60, entries: 5, depth: 48)))
        XCTAssertTrue(few.partial)
        XCTAssertLessThanOrEqual(few.root.size, shallow.root.size + 20 * 1_048_576)
        XCTAssertNil(DiskScanner.scan(root: root, home: root, isCancelled: { true }), "cancelled: nothing")
    }

    func testChangesNameTheFolderThatGrewWhereItGrew() throws {
        try file("Library/Docker/vm.img", bytes: 3 * 1_048_576)
        try file("Library/Other/x.bin", bytes: 1_048_576)
        try file("Fresh/new/n.bin", bytes: 2 * 1_048_576)
        let root = folder.standardizedFileURL.path
        let result = try XCTUnwrap(DiskScanner.scan(root: root, home: root))
        let library = try XCTUnwrap(result.root.folder(at: root + "/Library"))
        let docker = try XCTUnwrap(result.root.folder(at: root + "/Library/Docker"))
        let mb = Int64(1_048_576)
        // Earlier: Docker 400 MB smaller, nothing of Fresh.
        let baseline = DiskSnapshot(
            date: Date().addingTimeInterval(-2 * 86_400),
            sizes: ["": result.root.size - 400 * mb, "Library": library.size - 400 * mb, "Library/Docker": docker.size - 400 * mb, "Library/Other": library.size - docker.size])
        let changes = DiskHistory.changes(root: result.root, since: baseline)
        XCTAssertEqual(changes.map(\.path), ["Library/Docker"], "where it grew, not Library; Fresh's few MB are noise")
        XCTAssertEqual(changes.first?.delta, 400 * mb)

        let old = DiskSnapshot(date: Date().addingTimeInterval(-3 * 86_400), sizes: [:])
        let recent = DiskSnapshot(date: Date().addingTimeInterval(-60), sizes: [:])
        XCTAssertEqual(DiskHistory.baseline(in: [old, recent])?.date, old.date, "a day old or more when there is one")
        XCTAssertEqual(DiskHistory.baseline(in: [recent])?.date, recent.date)

        let directory = folder.appendingPathComponent("scans", isDirectory: true)
        DiskHistory.save([old, recent], for: root, in: directory)
        let loaded = DiskHistory.load(for: root, in: directory)
        XCTAssertEqual(loaded.count, 2)
        XCTAssertEqual(loaded.first?.date.timeIntervalSince1970 ?? 0, old.date.timeIntervalSince1970, accuracy: 1)
        let text = try String(contentsOf: DiskHistory.file(for: root, in: directory), encoding: .utf8)
        XCTAssertFalse(text.contains(root), "relative paths and sizes only")
    }

    // MARK: The guard and the words

    func testTheLowDiskLevel() {
        let gb: Int64 = 1_000_000_000
        XCTAssertEqual(DiskLevel.of(free: 20 * gb, thresholdGB: 10), .ok)
        XCTAssertEqual(DiskLevel.of(free: 8 * gb, thresholdGB: 10), .low)
        XCTAssertEqual(DiskLevel.of(free: 4 * gb, thresholdGB: 10), .critical, "under half of it")
        let space = DiskSpace(free: 8 * gb, total: 500 * gb)
        XCTAssertEqual(space.used, 0.984, accuracy: 0.001)
        let row = DiskCacheRow(entry: DiskCacheEntry(id: "npm", name: "npm cache", paths: [], clean: .command("npm cache clean --force")), bytes: 3 * gb, state: .measured)
        let words = DiskPageView.lowSentence(free: space, level: .low, thresholdGB: 10, suggestions: [row])
        XCTAssertTrue(words.hasPrefix("Low disk: \(DiskBytes.text(8 * gb)) available"), words)
        XCTAssertTrue(words.contains("npm cache \(DiskBytes.text(3 * gb))") && words.contains("each asked first"), words)
        XCTAssertEqual(DiskBytes.tilde("/Users/a/x", home: "/Users/a"), "~/x")
        XCTAssertEqual(DiskBytes.delta(-2_000_000_000).first, "−")
    }

    func testTheQuestionsSayExactlyWhatRunsOrGoes() {
        let home = AppEnvironment.diskHome.path
        let entry = DiskCacheEntry(id: "go-mod", name: "Go module cache", paths: [], clean: .command("go clean -modcache"), note: "modules download again on the next build")
        let run = TerminalWindowController.diskTypeDetail(entry, "go clean -modcache", dryRun: false, frees: DiskBytes.text(2_000_000_000))
        XCTAssertTrue(run.contains("not run — press Return there to run it:\n\ngo clean -modcache\n"), run)
        XCTAssertTrue(run.contains(DiskBytes.text(2_000_000_000)) && run.contains("modules download again"), run)
        let trash = TerminalWindowController.diskTrashDetail([home + "/a", home + "/b"], total: 1_500_000)
        XCTAssertTrue(trash.hasPrefix("~/a\n~/b\n"), trash)
        XCTAssertTrue(trash.contains("Together they hold \(DiskBytes.text(1_500_000))") && trash.contains("Nothing is deleted here") && trash.contains("once it is emptied"), trash)
        XCTAssertTrue(TerminalWindowController.diskTrashDetail([home + "/a"], total: nil).contains("wasn't all read"))
        let usage = DockerDiskUsage(
            LayersSize: 5_000, Images: nil, Containers: [.init(Id: "c", SizeRw: 300)], Volumes: nil, BuildCache: [.init(ID: "b", Size: 700, InUse: false, Shared: false)])
        XCTAssertEqual(
            TerminalWindowController.diskDockerSizes(usage), ["docker-images": 5_000, "docker-build": 700, "docker-containers": 300, "docker-volumes": 0])
        XCTAssertNil(TerminalWindowController.diskDockerSizes(nil), "the engine hasn't answered")
    }

    // MARK: The section

    func testFourIsDiskAndItsKeysSayWhatTheyDo() {
        XCTAssertEqual(ActivityKey.of("4"), .disk)
        XCTAssertTrue(ActivityKey.isWellFormed)
        XCTAssertTrue(DiskKey.isWellFormed)
        let page = ActivityPageModel(monitor: ActivityMonitor(sampler: ActivitySampler(kernel: FakeActivityKernel(uid: 501))))
        var opened = 0
        page.actions.showDisk = { opened += 1 }
        XCTAssertTrue(page.press("4"))
        XCTAssertEqual(opened, 1, "4 is a link to the Disk page now (D-1)")
        XCTAssertEqual(page.section, .processes, "Activity keeps its sections")
        XCTAssertFalse(ActivityPageModel.commandSections.contains { $0.name == "disk" }, ":disk is the Disk page's")
        let disk = DiskPageModel()
        XCTAssertFalse(disk.isShown && disk.visible, "the page isn't shown: Disk reads nothing")
        XCTAssertTrue(disk.press("2"))
        XCTAssertEqual(disk.section, .tools)
        XCTAssertTrue(disk.press("k") == false, "k was Activity's: Disk's destructive key is ⌫")
        XCTAssertTrue(disk.press("\u{7F}"))
        XCTAssertEqual(disk.keySaid, DiskPageModel.nothingSelected)
        XCTAssertTrue(disk.press("1"))
        XCTAssertEqual(disk.section, .checkouts)
        XCTAssertTrue(DiskPageModel.commandSections.contains { $0.name == "checkouts" }, ":checkouts names it")
    }

    func testBigFilesThroughTheModelFollowsAMoveToTrash() async throws {
        try file("scan/heavy/blob.bin", bytes: 3 * 1_048_576)
        try file("scan/light/blob.bin", bytes: 2 * 1_048_576)
        let root = folder.appendingPathComponent("scan").standardizedFileURL.path
        let disk = DiskPageModel()
        disk.section = .folders
        var asked: [(String, [String], Int64?)] = []
        disk.actions.chooseFolder = { then in then(root) }
        // The question answered yes, nothing really moved: the test's own stand-in.
        disk.actions.trash = { request, done in
            asked.append((request.title, request.items.map(\.path), request.total))
            done(request.items.map(\.path))
        }
        disk.chooseFolder()
        let scanned = await eventually { disk.scanned != nil }
        XCTAssertTrue(scanned)
        XCTAssertEqual(disk.rows(filter: "").map(\.id), ["item:\(root)/heavy", "item:\(root)/light"], "largest first")
        XCTAssertEqual(disk.rows(filter: "lig").map(\.id), ["item:\(root)/light"])
        disk.selection = ["item:\(root)/heavy"]
        XCTAssertEqual(disk.verbs(for: disk.selection).map(\.title), ["Open", "Reveal in Finder", "Show in Files", "Copy Path", "Move to Trash…"])
        guard case .success = disk.press(.trash) else { return XCTFail("k: Move to Trash, asked") }
        XCTAssertEqual(asked.first?.0, "Move “heavy” to the Trash?")
        XCTAssertEqual(asked.first?.1, ["\(root)/heavy"])
        XCTAssertEqual(disk.rows(filter: "").map(\.id), ["item:\(root)/light"], "the scan follows without scanning again")
        disk.selection = ["item:\(root)/light"]
        guard case .success = disk.press(.open) else { return XCTFail("↩ opens the folder") }
        XCTAssertEqual(disk.folder, "\(root)/light")
        guard case .success = disk.press(.up) else { return XCTFail("Esc goes up") }
        XCTAssertEqual(disk.folder, root)
        XCTAssertTrue(
            DiskHistory.load(for: root, in: AppEnvironment.diskScansDirectory).isEmpty,
            "a folder outside every known checkout: compared in memory, its names never written (D-14)")
    }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }
}
