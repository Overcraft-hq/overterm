import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDisk
@testable import OvertermShell

/// Stage 6 of docs/design/disk/analysis.md, the two destructive items: a
/// permanent delete of a checkout's Build output (D-10's alternative) — the
/// policy table, the removal through descriptors that never follows a link,
/// never crosses a volume, compares the identity and stops at the first
/// error — and `disk_trash` (D-12's alternative): its refusals, its
/// question through `AgentToolGate`, the move into the run's own Trash.
/// Folders of the test's own under `AppEnvironment.diskHome`; the only
/// Trash reached is the run's (`DiskGate`).
@MainActor
final class DiskStageSixTests: XCTestCase {
    private var trees: [DiskTreeBuilder] = []
    private var lockedFolders: [String] = []

    override func tearDown() async throws {
        for folder in lockedFolders { chmod(folder, 0o755) }
        lockedFolders = []
        for tree in trees { tree.remove() }
        trees = []
        AgentToolGate.shared.ask = { try await MCPApprovals.shared.ask($0) }
        AgentToolGate.shared.reset()
        DiskMCP.lastAsked = [:]
    }

    private func tree(_ name: String) throws -> DiskTreeBuilder {
        let tree = try DiskTreeBuilder(name)
        trees.append(tree)
        return tree
    }

    private func git(_ arguments: [String], in tree: DiskTreeBuilder) throws {
        _ = try Git.runBlocking(Git.executable, ["-c", "user.email=t@t", "-c", "user.name=t"] + arguments, in: tree.base, success: [0], timeout: 20)
    }

    /// A checkout: package.json and src committed, node_modules and dist
    /// ignored; Package.swift beside .build.
    private func checkout(_ name: String) throws -> DiskTreeBuilder {
        let tree = try tree(name)
        try tree.file("package.json", bytes: 100)
        try tree.file("Package.swift", bytes: 100)
        try "node_modules\ndist\n.build\n".write(toFile: tree.path(".gitignore"), atomically: true, encoding: .utf8)
        try tree.file("src/app.ts", bytes: 1_100_000)
        try tree.file("node_modules/pkg/index.js", bytes: 1_300_000)
        try tree.file("dist/app.js", bytes: 1_200_000)
        try tree.file(".build/debug/app", bytes: 1_200_000)
        try tree.file("assets/blob.bin", bytes: 1_200_000)
        try git(["init", "-q", "-b", "main"], in: tree)
        try git(["add", "package.json", "Package.swift", ".gitignore", "src"], in: tree)
        try git(["commit", "-q", "-m", "init"], in: tree)
        return tree
    }

    // MARK: The permanent delete's policy table

    /// Each class in each place: Delete Permanently offered (nil) or
    /// refused with its reason. Only Build output a rule names inside a
    /// checkout Overterm knows; never Dependencies, never anything else.
    func testThePermanentDeletePolicyTable() {
        let home = "/Users/a"
        let shop = "/Users/a/code/shop"
        let folders = DiskReclaimContext(home: home, checkouts: [shop], source: .folders(root: "/Users/a", rootDevice: 1, partial: false))
        let partial = DiskReclaimContext(home: home, checkouts: [shop], source: .folders(root: "/Users/a", rootDevice: 1, partial: true))
        let catalog = DiskReclaimContext(home: home, checkouts: [shop], source: .catalog)
        let folder = DiskPathFacts(identity: DiskIdentity(device: 1, inode: 9), isDirectory: true, parentDevice: 1)
        var file = folder
        file.isDirectory = false
        var link = folder
        link.isSymlink = true
        var mount = folder
        mount.parentDevice = 2
        var repository = folder
        repository.hasGit = true
        struct Case {
            var what: String
            var path: String
            var diskClass: DiskClass?
            var ruled = true
            var facts: DiskPathFacts? = nil
            var context: DiskReclaimContext? = nil
            var unreadWhole = false
            var identity = true
            /// nil: offered; else a part of the reason.
            var refused: String?
        }
        let web = shop + "/web"
        let table: [Case] = [
            Case(what: "Build output in a checkout", path: web + "/target", diskClass: .build, refused: nil),
            Case(what: "Dependencies in a checkout", path: web + "/node_modules", diskClass: .dependencies, refused: "only with the network"),
            Case(what: "a part of Build output", path: web + "/target/debug", diskClass: .build, ruled: false, refused: "part of a folder a rule recognises"),
            Case(what: "Source", path: web + "/dist", diskClass: .source, refused: "Git tracks files"),
            Case(what: "State", path: web + "/data", diskClass: .state, refused: "keeps state"),
            Case(what: "a cache in a checkout", path: web + "/.cache", diskClass: .cache, refused: "tool's cache"),
            Case(what: "Not recognised in a checkout", path: web + "/assets", diskClass: .notRecognised, refused: "No rule recognises"),
            Case(what: "unclassed", path: web + "/x", diskClass: nil, refused: "isn't classed"),
            Case(what: "a file named like build output", path: web + "/target", diskClass: .build, facts: file, refused: "is a file"),
            Case(what: "a link", path: web + "/target", diskClass: .build, facts: link, refused: "is a link"),
            Case(what: "a mount point", path: web + "/target", diskClass: .build, facts: mount, refused: "another volume"),
            Case(what: "a repository", path: web + "/target", diskClass: .build, facts: repository, refused: "git repository"),
            Case(what: "the checkout itself", path: shop, diskClass: .build, refused: "Remove Worktree…"),
            Case(what: "a state name", path: web + "/.env", diskClass: .build, refused: "keeps state"),
            Case(what: "not all read", path: web + "/target", diskClass: .build, unreadWhole: true, refused: "Not all of"),
            Case(what: "no identity listed", path: web + "/target", diskClass: .build, identity: false, refused: "isn't known"),
            Case(what: "a partial scan", path: web + "/target", diskClass: .build, context: partial, refused: "stopped at its bound"),
            // Outside every checkout: Move to Trash may take a Folders row (D-8), a delete never.
            Case(what: "Build-like outside a checkout", path: "/Users/a/work/target", diskClass: .build, refused: "inside a checkout Overterm knows"),
            Case(what: "Not recognised outside", path: "/Users/a/work/big", diskClass: .notRecognised, refused: "inside a checkout Overterm knows"),
            // The catalogue's Trash rows: the Trash only.
            Case(what: "a catalogue row", path: "/Users/a/Library/Developer/Xcode/DerivedData/Shop-abc", diskClass: nil, context: catalog, refused: "inside a checkout Overterm knows"),
        ]
        for row in table {
            let item = DiskReclaimItem(
                path: row.path, identity: row.identity ? folder.identity : nil, unreadWhole: row.unreadWhole, diskClass: row.diskClass, ruled: row.ruled)
            let why = DiskDeleteCheck.refusal(item, facts: row.facts ?? folder, context: row.context ?? folders)
            if let part = row.refused {
                XCTAssertTrue(why?.contains(part) == true, "\(row.what): \(why ?? "offered")")
            } else {
                XCTAssertNil(why, "\(row.what) is offered")
            }
        }
    }

    func testTheQuestionSaysItCannotBeUndoneAndHowItComesBack() {
        let row = DiskReviewRow(
            item: DiskReclaimItem(path: "/Users/a/code/shop/target", diskClass: .build, ruled: true, comesBack: "`cargo build`", size: 2_000_000_000),
            checkout: "/Users/a/code/shop", scanRoot: "/Users/a/code/shop", files: 81_400)
        let words = DiskDeleteCheck.detail(row, frees: 2_000_000_000, home: "/Users/a")
        XCTAssertTrue(words.contains("~/code/shop/target"), words)
        XCTAssertTrue(words.contains("comes back by `cargo build`"), words)
        XCTAssertTrue(words.contains("nothing undoes this"), words)
        XCTAssertTrue(words.contains("does not go to the Trash"), words)
        XCTAssertTrue(words.contains("81,400 files"), words)
        XCTAssertTrue(words.contains("at once"), words)
    }

    // MARK: The removal

    func testTheDeleteNeverFollowsASymlink() throws {
        let tree = try tree("delete-links")
        let outside = try self.tree("delete-links-outside")
        try outside.file("keep/precious.txt", bytes: 2_000)
        try outside.file("lone.txt", bytes: 2_000)
        try tree.file("target/debug/app", bytes: 5_000)
        try tree.symlink("target/to-folder", to: outside.path("keep"))
        try tree.symlink("target/debug/to-file", to: outside.path("lone.txt"))
        try tree.symlink("target/to-root", to: "/")
        try tree.symlink("target/dangling", to: tree.path("nowhere"))
        let identity = try XCTUnwrap(DiskIdentity.read(tree.path("target")))
        let removal = DiskDelete.remove(tree.path("target"), identity: identity)
        XCTAssertTrue(removal.complete, "\(removal)")
        XCTAssertFalse(FileManager.default.fileExists(atPath: tree.path("target")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: outside.path("keep/precious.txt")), "a link to a folder removed as a link")
        XCTAssertTrue(FileManager.default.fileExists(atPath: outside.path("lone.txt")), "a link to a file removed as a link")
        XCTAssertEqual(removal.removed, 7, "app, debug, four links, target")
    }

    func testTheFolderItselfAsALinkIsNeverOpened() throws {
        let tree = try tree("delete-top-link")
        let outside = try self.tree("delete-top-link-outside")
        try outside.file("target/precious", bytes: 1_000)
        try tree.symlink("target", to: outside.path("target"))
        // Even handed the real folder's identity: opened with O_NOFOLLOW, refused.
        let identity = try XCTUnwrap(DiskIdentity.read(outside.path("target")))
        let removal = DiskDelete.remove(tree.path("target"), identity: identity)
        XCTAssertFalse(removal.complete)
        XCTAssertEqual(removal.removed, 0)
        XCTAssertTrue(FileManager.default.fileExists(atPath: outside.path("target/precious")))
    }

    func testAnotherFolderAtThePathIsNeverDeleted() throws {
        let tree = try tree("delete-swap")
        try tree.file("target/a", bytes: 1_000)
        let listed = try XCTUnwrap(DiskIdentity.read(tree.path("target")))
        try FileManager.default.moveItem(atPath: tree.path("target"), toPath: tree.path("moved"))
        try tree.file("target/other", bytes: 1_000)
        let removal = DiskDelete.remove(tree.path("target"), identity: listed)
        XCTAssertFalse(removal.complete)
        XCTAssertEqual(removal.removed, 0)
        XCTAssertTrue(removal.why?.contains("changed since it was listed") == true, removal.why ?? "")
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("target/other")))
    }

    func testItStopsAtTheFirstErrorAndSaysWhatWasRemoved() throws {
        let tree = try tree("delete-stop")
        try tree.file("target/a-first/one", bytes: 1_000)
        try tree.file("target/b-locked/two", bytes: 1_000)
        try tree.file("target/b-locked/three", bytes: 1_000)
        chmod(tree.path("target/b-locked"), 0o555)
        lockedFolders.append(tree.path("target/b-locked"))
        let identity = try XCTUnwrap(DiskIdentity.read(tree.path("target")))
        let removal = DiskDelete.remove(tree.path("target"), identity: identity)
        XCTAssertFalse(removal.complete)
        XCTAssertTrue(removal.stoppedAt?.hasPrefix("b-locked/") == true || removal.stoppedAt?.hasPrefix("a-first") == true, "\(removal)")
        XCTAssertNotNil(removal.why)
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("target/b-locked/two")) || FileManager.default.fileExists(atPath: tree.path("target/b-locked/three")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("target")), "the folder stays, with what is left")
    }

    func testARepositoryMetInsideStopsBeforeIt() throws {
        let tree = try tree("delete-repo")
        try tree.file("target/vendor/.git/HEAD", bytes: 10)
        try tree.file("target/vendor/code.c", bytes: 10)
        let identity = try XCTUnwrap(DiskIdentity.read(tree.path("target")))
        let removal = DiskDelete.remove(tree.path("target"), identity: identity)
        XCTAssertFalse(removal.complete)
        XCTAssertTrue(removal.why?.contains("git repository") == true, removal.why ?? "")
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("target/vendor/code.c")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("target/vendor/.git/HEAD")))
    }

    func testTheGateKeepsATestRunInItsOwnFolders() {
        let outside = FileManager.default.temporaryDirectory.appendingPathComponent("disk-delete-outside-\(UUID().uuidString)").path
        try? FileManager.default.createDirectory(atPath: outside + "/target", withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: outside) }
        guard let identity = DiskIdentity.read(outside + "/target") else { return XCTFail("made") }
        XCTAssertTrue(AppEnvironment.guardsDisk)
        if DiskGate.standard.refusal(outside + "/target") == nil { return }  // the temporary folder is the run's own here
        let removal = DiskDelete.remove(outside + "/target", identity: identity)
        XCTAssertFalse(removal.complete)
        XCTAssertTrue(removal.why?.contains("own folders") == true, removal.why ?? "")
        XCTAssertTrue(FileManager.default.fileExists(atPath: outside + "/target"))
        let home = DiskDelete.remove(NSHomeDirectory() + "/target", identity: identity)
        XCTAssertFalse(home.complete, "never the person's home")
    }

    /// Through `DiskReclaim.delete`: the same rechecks as the Trash at the
    /// press, then Build output gone for good, Dependencies refused.
    func testThePressDeletesOnlyBuildOutputStillQuietAndTheSame() throws {
        let shop = try checkout("delete-press")
        let top = shop.base.path
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [top], source: .folders(root: top, rootDevice: nil, partial: false))
        func item(_ relative: String, _ diskClass: DiskClass, scanned: Date = Date()) -> DiskReclaimItem {
            DiskReclaimItem(path: shop.path(relative), identity: DiskIdentity.read(shop.path(relative)), diskClass: diskClass, ruled: true, scanned: scanned)
        }
        let deps = item("node_modules", .dependencies)
        let refusedDeps = DiskReclaim.delete(deps, context: context, live: [deps.path: .quiet])
        XCTAssertTrue(refusedDeps.skipped.first?.why.contains("only with the network") == true, "\(refusedDeps)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: deps.path))
        let build = item(".build", .build)
        let busy = DiskReclaim.delete(build, context: context, live: [build.path: DiskLiveFacts(processes: ["swift-build (pid 9)"])])
        XCTAssertTrue(busy.skipped.first?.why.contains("swift-build (pid 9)") == true, "\(busy)")
        let unread = DiskReclaim.delete(build, context: context, live: [:])
        XCTAssertTrue(unread.skipped.first?.why.contains("couldn't be read") == true, "fails closed: \(unread)")
        let stale = DiskReclaim.delete(item(".build", .build, scanned: Date().addingTimeInterval(-700)), context: context, live: [build.path: .quiet])
        XCTAssertTrue(stale.skipped.first?.why.contains("older than 10 minutes") == true, "\(stale)")
        let tooOld = DiskReclaim.delete(build, context: context, live: [build.path: .quiet], liveRead: Date().addingTimeInterval(-60))
        XCTAssertTrue(tooOld.skipped.first?.why.contains("too long ago") == true, "\(tooOld)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: build.path))
        let before = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        let done = DiskReclaim.delete(build, context: context, live: [build.path: .quiet])
        XCTAssertEqual(done.deleted, [build.path], "\(done)")
        XCTAssertFalse(FileManager.default.fileExists(atPath: build.path))
        let trashed = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        XCTAssertEqual(Set(trashed), Set(before), "deleted, not moved to a Trash")
        for kept in ["src/app.ts", "package.json", "node_modules/pkg/index.js", "dist/app.js", "assets/blob.bin", ".git/HEAD"] {
            XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path(kept)), kept)
        }
    }

    // MARK: disk_trash's refusals

    func testDiskTrashRefusals() {
        let home = "/Users/a"
        let mine = "/Users/a/code/shop"
        let other = "/Users/a/code/shop/.worktrees/fix"
        let context = DiskReclaimContext(home: home, checkouts: [mine, other], source: .folders(root: mine, rootDevice: 1, partial: false))
        let folder = DiskPathFacts(identity: DiskIdentity(device: 1, inode: 9), isDirectory: true, parentDevice: 1)
        var repository = folder
        repository.hasGit = true
        func item(_ relative: String, _ diskClass: DiskClass?, base: String = mine, scanned: Date = Date()) -> DiskReclaimItem {
            DiskReclaimItem(path: base + "/" + relative, identity: folder.identity, diskClass: diskClass, ruled: true, size: 10, scanned: scanned)
        }
        func refusal(
            _ item: DiskReclaimItem?, _ relative: String = "x", facts: DiskPathFacts? = nil, nested: String? = nil, live: DiskLiveFacts? = .quiet, typed: String? = nil
        ) -> String? {
            DiskAgentTrash.refusal(item, relative: relative, facts: facts ?? folder, context: context, checkout: mine, nested: nested, live: live, typed: typed)
        }
        XCTAssertNil(refusal(item("target", .build)), "Build output in its own checkout: asked")
        XCTAssertNil(refusal(item("web/node_modules", .dependencies)), "Dependencies with nothing typed: asked")
        XCTAssertTrue(refusal(nil, "nowhere")?.contains("isn't a folder Disk listed") == true)
        XCTAssertTrue(refusal(item("target", .build, base: other))?.contains("not in your own checkout") == true, "another worktree inside it")
        XCTAssertTrue(refusal(item("target", .build, base: "/Users/a/elsewhere"))?.contains("Only what the scan listed") == true, "outside every checkout")
        XCTAssertTrue(refusal(item("assets", .notRecognised))?.contains("No rule recognises") == true, "the wrong class")
        XCTAssertTrue(refusal(item("src", .source))?.contains("Git tracks files") == true, "Source")
        XCTAssertTrue(refusal(item(".cache", .cache))?.contains("tool's cache") == true, "a cache")
        XCTAssertTrue(refusal(item("data", .state))?.contains("keeps state") == true, "State")
        XCTAssertTrue(refusal(item("vendor", .build), facts: repository)?.contains("git repository") == true, "a repository")
        XCTAssertTrue(refusal(item("lib/target", .build), nested: mine + "/lib")?.contains("another repository") == true, "inside a repository")
        XCTAssertTrue(refusal(item("target", .build), live: DiskLiveFacts(processes: ["cargo (pid 4)"]))?.contains("cargo (pid 4)") == true, "live processes")
        XCTAssertTrue(refusal(item("target", .build), live: nil)?.contains("couldn't be read") == true, "not read in time: refused")
        XCTAssertTrue(refusal(item("target", .build), live: DiskLiveFacts(processes: [], mountedBy: ["db"]))?.contains("A container mounts") == true)
        XCTAssertTrue(refusal(item("target", .build, scanned: Date().addingTimeInterval(-700)))?.contains("older than 10 minutes") == true, "a stale scan")
        var swapped = folder
        swapped.identity = DiskIdentity(device: 1, inode: 10)
        XCTAssertTrue(refusal(item("target", .build), facts: swapped)?.contains("changed since Disk listed it") == true)
        XCTAssertTrue(refusal(item("node_modules", .dependencies), typed: "shop")?.contains("type a name") == true, "a name a person would type")
        XCTAssertTrue(refusal(item(".env", .build))?.contains("keeps state") == true)
        // Masked for the agent: the checkout relative, the home as ~.
        XCTAssertEqual(DiskAgentTrash.mask("in /Users/a/code/shop/target and /Users/a/x", checkout: mine, home: home), "in target and ~/x")
    }

    /// Through the bridge's own path: refused rows aren't asked; the rest
    /// asked once — naming the folders and what they free —; Deny moves
    /// nothing; Allow moves into the run's own Trash; a second ask within
    /// the minute is refused.
    func testDiskTrashAsksThroughTheGateAndMovesOnlyWhatPasses() async throws {
        let shop = try checkout("agent-trash")
        let top = DiskCensus.standard(shop.base.path)
        let savedScene = DiskMCP.scene
        let savedCensus = DiskMCP.census
        let savedHost = DiskMCP.trashHost
        defer {
            DiskMCP.resetForTesting()
            DiskMCP.scene = savedScene
            DiskMCP.census = savedCensus
            DiskMCP.trashHost = savedHost
        }
        DiskMCP.census = DiskCensus()
        DiskMCP.scene = { _ in DiskMCP.Scene(checkout: top, tabNote: nil, known: [DiskKnownCheckout(path: top, repository: top, branch: "main", isMain: true)]) }
        DiskMCP.trashHost = DiskMCP.TrashHost(
            checkouts: { [top] }, live: { paths in Dictionary(uniqueKeysWithValues: paths.keys.map { ($0, DiskLiveFacts.quiet) }) }, tabsOpen: { [top] },
            production: { _ in [] })
        var asked: [WriteConfirmation] = []
        var answer: String?
        AgentToolGate.shared.reset()
        AgentToolGate.shared.ask = { question in
            asked.append(question)
            return answer
        }
        func text(_ result: [String: Any]) -> String { ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }

        // Only refused rows: no question.
        let refused = try await DiskMCP.call("disk_trash", ["paths": ["src", "node_modules"]], pane: "p1")
        XCTAssertEqual(refused["isError"] as? Bool, true)
        XCTAssertTrue(text(refused).contains("Git tracks files"), text(refused))
        XCTAssertTrue(text(refused).contains("node_modules/: Overterm asks the person to type a name"), text(refused))
        XCTAssertEqual(asked.count, 0, "nothing asked when nothing passes")
        XCTAssertFalse(text(refused).contains(shop.base.path), "no absolute path")
        do {
            _ = try await DiskMCP.call("disk_trash", ["paths": ["../elsewhere"]], pane: "p1")
            XCTFail("a path outside is malformed")
        } catch is BrowserMCP.ToolError {}

        // Deny: nothing moves.
        answer = nil
        do {
            _ = try await DiskMCP.call("disk_trash", ["paths": [".build", "dist"]], pane: "p1")
            XCTFail("denied")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("declined disk_trash"), error.message)
        }
        XCTAssertEqual(asked.count, 1)
        let question = try XCTUnwrap(asked.first)
        XCTAssertEqual(question.title, "Let the agent move folders of its checkout to the Trash?")
        XCTAssertTrue(question.detail.contains(".build/") && question.detail.contains("dist/"), question.detail)
        XCTAssertTrue(question.detail.contains("frees about"), question.detail)
        XCTAssertTrue(question.detail.contains("nothing is freed until it is emptied"), question.detail)
        XCTAssertEqual(question.choices, [AgentToolGate.allowSession, AgentToolGate.alwaysAllow])
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path(".build")))

        // Within the minute: refused, not asked again.
        answer = ""
        let soon = try await DiskMCP.call("disk_trash", ["paths": [".build"]], pane: "p1")
        XCTAssertEqual(soon["isError"] as? Bool, true)
        XCTAssertTrue(text(soon).contains("less than a minute ago"), text(soon))
        XCTAssertEqual(asked.count, 1)

        // Allow, a minute later: moved into the run's own Trash, said.
        DiskMCP.lastAsked = [:]
        let moved = try await DiskMCP.call("disk_trash", ["paths": [".build", "src"]], pane: "p1")
        XCTAssertNil(moved["isError"] as? Bool, text(moved))
        XCTAssertEqual(asked.count, 2)
        XCTAssertTrue(text(moved).contains("Moved to the Trash"), text(moved))
        XCTAssertTrue(text(moved).contains(".build/"), text(moved))
        XCTAssertTrue(text(moved).contains("Git tracks files"), text(moved))
        XCTAssertFalse(FileManager.default.fileExists(atPath: shop.path(".build")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path("dist/app.js")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path("src/app.ts")))
        let trashed = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        XCTAssertTrue(trashed.contains { $0.hasPrefix(".build") }, "\(trashed)")
    }

    // MARK: The page's verb

    private func eventually(_ seconds: Double = 10, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    /// Folders' rows: Delete Permanently… offered for Build output alone,
    /// greyed with why on Dependencies and Source; its request is one row,
    /// the window's to ask; what it did leaves the tree, a partial one stale.
    func testThePagesDeleteVerbOnlyForBuildOutput() async throws {
        let shop = try checkout("delete-verb")
        let top = shop.base.path
        let disk = DiskPageModel()
        disk.section = .folders
        disk.actions.checkouts = { [top] }
        disk.actions.live = { paths, done in done(Dictionary(uniqueKeysWithValues: paths.keys.map { ($0, DiskLiveFacts.quiet) })) }
        var requests: [DiskTrashRequest] = []
        disk.actions.delete = { request, _ in requests.append(request) }
        disk.scanFolder(top)
        let classed = await eventually { disk.items().contains { $0.path == shop.path("dist") && $0.diskClass == .build } }
        XCTAssertTrue(classed, "\(disk.items().map { ($0.name, $0.diskClass) })")
        func verb(_ relative: String) async -> ResourceVerb? {
            disk.selection = ["item:" + shop.path(relative)]
            _ = await eventually { disk.liveFacts[shop.path(relative)] != nil }
            return disk.verbs(for: disk.selection).first { $0.title == DiskPageModel.deleteTitle }
        }
        let deps = await verb("node_modules")
        XCTAssertTrue(deps?.unavailable?.contains("only with the network") == true, deps?.unavailable ?? "no verb")
        let source = await verb("src")
        XCTAssertTrue(source?.unavailable?.contains("Git tracks files") == true, source?.unavailable ?? "no verb")
        let found = await verb("dist")
        let build = try XCTUnwrap(found)
        XCTAssertNil(build.unavailable, build.unavailable ?? "")
        build.perform()
        let request = try XCTUnwrap(requests.last)
        XCTAssertEqual(request.review.map(\.item.path), [shop.path("dist")])
        XCTAssertEqual(request.review.first?.item.diskClass, .build)
        XCTAssertNotNil(request.review.first?.item.identity, "what it was at the scan, compared at the button")
        let row = try XCTUnwrap(request.review.first)
        disk.deleted(DiskReclaim.Deletion(deleted: [shop.path("dist")]), row: row)
        XCTAssertFalse(disk.items().contains { $0.path == shop.path("dist") })
        XCTAssertTrue(disk.said?.contains("deleted permanently") == true, disk.said ?? "")
    }

    // MARK: The safety review's fixes

    /// M1: a folder above the row swapped for a link between the checks
    /// and the move — the move would have resolved the path again and
    /// trashed the other folder. Refused; both folders stay.
    func testAParentSwappedForALinkBeforeTheMoveIsRefused() throws {
        let tree = try tree("swap-parent")
        let other = try self.tree("swap-parent-other")
        try tree.file("web/dist/app.js", bytes: 2_000)
        try other.file("dist/precious.js", bytes: 2_000)
        let path = tree.path("web/dist")
        let item = DiskReclaimItem(path: path, identity: DiskIdentity.read(path))
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: tree.base.path, rootDevice: nil, partial: false))
        let web = tree.path("web")
        let moved = tree.path("web-real")
        let target = other.base.path
        DiskReclaim.beforeMove = { _ in
            try? FileManager.default.moveItem(atPath: web, toPath: moved)
            try? FileManager.default.createSymbolicLink(atPath: web, withDestinationPath: target)
        }
        defer { DiskReclaim.beforeMove = nil }
        let outcome = DiskReclaim.run([item], context: context, live: [path: .quiet])
        XCTAssertEqual(outcome.moved, [], "\(outcome)")
        XCTAssertTrue(outcome.skipped.first?.why.contains("link now") == true || outcome.skipped.first?.why.contains("changed") == true, "\(outcome)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: other.path("dist/precious.js")), "the other folder never moves")
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("web-real/dist/app.js")), "nor the listed one, now elsewhere")
    }

    /// The same row with nothing swapped moves, by the descriptor, into the run's Trash.
    func testTheMoveGoesThroughTheHeldFolder() throws {
        let tree = try tree("held-parent")
        try tree.file("web/dist/app.js", bytes: 2_000)
        let path = tree.path("web/dist")
        let item = DiskReclaimItem(path: path, identity: DiskIdentity.read(path))
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: tree.base.path, rootDevice: nil, partial: false))
        let outcome = DiskReclaim.run([item], context: context, live: [path: .quiet])
        XCTAssertEqual(outcome.moved, [path], "\(outcome)")
        XCTAssertFalse(FileManager.default.fileExists(atPath: path))
        XCTAssertThrowsError(try DiskHeldFolder.open(tree.path("web") + "/../web"), "never a path with ..")
    }

    /// L2: a name with a newline, a tab or a bidi override is refused by
    /// disk_trash, and shown escaped wherever it is said.
    func testControlCharactersInANameAreRefusedAndEscaped() {
        for name in ["a\nb", "a\tb", "a\u{202E}b", "a\u{2028}b", "a\u{85}b", "a\u{200B}b"] {
            XCTAssertTrue(DiskAgentTrash.hasControls(name), name.debugDescription)
            XCTAssertFalse(DiskAgentTrash.shown(name).contains(where: { $0.isNewline }), name.debugDescription)
        }
        XCTAssertEqual(DiskAgentTrash.shown("a\nb"), "a\\u{A}b")
        XCTAssertEqual(DiskAgentTrash.shown("web/.next"), "web/.next")
        XCTAssertFalse(DiskAgentTrash.hasControls("café/ünï"))
        let row = DiskReviewRow(item: DiskReclaimItem(path: "/c/shop/x\n• src/ — fine", diskClass: .build, ruled: true, size: 10), checkout: "/c/shop", scanRoot: "/c/shop")
        let detail = DiskAgentTrash.detail(checkout: "/c/shop", rows: [row], frees: 10)
        XCTAssertFalse(detail.contains("\n• src/"), detail)
        XCTAssertTrue(detail.contains("x\\u{A}• src/"), detail)
    }

    func testDiskTrashRefusesAControlCharacterInAPath() async throws {
        let savedHost = DiskMCP.trashHost
        defer { DiskMCP.trashHost = savedHost }
        DiskMCP.trashHost = DiskMCP.TrashHost(checkouts: { [] }, live: { _ in [:] }, tabsOpen: { [] }, production: { _ in [] })
        do {
            _ = try await DiskMCP.trash(["paths": ["dist\n• src"]], pane: "p1", checkout: AppEnvironment.diskHome.path + "/x")
            XCTFail("refused")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("control or direction character"), error.message)
            XCTAssertFalse(error.message.contains("\n"), error.message)
        }
    }

    /// L3: `.GIT` is git's on a case-insensitive volume: the delete stops before it.
    func testARepositoryInAnyCaseStopsTheDelete() throws {
        let tree = try tree("delete-repo-case")
        try tree.file("target/vendor/.GIT/HEAD", bytes: 10)
        try tree.file("target/vendor/code.c", bytes: 10)
        let identity = try XCTUnwrap(DiskIdentity.read(tree.path("target")))
        let removal = DiskDelete.remove(tree.path("target"), identity: identity)
        XCTAssertFalse(removal.complete)
        XCTAssertTrue(removal.why?.contains("git repository") == true, removal.why ?? "")
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("target/vendor/code.c")))
        XCTAssertTrue(DiskHeldFolder.isGit(".Git") && !DiskHeldFolder.isGit(".github"))
        XCTAssertTrue(DiskReclaimCheck.stateRefusal(name: ".SSH", parent: "/x") != nil)
    }

    /// The re-review's case: the parent swapped after the held folder's
    /// checks, just before the Trash resolves the path again — what landed
    /// isn't the row: put back, said, the batch stopped.
    func testAParentSwappedWhileItMovesIsPutBack() throws {
        let tree = try tree("swap-mid-move")
        let other = try self.tree("swap-mid-move-other")
        try tree.file("web/dist/app.js", bytes: 2_000)
        try tree.file("web/build/b.js", bytes: 2_000)
        try other.file("dist/precious.js", bytes: 2_000)
        let path = tree.path("web/dist")
        let item = DiskReclaimItem(path: path, identity: DiskIdentity.read(path))
        let next = DiskReclaimItem(path: tree.path("web/build"), identity: DiskIdentity.read(tree.path("web/build")))
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: tree.base.path, rootDevice: nil, partial: false))
        let web = tree.path("web")
        let moved = tree.path("web-real")
        let target = other.base.path
        DiskReclaim.beforeTrash = { _ in
            try? FileManager.default.moveItem(atPath: web, toPath: moved)
            try? FileManager.default.createSymbolicLink(atPath: web, withDestinationPath: target)
        }
        defer { DiskReclaim.beforeTrash = nil }
        let outcome = DiskReclaim.run([item, next], context: context, live: [path: .quiet, next.path: .quiet])
        XCTAssertEqual(outcome.moved, [], "\(outcome)")
        XCTAssertTrue(outcome.changedWhileMoving)
        XCTAssertTrue(outcome.skipped.first?.why.contains("put back") == true, "\(outcome)")
        XCTAssertTrue(outcome.skipped.last?.why.contains("batch stopped") == true, "\(outcome)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: other.path("dist/precious.js")), "the other folder is back where it was")
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("web-real/dist/app.js")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: tree.path("web-real/build/b.js")), "the rest of the batch untouched")
        let trashed = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        XCTAssertFalse(trashed.contains { $0.hasPrefix("dist") && FileManager.default.fileExists(atPath: AppEnvironment.diskTrashDirectory.appendingPathComponent($0 + "/precious.js").path) })
    }

    /// An execute-only folder (0711) on the way to a row is searched, not read: still moved.
    func testAnExecuteOnlyFolderAboveIsOpened() throws {
        let tree = try tree("search-only")
        try tree.file("locked/web/dist/app.js", bytes: 2_000)
        let path = tree.path("locked/web/dist")
        let item = DiskReclaimItem(path: path, identity: DiskIdentity.read(path))
        chmod(tree.path("locked"), 0o711)
        lockedFolders.append(tree.path("locked"))
        let context = DiskReclaimContext(home: AppEnvironment.diskHome.path, checkouts: [], source: .folders(root: tree.base.path, rootDevice: nil, partial: false))
        let outcome = DiskReclaim.run([item], context: context, live: [path: .quiet])
        XCTAssertEqual(outcome.moved, [path], "\(outcome)")
    }

    /// disk_trash: the swap seen mid-move refuses the pane for the session,
    /// even under Always Allow-like grants — no question, no second try.
    func testDiskTrashRefusesAPaneAfterAFolderChangedWhileMoving() async throws {
        let shop = try checkout("agent-trash-swap")
        let decoy = try tree("agent-trash-swap-decoy")
        try decoy.file(".build/decoy.bin", bytes: 1_000)
        let top = DiskCensus.standard(shop.base.path)
        let savedScene = DiskMCP.scene
        let savedCensus = DiskMCP.census
        let savedHost = DiskMCP.trashHost
        let base = shop.base.path
        let real = base + "-real"
        defer {
            DiskReclaim.beforeTrash = nil
            if (try? FileManager.default.destinationOfSymbolicLink(atPath: base)) != nil {
                try? FileManager.default.removeItem(atPath: base)
                try? FileManager.default.moveItem(atPath: real, toPath: base)
            }
            DiskMCP.resetForTesting()
            DiskMCP.scene = savedScene
            DiskMCP.census = savedCensus
            DiskMCP.trashHost = savedHost
        }
        DiskMCP.census = DiskCensus()
        DiskMCP.scene = { _ in DiskMCP.Scene(checkout: top, tabNote: nil, known: [DiskKnownCheckout(path: top, repository: top, branch: "main", isMain: true)]) }
        DiskMCP.trashHost = DiskMCP.TrashHost(
            checkouts: { [top] }, live: { paths in Dictionary(uniqueKeysWithValues: paths.keys.map { ($0, DiskLiveFacts.quiet) }) }, tabsOpen: { [] },
            production: { _ in [] })
        AgentToolGate.shared.reset()
        var asked = 0
        AgentToolGate.shared.ask = { _ in
            asked += 1
            return AgentToolGate.allowSession
        }
        func text(_ result: [String: Any]) -> String { ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }
        let decoyPath = decoy.base.path
        DiskReclaim.beforeTrash = { _ in
            try? FileManager.default.moveItem(atPath: base, toPath: real)
            try? FileManager.default.createSymbolicLink(atPath: base, withDestinationPath: decoyPath)
        }
        let first = try await DiskMCP.call("disk_trash", ["paths": [".build"]], pane: "p9")
        XCTAssertEqual(first["isError"] as? Bool, true, text(first))
        XCTAssertTrue(text(first).contains("put back"), text(first))
        XCTAssertTrue(FileManager.default.fileExists(atPath: decoy.path(".build/decoy.bin")), "the decoy is back")
        XCTAssertTrue(FileManager.default.fileExists(atPath: real + "/.build/debug/app"), "the checked folder untouched")
        DiskReclaim.beforeTrash = nil
        try FileManager.default.removeItem(atPath: base)
        try FileManager.default.moveItem(atPath: real, toPath: base)
        let asks = asked
        DiskMCP.lastAsked = [:]
        let again = try await DiskMCP.call("disk_trash", ["paths": [".build"]], pane: "p9")
        XCTAssertEqual(again["isError"] as? Bool, true)
        XCTAssertTrue(text(again).contains("takes no more of these from this pane"), text(again))
        XCTAssertEqual(asked, asks, "not asked: refused first")
        XCTAssertTrue(FileManager.default.fileExists(atPath: shop.path(".build/debug/app")))
    }
}
