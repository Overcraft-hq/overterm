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
        let unread = DiskReclaim.run([deps], context: context, live: [:])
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

    // MARK: The review's findings (PR #415): fail closed

    /// 1. A repository Overterm doesn't know: its inside is never taken as
    /// if it were nobody's — refused, and so at the press.
    func testARepositoryOvertermDoesntKnowRefusesItsInside() throws {
        let repo = try checkout("unknown")
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: repo.base.path, rootDevice: nil, partial: false))
        let deps = DiskReclaimItem(path: repo.path("node_modules"), identity: DiskIdentity.read(repo.path("node_modules")))
        let why = DiskReclaimCheck.refusal(deps, facts: DiskPathFacts.read(deps.path), context: context)
        XCTAssertTrue(why?.contains("a git repository Overterm doesn't know") == true, "\(why ?? "offered")")
        let run = DiskReclaim.run([deps], context: context, live: [deps.path: .quiet])
        XCTAssertEqual(run.moved, [])
        XCTAssertTrue(FileManager.default.fileExists(atPath: deps.path))
        // Above it, a repository too: a scan of a folder holding one.
        let outer = try tree("outer")
        try outer.file("app/.git/HEAD", bytes: 10)
        try outer.file("app/build/out.o", bytes: 10)
        let scan = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: outer.base.path, rootDevice: nil, partial: false))
        let build = DiskReclaimItem(path: outer.path("app/build"))
        XCTAssertEqual(DiskReclaimCheck.place(of: build.path, facts: DiskPathFacts.read(build.path), in: scan), .unknownRepository(outer.path("app")))
        XCTAssertNotNil(DiskReclaimCheck.refusal(build, facts: DiskPathFacts.read(build.path), context: scan))
        // The walk stops at the home, before "/", bounded.
        let ancestors = DiskAncestor.read(above: outer.path("app/build"))
        let real = DiskReclaimCheck.standard(try XCTUnwrap(DiskAncestor.real(outer.base.path)))
        XCTAssertEqual(ancestors?.map(\.path), [real + "/app", real], "resolved, stopping before the home")
        XCTAssertLessThanOrEqual(DiskAncestor.read(above: outer.path("app/build"), homes: [])?.count ?? 0, DiskAncestor.limit)
        XCTAssertEqual(DiskAncestor.read(above: "/tmp", homes: [])?.map(\.path), [], "never `/`")
        XCTAssertNil(DiskAncestor.read(above: "/no-such-overterm-folder/x"), "its folder unresolved: nil")
    }

    /// 2. A checkout spelled through a link, or another case: the same
    /// checkout, by what the kernel says the folder is.
    func testACheckoutSpelledOtherwiseIsStillThatCheckout() throws {
        let shop = try checkout("spelled")
        let top = shop.base.path
        let links = try tree("links")
        let link = links.path("shop")
        try FileManager.default.createSymbolicLink(atPath: link, withDestinationPath: top)
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [top], source: .folders(root: link, rootDevice: nil, partial: false)).resolved()
        // Unclassed (the scan was of the link's spelling): refused as a
        // checkout's inside, never offered as nobody's.
        let viaLink = DiskReclaimItem(path: link + "/node_modules", identity: DiskIdentity.read(link + "/node_modules"))
        XCTAssertEqual(DiskReclaimCheck.place(of: viaLink.path, facts: DiskPathFacts.read(viaLink.path), in: context), .checkout(top))
        let why = DiskReclaimCheck.refusal(viaLink, facts: DiskPathFacts.read(viaLink.path), context: context)
        XCTAssertTrue(why?.contains("isn't classed") == true, "\(why ?? "offered")")
        // A folder holding the checkout, through the link.
        let parent = try tree("holder")
        try FileManager.default.createDirectory(atPath: parent.path("a"), withIntermediateDirectories: true)
        let inside = parent.path("a/shop")
        try git(["clone", "-q", top, inside], in: parent)
        let parentLink = links.path("p")
        try FileManager.default.createSymbolicLink(atPath: parentLink, withDestinationPath: parent.base.path)
        let holding = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [inside], source: .folders(root: parentLink, rootDevice: nil, partial: false)).resolved()
        let a = DiskReclaimItem(path: parentLink + "/a")
        XCTAssertTrue(DiskReclaimCheck.refusal(a, facts: DiskPathFacts.read(a.path), context: holding)?.contains("holds the checkout") == true)
        // Another case, on a case-insensitive volume.
        let upper = parent.path("A")
        if FileManager.default.fileExists(atPath: upper) {
            let cased = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [inside], source: .folders(root: parent.base.path, rootDevice: nil, partial: false)).resolved()
            let item = DiskReclaimItem(path: upper + "/SHOP/src")
            XCTAssertEqual(DiskReclaimCheck.place(of: item.path, facts: DiskPathFacts.read(item.path), in: cased), .checkout(inside))
            XCTAssertTrue(DiskReclaimCheck.refusal(DiskReclaimItem(path: upper), facts: DiskPathFacts.read(upper), context: cased)?.contains("holds the checkout") == true)
            XCTAssertTrue(
                DiskReclaimCheck.refusal(DiskReclaimItem(path: upper + "/SHOP"), facts: DiskPathFacts.read(upper + "/SHOP"), context: cased)?.contains("a checkout Overterm knows") == true)
        }
    }

    /// 3. What mounts it unknown refuses; a row outside any checkout is read
    /// too; a socket nobody listens on is no engine.
    func testUnknownMountsAndUnreadRowsOutsideACheckoutRefuse() throws {
        let item = DiskReclaimItem(path: "/x/folder")
        XCTAssertTrue(
            DiskReclaimCheck.liveRefusal(item, live: DiskLiveFacts(processes: [], mountsUnknown: "Docker is still connecting"))?.contains("isn't known") == true)
        let plain = try tree("outside")
        try plain.file("stuff/blob.bin", bytes: 10)
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: plain.base.path, rootDevice: nil, partial: false))
        let stuff = DiskReclaimItem(path: plain.path("stuff"), identity: DiskIdentity.read(plain.path("stuff")))
        let unread = DiskReclaim.run([stuff], context: context, live: [:])
        XCTAssertEqual(unread.moved, [], "no read of what runs: skipped, outside a checkout too")
        let mounted = DiskReclaim.run([stuff], context: context, live: [stuff.path: DiskLiveFacts(processes: [], mountedBy: ["web"])])
        XCTAssertTrue(mounted.skipped.first?.why.contains("web") == true, "\(mounted)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: stuff.path))
        XCTAssertTrue(DiskSocketProbe.nothingListens("/overterm-test-no-such.sock"), "nothing there: no engine")
        XCTAssertFalse(DiskSocketProbe.nothingListens("/" + String(repeating: "x", count: 200)), "a path it can't try: not known")
    }

    /// 4. The scan's age is read again at the press.
    func testAScanOlderThanTenMinutesAtThePressIsSkipped() throws {
        let plain = try tree("aged")
        try plain.file("stuff/blob.bin", bytes: 10)
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: plain.base.path, rootDevice: nil, partial: false))
        let old = DiskReclaimItem(path: plain.path("stuff"), identity: DiskIdentity.read(plain.path("stuff")), scanned: Date().addingTimeInterval(-601))
        let run = DiskReclaim.run([old], context: context, live: [old.path: .quiet])
        XCTAssertEqual(run.moved, [])
        XCTAssertTrue(run.skipped.first?.why.contains("older than 10 minutes") == true, "\(run.skipped)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: old.path))
    }

    /// 5. What runs, read too long before a row's turn: that row is skipped.
    func testALiveReadTooOldForARowsTurnIsSkipped() throws {
        let plain = try tree("window")
        try plain.file("one/blob.bin", bytes: 10)
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: plain.base.path, rootDevice: nil, partial: false))
        let one = DiskReclaimItem(path: plain.path("one"), identity: DiskIdentity.read(plain.path("one")))
        let late = DiskReclaim.run([one], context: context, live: [one.path: .quiet], liveRead: Date().addingTimeInterval(-(DiskReclaim.liveWindow + 1)))
        XCTAssertEqual(late.moved, [])
        XCTAssertTrue(late.skipped.first?.why.contains("too long ago") == true, "\(late.skipped)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: one.path))
    }

    /// git goes on tracking `Dist` when the folder is called `dist` since, on
    /// a disk that takes one for the other: it isn't build output.
    func testWhatGitTracksInOtherCapitalsIsTracked() throws {
        let shop = try checkout("capitals")
        let top = shop.base.path
        try XCTSkipUnless(FileManager.default.fileExists(atPath: shop.path("DIST")), "this disk tells capitals apart")
        try FileManager.default.removeItem(atPath: shop.path("dist"))
        let folders = ["Dist", "Web/Dist", "İşler/dist", "a[b]*/dist", "bu\u{308}ro/dist", "x/\u{301}y/dist"]
        for folder in folders + ["plain/dist"] {
            try shop.file(folder + "/kept.js", bytes: 1_200_000)
            try shop.file((folder as NSString).deletingLastPathComponent + "/package.json", bytes: 10)
        }
        try git(["add", "-f"] + folders, in: shop)
        try git(["commit", "-q", "-m", "dist"], in: shop)
        for (from, to) in [("Dist", "dist"), ("Web", "web"), ("web/Dist", "web/dist"), ("İşler", "i\u{307}şler"), ("a[b]*", "A[b]*")] {
            try FileManager.default.moveItem(atPath: shop.path(from), toPath: shop.path("between"))
            try FileManager.default.moveItem(atPath: shop.path("between"), toPath: shop.path(to))
        }
        let now = ["dist", "web/dist", "i\u{307}şler/dist", "A[b]*/dist", "bu\u{308}ro/dist", "x/\u{301}y/dist"]
        for folder in now { XCTAssertEqual(DiskClassify.classNow(shop.path(folder), checkout: top).diskClass, .source, folder) }
        XCTAssertEqual(DiskClassify.classNow(shop.path("plain/dist"), checkout: top).diskClass, .build)
        let scan = try XCTUnwrap(DiskWalk.scan(root: top, options: DiskWalk.Options(home: AppEnvironment.diskHome.path)))
        let classes = DiskClassify.classify(scan, checkout: top)
        XCTAssertEqual(classes.byPath.filter { $0.value == .build }.keys.map { String($0.dropFirst(top.count + 1)) }, ["plain/dist"], "nothing tracked is offered")
        for folder in now { XCTAssertTrue(classes.tracked.contains(shop.path(folder)), "\(folder) is counted as the checkout's") }
    }

    /// 6. git failing is no answer: never "tracks nothing".
    func testAGitFailureRefusesNeverTracksNothing() throws {
        let shop = try checkout("gitfails")
        let failing = DiskClassify.Git(trees: { _ in [] }, tracksInside: { _, _ in nil }, ignored: { _, relative in Set(relative) })
        let now = DiskClassify.classNow(shop.path("node_modules"), checkout: shop.base.path, git: failing)
        XCTAssertNil(now.diskClass)
        XCTAssertTrue(now.why?.contains("git couldn't say") == true, "\(now)")
        let ignoring = DiskClassify.Git(trees: { _ in [] }, tracksInside: { _, _ in [] }, ignored: { _, _ in nil })
        XCTAssertNil(DiskClassify.classNow(shop.path("node_modules"), checkout: shop.base.path, git: ignoring).diskClass)
    }

    /// 7. A repository inside the folder: refused, named; a folder too
    /// large to look through: refused.
    func testARepositoryInsideTheFolderRefusesItNamed() throws {
        let shop = try checkout("nested")
        try shop.file("node_modules/dep/.git/HEAD", bytes: 10)
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [shop.base.path], source: .folders(root: shop.base.path, rootDevice: nil, partial: false))
        let deps = DiskReclaimItem(path: shop.path("node_modules"), identity: DiskIdentity.read(shop.path("node_modules")), diskClass: .dependencies, ruled: true)
        let run = DiskReclaim.run([deps], context: context, live: [deps.path: .quiet])
        XCTAssertEqual(run.moved, [])
        XCTAssertTrue(run.skipped.first?.why.contains("holds a git repository — dep") == true, "\(run.skipped)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path("node_modules/dep/.git/HEAD")))
        XCTAssertEqual(DiskClassify.repositoriesInside(shop.path("node_modules")).found, ["dep"])
        XCTAssertFalse(DiskClassify.repositoriesInside(shop.path("node_modules"), limit: 1).complete, "the bound: not looked through")
        XCTAssertTrue(
            DiskReclaimCheck.liveRefusal(deps, live: DiskLiveFacts(processes: [], repositories: nil))?.contains("too much to look through") == true)
    }

    /// 8. A folder inside State is State, whatever its own name.
    func testAFolderInsideStateIsState() throws {
        let shop = try checkout("state")
        try shop.file(".claude/tool/node_modules/x.js", bytes: 10)
        XCTAssertEqual(DiskClassify.classNow(shop.path(".claude/tool/node_modules"), checkout: shop.base.path).diskClass, .state)
        try shop.file("infra/main.tf", bytes: 10)
        try shop.file("infra/.terraform/providers/p.bin", bytes: 10)
        XCTAssertNotEqual(
            DiskClassify.classNow(shop.path("infra/.terraform/providers"), checkout: shop.base.path).diskClass, .state, "`.terraform`'s own two go by rule")
    }

    // MARK: The re-review (PR #415)

    /// (a) A row reached through a link is walked where it really is: the
    /// repository above the link's target is found; a folder that can't
    /// be resolved refuses.
    func testARowThroughALinkIsWalkedWhereItReallyIs() throws {
        let elsewhere = try tree("elsewhere")
        try elsewhere.file("repo/.git/HEAD", bytes: 10)
        try elsewhere.file("repo/subdir/src/a.txt", bytes: 10)
        let scan = try tree("linked")
        let link = scan.path("link")
        try FileManager.default.createSymbolicLink(atPath: link, withDestinationPath: elsewhere.path("repo/subdir"))
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: scan.base.path, rootDevice: nil, partial: false))
        let row = DiskReclaimItem(path: link + "/src")
        let facts = DiskPathFacts.read(row.path)
        guard case .unknownRepository(let repository) = DiskReclaimCheck.place(of: row.path, facts: facts, in: context) else {
            return XCTFail("the repository above the link's target: \(DiskReclaimCheck.place(of: row.path, facts: facts, in: context))")
        }
        XCTAssertEqual(repository, DiskAncestor.real(elsewhere.path("repo")).map(DiskReclaimCheck.standard))
        XCTAssertNotNil(DiskReclaimCheck.refusal(row, facts: facts, context: context))
        var unresolved = DiskPathFacts(identity: DiskIdentity(device: 1, inode: 2))
        unresolved.parentUnresolved = true
        XCTAssertTrue(DiskReclaimCheck.refusal(DiskReclaimItem(path: scan.path("x")), facts: unresolved, context: context)?.contains("couldn't be read") == true)
    }

    /// (b) A bind mount reaches a folder by what the folders are: through a
    /// link, either way round; one that can't be resolved reaches it.
    func testABindMountIsMatchedByWhatTheFolderIs() throws {
        let data = try tree("mounted")
        try data.file("app/node_modules/x.js", bytes: 10)
        try data.file("other/y.txt", bytes: 10)
        let links = try tree("mountlinks")
        try FileManager.default.createSymbolicLink(atPath: links.path("app"), withDestinationPath: data.path("app"))
        XCTAssertTrue(DiskMountMatch.reaches(source: links.path("app"), folder: data.path("app/node_modules")), "the source through a link holds it")
        XCTAssertTrue(DiskMountMatch.reaches(source: data.path("app/node_modules/x.js"), folder: links.path("app")), "it holds the source")
        XCTAssertTrue(DiskMountMatch.reaches(source: "/host_mnt" + data.path("app"), folder: data.path("app/node_modules")), "Docker Desktop's spelling")
        XCTAssertFalse(DiskMountMatch.reaches(source: data.path("other"), folder: data.path("app/node_modules")))
        XCTAssertTrue(DiskMountMatch.reaches(source: "/no-such-overterm-source", folder: data.path("app")), "not resolved: refused")
    }

    /// (c) A catalogue's row inside a checkout or a repository: refused.
    func testACatalogueRowInsideACheckoutOrARepositoryIsRefused() throws {
        let shop = try checkout("cataloged")
        try shop.file("plugin-cache/registry/p.bin", bytes: 10)
        let known = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [shop.base.path], source: .catalog)
        let cache = DiskReclaimItem(path: shop.path("plugin-cache"))
        XCTAssertTrue(
            DiskReclaimCheck.refusal(cache, facts: DiskPathFacts.read(cache.path), context: known)?.contains("inside the checkout") == true)
        let unknown = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .catalog)
        XCTAssertTrue(
            DiskReclaimCheck.refusal(cache, facts: DiskPathFacts.read(cache.path), context: unknown)?.contains("Overterm doesn't know") == true)
        let plain = try tree("plaincache")
        try plain.file("cache/a.bin", bytes: 10)
        XCTAssertNil(DiskReclaimCheck.refusal(DiskReclaimItem(path: plain.path("cache")), facts: DiskPathFacts.read(plain.path("cache")), context: unknown))
    }
}
