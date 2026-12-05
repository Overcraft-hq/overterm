import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// MCP-G13: what an agent opens in front of the person — only its own
/// checkout's files, refs that are refs, beside the terminal only where the
/// person already looks and nothing of theirs moves, else an offer; six a
/// minute a pane; the card in Overterm's words.
@MainActor
final class AgentShowTests: XCTestCase {
    private var folder: URL!
    private var checkout: String!

    override func setUp() async throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-show-\(UUID().uuidString)")
        let repo = base.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo.appendingPathComponent("Sources"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: repo.appendingPathComponent(".git"), withIntermediateDirectories: true)
        try "let a = 1\n".write(to: repo.appendingPathComponent("Sources/app.swift"), atomically: true, encoding: .utf8)
        try "[core]\n".write(to: repo.appendingPathComponent(".git/config"), atomically: true, encoding: .utf8)
        try "secret\n".write(to: base.appendingPathComponent("outside.txt"), atomically: true, encoding: .utf8)
        try FileManager.default.createSymbolicLink(atPath: repo.appendingPathComponent("out").path, withDestinationPath: base.appendingPathComponent("outside.txt").path)
        try FileManager.default.createSymbolicLink(atPath: repo.appendingPathComponent("inside").path, withDestinationPath: "Sources/app.swift")
        folder = base
        checkout = AgentShowMCP.real(repo.path)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
        AgentShowMCP.rate = AgentShow.Rate()
    }

    private func refused(_ path: String) -> String? {
        if case .failure(let refusal) = AgentShowMCP.resolve(path, checkout: checkout) { return refusal.message }
        return nil
    }

    func testOnlyTheCheckoutsOwnFilesOpen() throws {
        guard case .success(let file) = AgentShowMCP.resolve("Sources/app.swift", checkout: checkout) else { return XCTFail("a file of the checkout") }
        XCTAssertEqual(file.relative, "Sources/app.swift")
        XCTAssertEqual(file.path, checkout + "/Sources/app.swift")
        // Absolute inside it, and a symlink that stays inside.
        guard case .success(let absolute) = AgentShowMCP.resolve(checkout + "/Sources/app.swift", checkout: checkout) else { return XCTFail() }
        XCTAssertEqual(absolute.relative, "Sources/app.swift")
        guard case .success(let linked) = AgentShowMCP.resolve("inside", checkout: checkout) else { return XCTFail("a link inside") }
        XCTAssertEqual(linked.relative, "Sources/app.swift")

        XCTAssertTrue(refused("out")?.contains("outside your checkout") == true, "a symlink out")
        XCTAssertTrue(refused("../outside.txt")?.contains("outside your checkout") == true, ".. out")
        XCTAssertTrue(refused(folder.appendingPathComponent("outside.txt").path)?.contains("outside your checkout") == true)
        XCTAssertNotNil(refused("/etc/hosts"))
        XCTAssertNotNil(refused("~/.ssh/id_rsa"))
        XCTAssertNotNil(refused(".git/config"), "git's own files")
        XCTAssertNotNil(refused("Sources"), "a folder")
        XCTAssertNotNil(refused("Sources/missing.swift"))
        XCTAssertNotNil(refused(""))
        XCTAssertNotNil(refused("Sources/app.swift\u{0}"))
        XCTAssertNotNil(refused("Sources/\napp.swift"))
        XCTAssertNotNil(refused(String(repeating: "a/", count: 600)))
        XCTAssertNotNil(refused("."), "the checkout itself")
    }

    func testTheCheckIsPureOverItsRealpath() {
        // A stand-in disk: the checkout's top resolves elsewhere, a link inside leads out.
        let disk = ["/w/repo": "/real/repo", "/w/repo/a.txt": "/real/repo/a.txt", "/w/repo/link": "/real/other/b.txt", "/w/repo/sub": "/real/repo-sub/x"]
        func resolve(_ path: String) -> Result<(path: String, relative: String), AgentShow.Refusal> {
            AgentShow.resolve(path, checkout: "/w/repo", realpath: { disk[$0] }, isFile: { _ in true })
        }
        guard case .success(let file) = resolve("a.txt") else { return XCTFail() }
        XCTAssertEqual(file.path, "/real/repo/a.txt")
        if case .success = resolve("link") { XCTFail("a link out") }
        // A sibling whose name starts like the checkout's is not inside it.
        if case .success = resolve("sub") { XCTFail("/real/repo-sub is not /real/repo") }
    }

    func testLines() {
        XCTAssertEqual(try AgentShow.line(nil).get(), nil)
        XCTAssertEqual(try AgentShow.line(120).get(), 120)
        for bad: Any in [0, -3, "12", 3.5, AgentShow.maxLine + 1] {
            if case .success = AgentShow.line(bad) { XCTFail("\(bad) taken") }
        }
    }

    func testReviewsAskOnlyForRefs() {
        XCTAssertEqual(try AgentShow.reviewAsk([:]).get(), .branch)
        XCTAssertEqual(try AgentShow.reviewAsk(["kind": "uncommitted"]).get(), .uncommitted)
        XCTAssertEqual(try AgentShow.reviewAsk(["kind": "range", "base": "main"]).get(), .range(base: "main", head: "HEAD"))
        XCTAssertEqual(try AgentShow.reviewAsk(["kind": "range", "base": "origin/main", "head": "HEAD~2"]).get(), .range(base: "origin/main", head: "HEAD~2"))
        XCTAssertEqual(try AgentShow.reviewAsk(["kind": "pull_request", "number": 42]).get(), .pullRequest(42))
        for bad: [String: Any] in [
            ["kind": "merge"], ["kind": "range"], ["kind": "range", "base": "--output=/tmp/x"], ["kind": "range", "base": "main..evil"],
            ["kind": "range", "base": "main", "head": "a b"], ["kind": "range", "base": "main:path"], ["kind": "pull_request"],
            ["kind": "pull_request", "number": 0],
        ] {
            if case .success = AgentShow.reviewAsk(bad) { XCTFail("\(bad) taken") }
        }
        XCTAssertTrue(AgentShow.isRef("feat/review"))
        XCTAssertTrue(AgentShow.isRef("v1.6.9"))
        XCTAssertFalse(AgentShow.isRef("-n"))
        XCTAssertFalse(AgentShow.isRef(""))
        XCTAssertFalse(AgentShow.isRef("$(rm)"))
    }

    func testBesideOnlyWhereThePersonAlreadyLooks() {
        let file = AgentShow.Target.file(path: "/r/a.swift", relative: "a.swift", line: 3)
        let review = AgentShow.Target.review(.uncommitted(branch: nil))
        let looking = AgentShow.Scene(windowInFront: true, tabShown: true, pageOver: false, typingInEditor: false)
        XCTAssertEqual(AgentShow.placement(file, in: looking), .beside)
        XCTAssertEqual(AgentShow.placement(review, in: looking), .beside)
        var scene = looking
        scene.windowInFront = false
        XCTAssertEqual(AgentShow.placement(file, in: scene), .offer, "another app or window in front")
        XCTAssertEqual(AgentShow.placement(review, in: scene), .offer)
        scene = looking
        scene.tabShown = false
        XCTAssertEqual(AgentShow.placement(file, in: scene), .offer, "the person busy in another tab")
        XCTAssertEqual(AgentShow.placement(review, in: scene), .offer)
        scene = looking
        scene.pageOver = true
        XCTAssertEqual(AgentShow.placement(file, in: scene), .offer, "a page over the body")
        scene = looking
        scene.typingInEditor = true
        XCTAssertEqual(AgentShow.placement(file, in: scene), .offer, "a file would change what is under their typing")
        XCTAssertEqual(AgentShow.placement(review, in: scene), .beside, "a review tab in the strip moves nothing")
    }

    func testSixAMinuteAPane() {
        var rate = AgentShow.Rate()
        let start = Date(timeIntervalSince1970: 1_000_000)
        for index in 0..<AgentShow.Rate.limit { XCTAssertTrue(rate.take(pane: "a", now: start.addingTimeInterval(Double(index)))) }
        XCTAssertFalse(rate.take(pane: "a", now: start.addingTimeInterval(10)))
        XCTAssertTrue(rate.take(pane: "b", now: start.addingTimeInterval(10)), "each pane its own")
        XCTAssertTrue(rate.take(pane: "a", now: start.addingTimeInterval(60.5)), "the oldest gone after a minute")
        XCTAssertFalse(rate.take(pane: "a", now: start.addingTimeInterval(60.6)))
    }

    func testTheCardIsOverterms() {
        let show = AgentShow(target: .file(path: "/r/repo/Sources/a.swift", relative: "Sources/a.swift", line: 12), checkout: "/r/repo")
        XCTAssertEqual(show.title, "An agent wants to show you a file")
        XCTAssertEqual(show.detail, "Sources/a.swift, line 12 in repo")
        XCTAssertEqual(show.button, "Open File")
        let review = AgentShow(target: .review(.range(base: "main", head: "HEAD")), checkout: "/r/repo")
        XCTAssertEqual(review.button, "Open Review")
        XCTAssertTrue(review.detail.hasSuffix("in repo"))
    }

    func testOffInSettingsTheToolsGo() throws {
        let dir = folder.appendingPathComponent("settings")
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let listed = BrowserMCP.offered(in: settings).compactMap { $0["name"] as? String }
        XCTAssertTrue(AgentShowMCP.names.allSatisfy(listed.contains), "on by default")
        settings.set("agents.openInFront", .bool(false))
        let off = BrowserMCP.offered(in: settings).compactMap { $0["name"] as? String }
        XCTAssertTrue(AgentShowMCP.names.allSatisfy { !off.contains($0) })
        XCTAssertTrue(SettingsSchema.heldKeys.contains("agents.openInFront"))
    }

    func testAPaneNoWindowHasGetsNothing() async throws {
        let answer = try await AgentShowMCP.call("ui_open_file", ["path": "Sources/app.swift"], pane: "no-such-pane")
        XCTAssertEqual(answer["isError"] as? Bool, true)
    }
}
