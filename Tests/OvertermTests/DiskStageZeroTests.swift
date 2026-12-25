import Combine
import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermDisk
@testable import OvertermShell

/// Stage 0 of docs/design/disk/analysis.md (10.1): one check per finding
/// of 2.4, each written to fail on the merged section. Folders of the
/// test's own only — `AppEnvironment.diskHome` is the test run's, never
/// the person's home —, and the only Trash anything reaches is the run's
/// own (`AppEnvironment.diskTrashDirectory`, `DiskGate`).
@MainActor
final class DiskStageZeroTests: XCTestCase {
    private var folder: URL!
    private var home: String { AppEnvironment.diskHome.standardizedFileURL.path }

    override func setUp() async throws {
        folder = AppEnvironment.diskHome.appendingPathComponent("stage0-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
        AppEnvironment.defaults.removeObject(forKey: DiskPageModel.sectionKey)
    }

    @discardableResult
    private func file(_ relative: String, bytes: Int = 4_096, in base: URL? = nil) throws -> URL {
        let url = (base ?? folder).appendingPathComponent(relative)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(count: bytes).write(to: url)
        return url
    }

    private func path(_ relative: String) -> String { folder.standardizedFileURL.appendingPathComponent(relative).path }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    // MARK: The never-list (2.4, 1)

    func testTheNeverListRefusesEachEntryAndSaysWhy() {
        let home = "/Users/a"
        let checkout = "/Users/a/code/src/shop"
        let context = DiskReclaimContext(home: home, checkouts: [checkout], source: .folders(root: "/Users/a", rootDevice: 1, partial: false))
        let plain = DiskPathFacts(identity: DiskIdentity(device: 1, inode: 9), isDirectory: true, parentDevice: 1)
        func refused(_ path: String, _ facts: DiskPathFacts = plain, _ context: DiskReclaimContext = context, unread: Bool = false) -> String? {
            DiskReclaimCheck.refusal(DiskReclaimItem(path: path, unreadWhole: unread), facts: facts, context: context)
        }
        XCTAssertEqual(refused("/"), "The disk's root is never moved to the Trash.")
        XCTAssertEqual(refused(home), "Your home folder is never moved to the Trash.")
        XCTAssertTrue(refused("/Volumes/Backup")?.contains("is a volume") == true)
        XCTAssertTrue(refused("/Users/a/Documents")?.contains("one of your home folder's own") == true, "a home's own folder: opened, never taken whole")
        XCTAssertTrue(refused(checkout)?.contains("Remove Worktree…") == true, "a checkout's own folder points to Remove Worktree…")
        XCTAssertTrue(refused("/Users/a/code/src")?.contains("holds the checkout “shop”") == true, "an ancestor of a checkout")
        XCTAssertTrue(refused("/Users/a/work/x/.git")?.contains("history") == true)
        var repository = plain
        repository.hasGit = true
        XCTAssertTrue(refused("/Users/a/work/old-repo", repository)?.contains("is a git repository") == true, "a .git at its top refuses the folder")
        for name in [".ssh", ".kube", ".aws", ".claude", ".codex", ".terraform", ".env.local", "prod.tfstate", "app.sqlite3", "login.keychain-db"] {
            XCTAssertTrue(refused("/Users/a/work/\(name)")?.contains("keeps state") == true, name)
        }
        XCTAssertTrue(refused("/Users/a/Library/Caches")?.contains("Library folder's own") == true)
        var link = plain
        link.isSymlink = true
        XCTAssertTrue(refused("/Users/a/work/link", link)?.contains("is a link") == true)
        var mounted = plain
        mounted.identity = DiskIdentity(device: 7, inode: 2)
        XCTAssertTrue(refused("/Users/a/work/disk", mounted)?.contains("another volume") == true, "a mount point")
        var package = plain
        package.isPackage = true
        XCTAssertTrue(refused("/Users/a/work/Photos Library.photoslibrary", package) != nil)
        XCTAssertTrue(refused("/Users/a/work/App.app", package)?.contains("package") == true)
        let partial = DiskReclaimContext(home: home, checkouts: [], source: .folders(root: "/Users/a", rootDevice: 1, partial: true))
        XCTAssertTrue(refused("/Users/a/work/big", plain, partial)?.contains("stopped at its bound") == true, "a partial scan's row")
        XCTAssertTrue(refused("/Users/a/work/big", plain, unread: true)?.contains("Not all of") == true, "a row not read whole")
        XCTAssertTrue(
            refused("/Users/a/code/src/shop/node_modules")?.contains("isn't classed") == true, "a checkout's inside: only a folder its class lets go (stage 3)")
        XCTAssertTrue(refused("/elsewhere/x")?.contains("Only what the scan listed") == true)
        XCTAssertTrue(refused("/Users/a/work/gone", DiskPathFacts(identity: nil))?.contains("isn't there") == true)
        XCTAssertNil(refused("/Users/a/work/big"), "a Not recognised folder outside every checkout: asked")
        let catalog = DiskReclaimContext(home: home, checkouts: [checkout], source: .catalog)
        XCTAssertNil(refused("/Users/a/Library/Developer/Xcode/DerivedData/Shop-abc", plain, catalog), "the catalogue's Trash rows")
        XCTAssertNotNil(refused("/Users/a/.ssh", plain, catalog), "the never-list holds for the catalogue too")

        let item = DiskReclaimItem(path: "/Users/a/work/big")
        XCTAssertEqual(DiskReclaimCheck.typedName(for: item, size: 2_000_000_000, context: context), "big", "1 GB or more: its name typed")
        XCTAssertNil(DiskReclaimCheck.typedName(for: item, size: 999_000_000, context: context))
        XCTAssertEqual(DiskReclaimCheck.typedName(for: item, size: nil, context: context), "big", "a size not known asks as a large one")
        XCTAssertNil(DiskReclaimCheck.typedName(for: item, size: 5_000_000_000, context: catalog), "a recognised cache isn't typed")
    }

    func testMoveToTrashRefusesARepositoryThroughTheModel() async throws {
        try file("work/repo/.git/HEAD")
        try file("work/repo/blob.bin", bytes: 2 * 1_048_576)
        try file("work/plain/blob.bin", bytes: 2 * 1_048_576)
        let disk = DiskPageModel()
        disk.section = .folders
        var asked: [DiskTrashRequest] = []
        disk.actions.trash = { request, _ in asked.append(request) }
        disk.scanFolder(path("work"))
        let scanned = await eventually { disk.scanned != nil }
        XCTAssertTrue(scanned)
        disk.selection = ["item:" + path("work/repo")]
        let verb = disk.verbs(for: disk.selection).first { $0.title == "Move to Trash…" }
        XCTAssertTrue(verb?.unavailable?.contains("is a git repository") == true, "greyed, with why: \(verb?.unavailable ?? "nil")")
        guard case .failure(let refusal) = disk.press(.trash) else { return XCTFail("k on a repository is refused") }
        XCTAssertTrue(refusal.why?.contains("git repository") == true)
        XCTAssertTrue(asked.isEmpty, "never asked")
        disk.selection = ["item:" + path("work/plain")]
        guard case .success = disk.press(.trash) else { return XCTFail("a plain folder is asked") }
        XCTAssertEqual(asked.first?.what, DiskReclaimCheck.notRecognised)
        XCTAssertNotNil(asked.first?.items.first?.identity, "its identity, from the scan, goes to the button")
    }

    // MARK: Identity and the gate (2.4, 1)

    func testAFolderReplacedSinceTheScanIsSkipped() throws {
        try file("work/target/blob.bin")
        let target = path("work/target")
        let listed = try XCTUnwrap(DiskIdentity.read(target))
        try FileManager.default.removeItem(atPath: target)
        try file("work/target/other.bin")
        let context = DiskReclaimContext(home: home, checkouts: [], source: .folders(root: path("work"), rootDevice: listed.device, partial: false))
        let outcome = DiskReclaim.run([DiskReclaimItem(path: target, identity: listed)], context: context, live: [target: .quiet])
        XCTAssertEqual(outcome.moved, [])
        XCTAssertTrue(outcome.skipped.first?.why.contains("changed since it was listed") == true, "\(outcome.skipped)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: target), "the new folder stays")

        // The same folder: it goes — to the run's own Trash.
        let now = try XCTUnwrap(DiskIdentity.read(target))
        let moved = DiskReclaim.run([DiskReclaimItem(path: target, identity: now)], context: context, live: [target: .quiet])
        XCTAssertEqual(moved.moved, [target])
        XCTAssertFalse(FileManager.default.fileExists(atPath: target))
        let trashed = try FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)
        XCTAssertTrue(trashed.contains { $0.hasPrefix("target") }, "\(trashed)")
    }

    func testTheGateRefusesAPathOutsideTheRunEvenWithAPermissiveGate() throws {
        let outside = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-disk-outside-\(UUID().uuidString)/thing", isDirectory: true)
        try FileManager.default.createDirectory(at: outside, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: outside.deletingLastPathComponent()) }
        XCTAssertTrue(AppEnvironment.guardsDisk, "a unit test is guarded")
        let root = outside.deletingLastPathComponent().path
        let context = DiskReclaimContext(home: home, checkouts: [], source: .folders(root: root, rootDevice: nil, partial: false))
        let permissive = DiskGate(guards: false, roots: ["/"])
        let outcome = DiskReclaim.run([DiskReclaimItem(path: outside.path)], context: context, gate: permissive, live: [outside.path: .quiet])
        XCTAssertEqual(outcome.moved, [])
        XCTAssertEqual(outcome.skipped.first?.why, "A test run moves only what is in its own folders.")
        XCTAssertTrue(FileManager.default.fileExists(atPath: outside.path))
        XCTAssertThrowsError(
            try DiskReclaim.moveToTrash(outside.path, identity: XCTUnwrap(DiskIdentity.read(outside.path)), parent: XCTUnwrap(DiskHeldFolder.resolvedParent(of: outside.path))),
            "the one call that moves anything asks the standard gate again")
        XCTAssertNotNil(DiskGate.standard.refusal(NSHomeDirectory() + "/Desktop/x"))
        try file("work/x/y")
        XCTAssertNil(DiskGate.standard.refusal(path("work/x")))
    }

    // MARK: Downloads and the home (2.4, 2)

    func testOpeningCachesListsNothingInDownloads() throws {
        try file("Downloads/old.dmg", in: folder)
        try file(".npm/_cacache/x", in: folder)
        let recorder = RecordingFileManager()
        let entries = DiskCaches.catalog(home: folder, docker: false, fileManager: recorder)
        XCTAssertFalse(recorder.touched.contains { $0.contains("/Downloads") }, "nothing so much as looks: \(recorder.touched)")
        let row = try XCTUnwrap(entries.first { $0.id == DiskCaches.downloadsID })
        guard case .look = row.clean else { return XCTFail("Downloads' row waits to be pressed: \(row.clean)") }
        XCTAssertTrue(row.paths.isEmpty)
        XCTAssertNil(DiskPageModel.measured(row).bytes, "and is not measured")

        let looked = DiskCaches.catalog(home: folder, docker: false, now: Date().addingTimeInterval(40 * 86_400), downloads: true, fileManager: recorder)
        XCTAssertTrue(recorder.touched.contains { $0.hasSuffix("/Downloads") }, "pressed: listed")
        XCTAssertEqual(looked.first { $0.id == DiskCaches.downloadsID }?.clean, .trash([path("Downloads/old.dmg")]))
    }

    func testAScanPassesOverTheProtectedFoldersAndNamesThem() throws {
        let scanHome = folder.appendingPathComponent("home", isDirectory: true)
        try file("Documents/report.bin", bytes: 2 * 1_048_576, in: scanHome)
        try file("Desktop/shot.bin", bytes: 2 * 1_048_576, in: scanHome)
        try file("Library/Mobile Documents/x.bin", bytes: 2 * 1_048_576, in: scanHome)
        try file("work/w.bin", bytes: 2 * 1_048_576, in: scanHome)
        let root = scanHome.standardizedFileURL.path
        let result = try XCTUnwrap(DiskScanner.scan(root: root, home: root))
        XCTAssertNotNil(result.root.folder(at: root + "/work"), "the rest read")
        XCTAssertNil(result.root.folder(at: root + "/Documents"), "Documents passed over")
        XCTAssertNil(result.root.folder(at: root + "/Library/Mobile Documents"), "iCloud Drive passed over")
        XCTAssertEqual(Set(DiskScanner.spoken(result.passedOver, home: root)), ["Desktop", "Documents", "iCloud Drive"])
        let inside = try XCTUnwrap(DiskScanner.scan(root: root + "/Documents", home: root))
        XCTAssertEqual(inside.root.files.map(\.name), ["report.bin"], "started inside one: read")
        XCTAssertTrue(inside.passedOver.isEmpty)
    }

    func testBigFilesFollowsTheTabsCheckoutAndScansNothingUnasked() async throws {
        let checkout = path("shop")
        try file("shop/.git/HEAD")
        let disk = DiskPageModel()
        disk.actions.selectedCheckout = { checkout }
        disk.section = .folders
        disk.visible = true
        XCTAssertEqual(disk.root, checkout, "the selected tab's checkout, never the home (D-3)")
        XCTAssertNil(disk.scanning, "nothing scanned unasked")
        XCTAssertNil(disk.scanned)
        let none = DiskPageModel()
        none.section = .folders
        none.visible = true
        XCTAssertNil(none.root, "no checkout: no folder")
        XCTAssertTrue(none.emptySentence.contains("isn't in a checkout"), none.emptySentence)
        disk.visible = false
        none.visible = false
    }

    // MARK: The walk (2.4, 2, 3, 7)

    func testEveryWalkRunsOnAGCDQueueWithMaterialisingOff() async throws {
        try file(".npm/_cacache/x", in: AppEnvironment.diskHome)
        try file("work/w.bin", bytes: 2 * 1_048_576)
        let seen = Seen()
        let disk = DiskPageModel()
        disk.walkStarted = { onQueue in seen.add(onQueue) }
        disk.measure()
        disk.section = .folders
        disk.scanFolder(path("work"))
        let done = await eventually { seen.values.count >= 2 && disk.scanned != nil }
        XCTAssertTrue(done)
        XCTAssertTrue(seen.values.allSatisfy { $0 }, "on Disk's GCD queues: \(seen.values)")
        let policy = DiskWalkThread.withoutMaterialising { DiskWalkThread.isOff }
        XCTAssertTrue(policy, "a walking thread downloads nothing from iCloud")
        XCTAssertFalse(DiskWalkThread.isOff, "and the thread's own policy is put back")
    }

    func testAnotherVolumeIsARowNotDescended() throws {
        try file("work/mounted/inside.bin", bytes: 3 * 1_048_576)
        try file("work/local/here.bin", bytes: 2 * 1_048_576)
        let root = path("work")
        let mounted = root + "/mounted"
        let result = try XCTUnwrap(
            DiskScanner.scan(
                root: root, home: home,
                identify: { path in
                    guard var identity = DiskIdentity.read(path) else { return nil }
                    if path == mounted { identity.device += 1 }
                    return identity
                }))
        let node = try XCTUnwrap(result.root.folder(at: mounted))
        XCTAssertTrue(node.otherVolume)
        XCTAssertEqual(node.size, 0, "not descended")
        XCTAssertNil(node.folder(at: mounted + "/x"))
        XCTAssertLessThan(result.root.size, 3 * 1_048_576, "its files aren't added to this volume's")
    }

    func testAnUnreadableFolderIsCountedAndMakesTheSizeAtLeast() throws {
        try file("work/open/a.bin", bytes: 2 * 1_048_576)
        let closed = try file("work/open/closed/b.bin").deletingLastPathComponent()
        try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: closed.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: closed.path) }
        let result = try XCTUnwrap(DiskScanner.scan(root: path("work"), home: home))
        let open = try XCTUnwrap(result.root.folder(at: path("work/open")))
        XCTAssertEqual(open.unreadableBelow, 1)
        let row = DiskItemRow(id: "x", name: "open", path: open.path, kind: .folder, size: open.size, share: 1, delta: nil, notReadable: open.unreadableBelow)
        XCTAssertTrue(row.sizeText.hasPrefix("≥ ") && row.sizeText.hasSuffix("(1 folder not readable)"), row.sizeText)
        let size = try XCTUnwrap(DiskSizer.measure([path("work")], deadline: .distantFuture))
        XCTAssertEqual(size.unreadable, 1, "the size walk counts it too, never swallows it")
    }

    // MARK: What is shown (2.4, 6)

    func testTheChangeColumnIsBlankBelowTheSnapshotAndAPartialScanComparesNothing() async throws {
        let baseline = DiskSnapshot(date: Date().addingTimeInterval(-2 * 86_400), sizes: ["a": 10, "a/b/c/d/e": 50])
        XCTAssertEqual(DiskPageModel.change(of: 30, at: "a", since: baseline), 20)
        XCTAssertEqual(DiskPageModel.change(of: 80, at: "a/b/c/d/e", since: baseline), 30)
        XCTAssertNil(DiskPageModel.change(of: 80, at: "a/b/c/d/e/f", since: baseline), "deeper than the snapshot: not known, not growth")
        XCTAssertNil(DiskPageModel.change(of: 80, at: "new", since: baseline), "absent from it")

        for index in 0..<20 { try file("tree/\(index)/x.bin", bytes: 1_048_576) }
        let disk = DiskPageModel()
        disk.section = .folders
        disk.scanFolder(path("tree"))
        _ = await eventually { disk.scanned != nil && disk.scanning == nil }
        XCTAssertFalse(disk.scanned?.partial ?? true)
        disk.scanLimits = DiskScanner.Limits(seconds: 60, entries: 5, depth: 48)
        disk.scan()
        _ = await eventually { disk.scanning == nil && disk.scanned?.partial == true }
        XCTAssertEqual(disk.scanned?.partial, true)
        XCTAssertNil(disk.changes, "a partial scan is never compared: what it didn't reach would read as shrinking")
        XCTAssertNil(disk.baseline)
    }

    func testHidingMidMeasureThenReturningMeasuresAgain() async throws {
        try file(".npm/_cacache/hide", bytes: 64 * 1_024, in: AppEnvironment.diskHome)
        let disk = DiskPageModel()
        disk.section = .tools
        disk.visible = true
        disk.visible = false
        XCTAssertNil(disk.measuredAt, "set when a measurement finishes, not when it starts")
        // Waited on the model's own signal — `measuredAt`, set when the last
        // row is in — never on a time: under load a timed wait failed here.
        let finished = expectation(description: "measured")
        let watch = disk.$measuredAt.dropFirst().compactMap { $0 }.first().sink { _ in finished.fulfill() }
        disk.visible = true
        await fulfillment(of: [finished], timeout: 120)
        watch.cancel()
        XCTAssertNotNil(disk.measuredAt)
        XCTAssertFalse(disk.caches.isEmpty)
        XCTAssertTrue(disk.caches.allSatisfy { $0.state != .measuring }, "\(disk.caches.map { "\($0.id) \($0.state)" })")
        disk.visible = false
    }

    // MARK: Commands (2.4, 4)

    func testCommandsAreTypedDryRunFirstAndCouldGoIsHonest() {
        let byID = Dictionary(uniqueKeysWithValues: DiskCaches.commands.map { ($0.id, $0) })
        XCTAssertEqual(byID["brew"]?.dryRun, "brew cleanup -n -s")
        XCTAssertEqual(byID["go-build"]?.dryRun, "go clean -n -cache")
        XCTAssertEqual(byID["go-mod"]?.dryRun, "go clean -n -modcache")
        XCTAssertNil(byID["pnpm"], "pnpm's rows come from its store's layouts (DiskPnpmStoreTests)")
        XCTAssertFalse(DiskCaches.pnpmEntries(store: "/nowhere/store").first?.removesWhole ?? true, "pnpm store prune keeps what projects reference")
        XCTAssertFalse(byID["brew"]?.whole ?? true)
        XCTAssertTrue(byID["brew"]?.note.contains("old installed versions") == true, "the question says what brew cleanup also removes")
        for id in ["go-build", "go-mod", "uv", "npm"] { XCTAssertTrue(byID[id]?.whole ?? false, id) }

        let gb: Int64 = 1_000_000_000
        let pnpm = DiskCacheRow(
            entry: DiskCacheEntry(id: "pnpm", name: "pnpm store", paths: [], clean: .command("pnpm store prune"), removesWhole: false), bytes: 3 * gb, state: .measured)
        let go = DiskCacheRow(
            entry: DiskCacheEntry(id: "go-build", name: "Go build cache", paths: [], clean: .command("go clean -cache"), dryRun: "go clean -n -cache"), bytes: gb, state: .measured)
        XCTAssertEqual(pnpm.reclaimableText, "up to " + DiskBytes.text(3 * gb))
        XCTAssertEqual(go.reclaimableText, DiskBytes.text(gb))

        let disk = DiskPageModel()
        var typed: [(String, Bool)] = []
        disk.actions.type = { _, command, dryRun, _, done in
            typed.append((command, dryRun))
            done()
        }
        disk.setCachesForTesting([pnpm, go])
        XCTAssertEqual(disk.reclaimableText, "up to " + DiskBytes.text(4 * gb) + " could go")
        disk.clean("go-build")
        disk.clean("go-build")
        XCTAssertEqual(typed.map(\.0), ["go clean -n -cache", "go clean -cache"], "the dry run first, then the command itself")
        XCTAssertEqual(typed.map(\.1), [true, false])
        let words = TerminalWindowController.diskTypeDetail(go.entry, "go clean -cache", dryRun: false, frees: pnpm.reclaimableText)
        XCTAssertTrue(words.contains("not run — press Return") && words.contains("frees up to"), words)
    }

    func testMiseLeavesOutWhatAKnownCheckoutPins() throws {
        for version in ["18.0.0", "20.1.0", "20.3.0", "22.0.0"] { try file(".local/share/mise/installs/node/\(version)/bin/node") }
        for version in ["3.11.2", "3.12.1"] { try file(".local/share/mise/installs/python/\(version)/bin/python") }
        for version in ["1.21.0", "1.22.0"] { try file(".local/share/mise/installs/go/\(version)/bin/go") }
        try Data("node 20 # the web app\n".utf8).write(to: file("shop/.tool-versions"))
        try Data("[env]\nX = \"1\"\n[tools]\npython = [\"3.11\"]\ngo = { version = \"lts\" }\n".utf8).write(to: file("api/mise.toml"))
        let pins = MisePins.read(checkouts: [path("shop"), path("api")])
        let old = DiskCaches.miseOldVersions(root: path(".local/share/mise/installs"), pinned: pins)
        XCTAssertEqual(old.map { "\($0.tool)@\($0.version)" }, ["node@18.0.0"], "node 20.x pinned, python 3.11 pinned, go's pin unreadable: all kept")
        XCTAssertEqual(DiskCaches.miseUninstall(old, dryRun: true), "mise uninstall --dry-run node@18.0.0")
    }

    // MARK: The free line and the history (2.4, 5, 8)

    func testTheFreeLineSaysAvailableAndPurgeable() {
        let gb: Int64 = 1_000_000_000
        XCTAssertEqual(
            DiskSpace(free: 43 * gb, total: 994 * gb, plain: 40 * gb).said, "\(DiskBytes.text(43 * gb)) available of \(DiskBytes.text(994 * gb)), about \(DiskBytes.text(3 * gb)) of it purgeable")
        XCTAssertEqual(
            DiskSpace(free: 40 * gb + 500_000_000, total: 994 * gb, plain: 40 * gb).said, "\(DiskBytes.text(40 * gb + 500_000_000)) available of \(DiskBytes.text(994 * gb))",
            "under 1 GB: noise, not said")
    }

    func testTheHistoryIsWrittenOnlyForAFolderInsideAKnownCheckout() async throws {
        try file("loose/a/x.bin", bytes: 2 * 1_048_576)
        try file("repo/.git/HEAD")
        try file("repo/b/y.bin", bytes: 2 * 1_048_576)
        let directory = AppEnvironment.diskScansDirectory
        let disk = DiskPageModel()
        disk.actions.checkouts = { [self] in [path("repo")] }
        disk.section = .folders
        disk.scanFolder(path("loose"))
        _ = await eventually { disk.scanned != nil && disk.scanning == nil }
        XCTAssertTrue(DiskHistory.load(for: path("loose"), in: directory).isEmpty, "outside every checkout: no names on disk (D-14)")
        disk.scan()
        _ = await eventually { disk.scanning == nil && disk.baseline != nil }
        XCTAssertNotNil(disk.baseline, "compared in memory, for the session")
        disk.scanFolder(path("repo"))
        _ = await eventually { disk.scanned?.root.path == path("repo") && disk.scanning == nil }
        XCTAssertEqual(DiskHistory.load(for: path("repo"), in: directory).count, 1, "inside a known checkout: kept")
    }
}

/// A file manager that says which folders were looked at.
private final class RecordingFileManager: FileManager, @unchecked Sendable {
    private let lock = NSLock()
    private var paths: [String] = []
    var touched: [String] { lock.withLock { paths } }

    private func note(_ path: String) { lock.withLock { paths.append(path) } }

    override func fileExists(atPath path: String) -> Bool {
        note(path)
        return super.fileExists(atPath: path)
    }

    override func contentsOfDirectory(atPath path: String) throws -> [String] {
        note(path)
        return try super.contentsOfDirectory(atPath: path)
    }

    override func contentsOfDirectory(at url: URL, includingPropertiesForKeys keys: [URLResourceKey]?, options mask: FileManager.DirectoryEnumerationOptions = []) throws -> [URL] {
        note(url.path)
        return try super.contentsOfDirectory(at: url, includingPropertiesForKeys: keys, options: mask)
    }

    override func attributesOfItem(atPath path: String) throws -> [FileAttributeKey: Any] {
        note(path)
        return try super.attributesOfItem(atPath: path)
    }
}

private final class Seen: @unchecked Sendable {
    private let lock = NSLock()
    private var seen: [Bool] = []
    var values: [Bool] { lock.withLock { seen } }
    func add(_ value: Bool) { lock.withLock { seen.append(value) } }
}
