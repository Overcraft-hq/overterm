import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDisk
@testable import OvertermShell

/// Stage 3 of docs/design/disk/analysis.md (6.4, 6.6, 6.8, row 3 of 11):
/// Move to Trash by rule — the policy table (class × where → offered or
/// refused, with the reason), the class read again at the press against
/// git, a repository inside the checkout, what runs in it, the typed
/// names, Frees over the union, and `x`'s review. Folders of the test's own
/// under `AppEnvironment.diskHome`; the only Trash reached is the run's
/// (`AppEnvironment.diskTrashDirectory`, `DiskGate`).
@MainActor
final class DiskStageThreeTests: XCTestCase {
    private var trees: [DiskTreeBuilder] = []

    override func tearDown() async throws {
        for tree in trees { tree.remove() }
        trees = []
        AppEnvironment.defaults.removeObject(forKey: DiskPageModel.sectionKey)
    }

    private func tree(_ name: String) throws -> DiskTreeBuilder {
        let tree = try DiskTreeBuilder(name)
        trees.append(tree)
        return tree
    }

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    private func git(_ arguments: [String], in tree: DiskTreeBuilder) throws {
        _ = try Git.runBlocking(Git.executable, ["-c", "user.email=t@t", "-c", "user.name=t"] + arguments, in: tree.base, success: [0], timeout: 20)
    }

    /// A checkout: package.json and src committed, node_modules and dist
    /// ignored.
    private func checkout(_ name: String) throws -> DiskTreeBuilder {
        let tree = try tree(name)
        try tree.file("package.json", bytes: 100)
        try "node_modules\ndist\n".write(toFile: tree.path(".gitignore"), atomically: true, encoding: .utf8)
        try tree.file("src/app.ts", bytes: 1_100_000)
        try tree.file("node_modules/pkg/index.js", bytes: 1_300_000)
        try tree.file("dist/app.js", bytes: 1_200_000)
        try tree.file("assets/blob.bin", bytes: 1_200_000)
        try git(["init", "-q", "-b", "main"], in: tree)
        try git(["add", "package.json", ".gitignore", "src"], in: tree)
        try git(["commit", "-q", "-m", "init"], in: tree)
        return tree
    }

    // MARK: The policy table (6.4 × 6.8)

    /// Each class in each place: offered (nil) or refused with its reason.
    func testThePolicyTableEachClassByWhereItIs() {
        let home = "/Users/a"
        let shop = "/Users/a/code/shop"
        let folders = DiskReclaimContext(home: home, checkouts: [shop], source: .folders(root: "/Users/a", rootDevice: 1, partial: false))
        let catalog = DiskReclaimContext(home: home, checkouts: [shop], source: .catalog)
        let folder = DiskPathFacts(identity: DiskIdentity(device: 1, inode: 9), isDirectory: true, parentDevice: 1)
        var file = folder
        file.isDirectory = false
        struct Case {
            var path: String
            var diskClass: DiskClass?
            var ruled = true
            var isFile = false
            var context: DiskReclaimContext? = nil
            /// nil: offered; else a part of the reason.
            var refused: String?
        }
        let inShop = shop + "/web"
        let table: [Case] = [
            // Inside a checkout: only Build output and Dependencies, by a rule.
            Case(path: inShop + "/node_modules", diskClass: .dependencies, refused: nil),
            Case(path: inShop + "/target", diskClass: .build, refused: nil),
            Case(path: inShop + "/target/debug", diskClass: .build, ruled: false, refused: "part of a folder a rule recognises"),
            Case(path: inShop + "/node_modules/pkg", diskClass: .dependencies, ruled: false, refused: "part of a folder a rule recognises"),
            Case(path: inShop + "/dist", diskClass: .source, refused: "Git tracks files"),
            Case(path: inShop + "/data", diskClass: .state, refused: "keeps state"),
            Case(path: inShop + "/.cache", diskClass: .cache, refused: "tool's cache"),
            Case(path: inShop + "/assets", diskClass: .notRecognised, refused: "No rule recognises"),
            Case(path: inShop + "/unclassed", diskClass: nil, refused: "isn't classed"),
            Case(path: inShop + "/node_modules", diskClass: .dependencies, isFile: true, refused: "is a file"),
            // The never-list first, whatever the class.
            Case(path: inShop + "/.env.local", diskClass: .build, refused: "keeps state"),
            Case(path: shop, diskClass: .build, refused: "Remove Worktree…"),
            // Outside every checkout: a Folders row is asked (D-8), any class.
            Case(path: "/Users/a/work/big", diskClass: .notRecognised, refused: nil),
            Case(path: "/Users/a/work/target", diskClass: .build, ruled: false, refused: nil),
            // The catalogue's Trash rows, and Overterm's own caches.
            Case(path: "/Users/a/Library/Developer/Xcode/DerivedData/Shop-abc", diskClass: nil, context: catalog, refused: nil),
        ]
        for row in table {
            let item = DiskReclaimItem(path: row.path, identity: folder.identity, diskClass: row.diskClass, ruled: row.ruled)
            let why = DiskReclaimCheck.refusal(item, facts: row.isFile ? file : folder, context: row.context ?? folders)
            if let part = row.refused {
                XCTAssertTrue(why?.contains(part) == true, "\(row.path) \(String(describing: row.diskClass)): \(why ?? "offered")")
            } else {
                XCTAssertNil(why, "\(row.path) \(String(describing: row.diskClass)) is offered")
            }
        }
    }

    func testWhatRunsMountsOrWritesRefusesAndNotReadRefusesToo() {
        let item = DiskReclaimItem(path: "/Users/a/code/shop/node_modules")
        XCTAssertNil(DiskReclaimCheck.liveRefusal(item, live: .quiet))
        XCTAssertTrue(DiskReclaimCheck.liveRefusal(item, live: nil)?.contains("couldn't be read in time") == true, "not read: refused")
        XCTAssertTrue(DiskReclaimCheck.liveRefusal(item, live: DiskLiveFacts(processes: nil))?.contains("couldn't be read") == true)
        let running = DiskReclaimCheck.liveRefusal(item, live: DiskLiveFacts(processes: ["node (pid 42)"]))
        XCTAssertTrue(running?.contains("1 process runs in it — node (pid 42)") == true, running ?? "")
        XCTAssertTrue(running?.contains("Show in Activity") == true)
        XCTAssertTrue(DiskReclaimCheck.liveRefusal(item, live: DiskLiveFacts(processes: [], mountedBy: ["web-1"]))?.contains("A container mounts") == true)
        XCTAssertTrue(
            DiskReclaimCheck.liveRefusal(item, live: DiskLiveFacts(processes: [], terraformWrite: "an apply of “prod”"))?.contains("terraform write") == true)
    }

    // MARK: The typed names (6.8)

    func testTypedNamesWhereSixEightAsks() {
        let home = "/Users/a"
        let shop = "/Users/a/code/shop"
        let api = "/Users/a/code/api"
        let context = DiskReclaimContext(home: home, checkouts: [shop, api], source: .folders(root: "/Users/a/code", rootDevice: 1, partial: false))
        let deps = DiskReclaimItem(path: shop + "/node_modules", diskClass: .dependencies, ruled: true, size: 10)
        let build = DiskReclaimItem(path: shop + "/dist", diskClass: .build, ruled: true, size: 10)
        let apiBuild = DiskReclaimItem(path: api + "/target", diskClass: .build, ruled: true, size: 10)
        XCTAssertNil(DiskReclaimCheck.typedName([build], context: context, tabsOpen: [shop]), "build output in a checkout with a tab: not typed")
        XCTAssertEqual(DiskReclaimCheck.typedName([deps], context: context, tabsOpen: [shop]), "shop", "Dependencies with a tab open: the checkout's name")
        XCTAssertNil(DiskReclaimCheck.typedName([deps], context: context), "no tab: not typed")
        XCTAssertEqual(DiskReclaimCheck.typedName([apiBuild], context: context, production: [api]), "api", "a production checkout: its name")
        XCTAssertEqual(DiskReclaimCheck.typedName([build, apiBuild], context: context, production: [api]), "2 folders", "several rows, one asking: N folders")
        let many = (0..<11).map { DiskReclaimItem(path: shop + "/pkg\($0)/node_modules", diskClass: .dependencies, ruled: true, size: 1) }
        XCTAssertEqual(DiskReclaimCheck.typedName(many, context: context), "11 folders", "more than ten")
        XCTAssertNil(DiskReclaimCheck.typedName(Array(many.prefix(10)), context: context), "ten: not typed")
        let big = DiskReclaimItem(path: "/Users/a/code/big", diskClass: .notRecognised, size: 2_000_000_000)
        XCTAssertEqual(DiskReclaimCheck.typedName([big], context: context), "big", "a Not recognised row from 1 GB (D-8)")
    }

    // MARK: Frees over the union (7.4)

    func testTheReviewsFreesIsTheUnionsNeverTheSum() throws {
        let tree = try tree("union")
        try tree.file("a/blob.bin", bytes: 2_000_000)
        try tree.hardLink("a/blob.bin", "b/blob.bin")
        try tree.file("b/own.bin", bytes: 2_000_000)
        let result = try XCTUnwrap(DiskWalk.scan(root: tree.base.path, options: DiskWalk.Options(home: AppEnvironment.diskHome.path)))
        XCTAssertTrue(result.freesKnown)
        let a = try XCTUnwrap(result.root.children.first { $0.name == "a" })
        let b = try XCTUnwrap(result.root.children.first { $0.name == "b" })
        func row(_ folder: DiskFolder) -> DiskReviewRow {
            DiskReviewRow(
                item: DiskReclaimItem(path: folder.path, diskClass: .build, ruled: true, size: folder.size), checkout: tree.base.path, scanRoot: tree.base.path,
                frees: folder.frees)
        }
        let rows = [row(a), row(b)]
        let tables = [tree.base.path: result.shared]
        let union = try XCTUnwrap(DiskReview.frees(rows, tables: tables))
        let sum = a.frees + b.frees
        XCTAssertGreaterThan(union, sum, "the linked file is freed only when both go: \(union) vs \(sum)")
        XCTAssertGreaterThanOrEqual(union, 3_900_000)
        XCTAssertNil(DiskReview.frees(rows, tables: [:]), "a scan whose table isn't whole: not known")
        let inner = DiskReviewRow(item: DiskReclaimItem(path: tree.path("a/x"), size: 5), checkout: nil, scanRoot: tree.base.path)
        XCTAssertEqual(DiskReview.outermost(rows + [inner, rows[0]]).count, 2, "inside another row, or twice: counted once")
        let words = DiskReview.detail(rows, frees: union, home: AppEnvironment.diskHome.path)
        XCTAssertTrue(words.contains("2 folders in 1 checkout"), words)
        XCTAssertTrue(words.contains("frees about \(DiskBytes.text(union)) once the Trash is emptied"), words)
        XCTAssertTrue(words.contains("nothing is freed until it is emptied"), words)
    }

    // MARK: The class read again at the press

    func testTheClassIsReadAgainAgainstGitAtThePress() throws {
        let shop = try checkout("classnow")
        let top = shop.base.path
        XCTAssertEqual(DiskClassify.classNow(shop.path("node_modules"), checkout: top).diskClass, .dependencies)
        XCTAssertEqual(DiskClassify.classNow(shop.path("dist"), checkout: top).diskClass, .build)
        XCTAssertEqual(DiskClassify.classNow(shop.path("src"), checkout: top).diskClass, .notRecognised)
        XCTAssertNotNil(DiskClassify.classNow("/elsewhere/dist", checkout: top).why, "not inside the checkout")
        // A file committed inside dist since the scan: Source now.
        try git(["add", "-f", "dist/app.js"], in: shop)
        try git(["commit", "-q", "-m", "dist"], in: shop)
        XCTAssertEqual(DiskClassify.classNow(shop.path("dist"), checkout: top).diskClass, .source)
        // A repository inside the checkout: its own git decides.
        try shop.file("vendor/lib/.git/HEAD", bytes: 10)
        try shop.file("vendor/lib/package.json", bytes: 10)
        try shop.file("vendor/lib/node_modules/x.js", bytes: 10)
        XCTAssertTrue(DiskClassify.classNow(shop.path("vendor/lib/node_modules"), checkout: top).why?.contains("another repository") == true)
        XCTAssertEqual(
            DiskClassify.nestedRepository("/c/vendor/lib/node_modules", checkout: "/c", hasGit: { $0 == "/c/vendor/lib" }), "/c/vendor/lib")
        XCTAssertNil(DiskClassify.nestedRepository("/c/node_modules", checkout: "/c", hasGit: { _ in true }), "the checkout's own .git doesn't count")
    }

    func testThePressMovesOnlyWhatIsStillBuildOutputAndQuiet() throws {
        let shop = try checkout("press")
        let top = shop.base.path
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [top], source: .folders(root: top, rootDevice: nil, partial: false))
        func item(_ relative: String, _ diskClass: DiskClass) -> DiskReclaimItem {
            DiskReclaimItem(path: shop.path(relative), identity: DiskIdentity.read(shop.path(relative)), diskClass: diskClass, ruled: true)
        }
        let deps = item("node_modules", .dependencies)
        // No read of what runs: skipped.
        let unread = DiskReclaim.run([deps], context: context)
        XCTAssertEqual(unread.moved, [])
        XCTAssertTrue(unread.skipped.first?.why.contains("couldn't be read") == true, "\(unread.skipped)")
        // Something runs in it: skipped, named.
        let busy = DiskReclaim.run([deps], context: context, live: [deps.path: DiskLiveFacts(processes: ["node (pid 7)"])])
        XCTAssertTrue(busy.skipped.first?.why.contains("node (pid 7)") == true)
        // Tracked since the scan: skipped, said.
        let dist = item("dist", .build)
        try git(["add", "-f", "dist/app.js"], in: shop)
        try git(["commit", "-q", "-m", "dist"], in: shop)
        let tracked = DiskReclaim.run([dist], context: context, live: [dist.path: .quiet])
        XCTAssertEqual(tracked.moved, [])
        XCTAssertTrue(tracked.skipped.first?.why.contains("Git tracks files") == true, "\(tracked.skipped)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: dist.path))
        // Quiet and still Dependencies: to the run's own Trash, and nothing else.
        let moved = DiskReclaim.run([deps], context: context, live: [deps.path: .quiet])
        XCTAssertEqual(moved.moved, [deps.path])
        XCTAssertFalse(FileManager.default.fileExists(atPath: deps.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path("src/app.ts")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path("package.json")))
        let trashed = try FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)
        XCTAssertTrue(trashed.contains { $0.hasPrefix("node_modules") }, "\(trashed)")
    }

    // MARK: x and the review, through the model

    func testTickingReviewsAChecksoutsFoldersTogether() async throws {
        let shop = try checkout("review")
        let top = shop.base.path
        let disk = DiskPageModel()
        disk.section = .folders
        disk.actions.checkouts = { [top] }
        var asked: [String: String] = [:]
        disk.actions.live = { paths, done in
            asked.merge(paths) { first, _ in first }
            done(Dictionary(uniqueKeysWithValues: paths.keys.map { ($0, DiskLiveFacts.quiet) }))
        }
        var requests: [DiskTrashRequest] = []
        disk.actions.trash = { request, _ in requests.append(request) }
        disk.scanFolder(top)
        let classed = await eventually { disk.items().contains { $0.path == shop.path("node_modules") && $0.diskClass == .dependencies } }
        XCTAssertTrue(classed, "\(disk.items().map { ($0.name, $0.diskClass) })")
        // src: Source (HEAD has it); assets: Not recognised — never ticked.
        disk.selection = ["item:" + shop.path("src")]
        guard case .failure(let refusal) = disk.press(.tick) else { return XCTFail("src is not ticked") }
        XCTAssertTrue(refusal.why?.contains("Git tracks files") == true, refusal.why ?? "")
        disk.selection = ["item:" + shop.path("assets")]
        guard case .failure(let unknown) = disk.press(.tick) else { return XCTFail("assets is not ticked") }
        XCTAssertTrue(unknown.why?.contains("No rule recognises") == true, unknown.why ?? "")
        // node_modules and dist ticked; what runs in them read for the selection.
        disk.selection = ["item:" + shop.path("node_modules"), "item:" + shop.path("dist")]
        let read = await eventually { disk.liveFacts[shop.path("dist")] != nil }
        XCTAssertTrue(read)
        XCTAssertEqual(asked[shop.path("dist")], DiskReclaimCheck.standard(top), "each folder with its checkout")
        guard case .success = disk.press(.tick) else { return XCTFail("ticked") }
        XCTAssertEqual(disk.ticked.count, 2)
        XCTAssertTrue(disk.items().filter(\.ticked).count == 2)
        XCTAssertTrue(disk.tickedSummary?.hasPrefix("2 ticked") == true, disk.tickedSummary ?? "")
        let verb = disk.verbs(for: ["item:" + shop.path("dist")]).first { $0.title == "Move to Trash…" }
        XCTAssertNil(verb?.unavailable, verb?.unavailable ?? "")
        // ⌫ reviews the ticked rows.
        guard case .success = disk.press(.trash) else { return XCTFail("reviewed") }
        let request = try XCTUnwrap(requests.last)
        XCTAssertEqual(Set(request.review.map(\.item.path)), [shop.path("node_modules"), shop.path("dist")])
        XCTAssertTrue(request.review.allSatisfy { $0.checkout.map(DiskReclaimCheck.standard) == DiskReclaimCheck.standard(top) })
        XCTAssertFalse(request.tables.isEmpty, "Frees over the union from the scan's table")
        // x again unticks.
        disk.selection = ["item:" + shop.path("dist")]
        _ = disk.press(.tick)
        XCTAssertEqual(disk.ticked.map(\.item.path), [shop.path("node_modules")])
        // What the window moved leaves the tree and the ticks.
        disk.moved([shop.path("node_modules")], rows: disk.ticked)
        XCTAssertTrue(disk.ticked.isEmpty)
        XCTAssertFalse(disk.items().contains { $0.path == shop.path("node_modules") })
        XCTAssertTrue(disk.said?.contains("moved to the Trash") == true, disk.said ?? "")
    }

    func testAProcessInTheFolderGreysTheVerbWithItsName() async throws {
        let shop = try checkout("greyed")
        let top = shop.base.path
        let disk = DiskPageModel()
        disk.section = .folders
        disk.actions.checkouts = { [top] }
        disk.actions.live = { paths, done in
            done(Dictionary(uniqueKeysWithValues: paths.keys.map { ($0, DiskLiveFacts(processes: ["vite (pid 4242)"])) }))
        }
        disk.scanFolder(top)
        let classed = await eventually { disk.items().contains { $0.path == shop.path("node_modules") && $0.diskClass == .dependencies } }
        XCTAssertTrue(classed)
        disk.selection = ["item:" + shop.path("node_modules")]
        let read = await eventually { disk.liveFacts[shop.path("node_modules")] != nil }
        XCTAssertTrue(read)
        let verb = disk.verbs(for: disk.selection).first { $0.title == "Move to Trash…" }
        XCTAssertTrue(verb?.unavailable?.contains("vite (pid 4242)") == true, verb?.unavailable ?? "nil")
        guard case .failure = disk.press(.trash) else { return XCTFail("refused while it runs") }
    }

    // MARK: Overterm's own cache (6.7)

    func testASourceRowMayGoToTheTrashOnlyStrictlyInsideItsRoots() {
        let roots = ["/s/Terraform"]
        let inside = DiskSourceCheck.checked(DiskSourceRow(id: "p", name: "p", bytes: 1, path: "/s/Terraform/plugins", trash: true), roots: roots, source: "t")
        XCTAssertTrue(inside.trash)
        let root = DiskSourceCheck.checked(DiskSourceRow(id: "p", name: "p", bytes: 1, path: "/s/Terraform", trash: true), roots: roots, source: "t")
        XCTAssertFalse(root.trash, "a root itself: never")
        let outside = DiskSourceCheck.checked(DiskSourceRow(id: "p", name: "p", bytes: 1, path: "/elsewhere/x", trash: true), roots: roots, source: "t")
        XCTAssertFalse(outside.trash)
        if case .trash(let paths) = DiskPageModel.row(inside).entry.clean {
            XCTAssertEqual(paths, ["/s/Terraform/plugins"])
        } else {
            XCTFail("Overterm's own cache: Move to Trash")
        }
    }
}
