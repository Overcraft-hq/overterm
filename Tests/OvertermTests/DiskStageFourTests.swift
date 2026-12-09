import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDisk
@testable import OvertermShell

/// Disk's stage 4 (docs/design/disk/analysis.md, 6.5, 6.9, 8): agents'
/// `disk_` reads, the failed command's mark and the crossing's notice.
@MainActor
final class DiskStageFourTests: XCTestCase {
    // MARK: DiskAgentText

    func testFreeSaysTheVolumeTheLineAndTheTabsNote() {
        let space = DiskSpace(free: 180_000_000, total: 494_000_000_000, plain: 150_000_000)
        let text = DiskAgentText.free(volume: "Macintosh HD", space: space, thresholdGB: 10, tabNote: "disk full — 180 MB available")
        XCTAssertTrue(text.contains("180 MB available of 494 GB"), text)
        XCTAssertTrue(text.contains("Under half the low-space line (10 GB)"), text)
        XCTAssertTrue(text.contains("This tab: disk full — 180 MB available"), text)
        XCTAssertTrue(text.hasSuffix(DiskAgentText.readOnly), "every answer says nothing was removed")
        let roomy = DiskAgentText.free(volume: nil, space: DiskSpace(free: 80_000_000_000, total: 494_000_000_000), thresholdGB: 10, tabNote: nil)
        XCTAssertTrue(roomy.contains("Above the low-space line"), roomy)
        XCTAssertTrue(roomy.contains("no command here has failed"), roomy)
    }

    func testCheckoutListsClassesLargestFirstRelativeOnly() {
        let checkout = DiskAgentText.Checkout(
            name: "signalbox", size: 14_200_000_000, frees: 9_800_000_000, partial: false, source: 210_000_000, other: 0,
            folders: [
                .init(relative: "web/.next", diskClass: .build, bytes: 1_400_000_000),
                .init(relative: "target", diskClass: .build, bytes: 6_100_000_000),
                .init(relative: "node_modules", diskClass: .dependencies, bytes: 3_900_000_000, frees: 600_000_000),
                .init(relative: "web/node_modules", diskClass: .dependencies, bytes: 1_000_000_000),
            ])
        let text = DiskAgentText.checkout(checkout, name: "signalbox")
        XCTAssertTrue(text.hasPrefix("signalbox: 14.2 GB, removing it all frees about 9.8 GB."), text)
        let build = try? XCTUnwrap(text.split(separator: "\n").first { $0.hasPrefix("Build output") })
        XCTAssertEqual(build.map(String.init), "Build output (a build makes it again): target/ 6.1 GB; web/.next/ 1.4 GB")
        XCTAssertTrue(text.contains("node_modules/ 3.9 GB — frees about 600 MB, the rest is shared"), text)
        XCTAssertFalse(text.contains("/Users"), "never an absolute path")
        let narrowed = DiskAgentText.checkout(checkout, name: "signalbox", scope: "web/", limit: 1)
        XCTAssertTrue(narrowed.contains("Only what is inside web/:"), narrowed)
        XCTAssertTrue(narrowed.contains("web/.next/") && !narrowed.contains("target/"), narrowed)
        XCTAssertFalse(narrowed.contains("web/node_modules/"), "the limit holds across classes")
        let measuring = DiskAgentText.checkout(nil, name: "signalbox")
        XCTAssertTrue(measuring.contains("still being measured"), measuring)
    }

    func testAPathOutsideTheCheckoutIsRefused() {
        XCTAssertEqual(DiskAgentText.relative("./web/"), "web")
        XCTAssertEqual(DiskAgentText.relative("/web/.next"), "web/.next")
        XCTAssertEqual(DiskAgentText.relative("."), "")
        XCTAssertNil(DiskAgentText.relative("../other"))
        XCTAssertNil(DiskAgentText.relative("web/../../etc"))
        XCTAssertNil(DiskAgentText.relative("~/Library"))
    }

    func testWorktreesNameOnlyAndTotals() {
        let now = Date()
        let text = DiskAgentText.worktrees(
            repository: "signalbox",
            [
                .init(name: "main", isMain: true, size: 14_200_000_000, frees: 9_800_000_000, used: now, tabOpen: true),
                .init(name: "feat/x", isMain: false, isYours: true, size: 3_000_000_000, used: now.addingTimeInterval(-3 * 86_400), merged: "merged into main", agent: "Claude"),
                .init(name: "old", isMain: false),
            ], now: now)
        XCTAssertTrue(text.contains("main (main checkout): 14.2 GB, frees about 9.8 GB, used today, a tab is open in it"), text)
        XCTAssertTrue(text.contains("feat/x (yours, made by Claude): 3 GB, used 3 d ago, merged (merged into main), no tab open"), text)
        XCTAssertTrue(text.contains("old: not measured yet"), text)
    }

    func testAnswersAreMaskedAndBounded() {
        let token = "ghp_" + String(repeating: "a", count: 36)
        let text = DiskAgentText.checkout(
            DiskAgentText.Checkout(name: "repo", size: 1, frees: 1, partial: false, folders: [.init(relative: token, diskClass: .build, bytes: 1)]), name: "repo")
        XCTAssertFalse(text.contains(token), "a token's shape is masked")
        let long = DiskAgentText.scrub(String(repeating: "x", count: 20_000))
        XCTAssertLessThan(long.count, DiskAgentText.limit + 100)
    }

    // MARK: DiskFailure

    func testAFailureIsTheDisksOnlyWhenTheFigureOrTheScreenSaysSo() {
        var read = 0
        let screen = { () -> String? in
            read += 1
            return "npm ERR! ENOSPC: no space left on device, write"
        }
        XCTAssertFalse(DiskFailure.caused(exit: 0, available: 1, screen: screen), "a success never")
        XCTAssertFalse(DiskFailure.caused(exit: nil, available: 1, screen: screen), "no exit code, nothing said")
        XCTAssertEqual(read, 0, "the screen read only on a failure")
        XCTAssertTrue(DiskFailure.caused(exit: 1, available: 500_000_000, screen: screen))
        XCTAssertEqual(read, 0, "under 1 GB: the figure alone says it")
        XCTAssertTrue(DiskFailure.caused(exit: 1, available: 50_000_000_000, screen: screen))
        XCTAssertEqual(read, 1)
        XCTAssertFalse(DiskFailure.caused(exit: 2, available: 50_000_000_000, screen: { "error: tests failed" }))
        XCTAssertTrue(DiskFailure.says("OSError: [Errno 28] No space left on device"))
        XCTAssertTrue(DiskFailure.says("write failed, errno 28"))
        let tall = "$ npm ci\nnpm ERR! ENOSPC\n" + String(repeating: String(repeating: " ", count: 80) + "\n", count: 60)
        XCTAssertTrue(DiskFailure.says(tall), "a screen's blank rows below the output don't push it out")
        XCTAssertTrue(DiskFailure.says("No space left on device\n" + String(repeating: "\u{0}\u{0}\n", count: 60)), "nor rows of NULs")
        XCTAssertEqual(DiskFailure.label(available: 180_000_000), "disk full — 180 MB")
        XCTAssertEqual(DiskFailure.note(available: 180_000_000), "disk full — 180 MB available")
    }

    func testTheLabelGoesOnlyWithRoomAgain() {
        let full = DiskPaneMarks.Mark(label: "disk full — 180 MB", volume: "home", available: 180_000_000)
        XCTAssertFalse(full.roomy(free: 5_000_000_000, lineGB: 10), "under the line")
        XCTAssertTrue(full.roomy(free: 12_000_000_000, lineGB: 10))
        let quota = DiskPaneMarks.Mark(label: "disk full — 40 GB", volume: "home", available: 40_000_000_000)
        XCTAssertFalse(quota.roomy(free: 40_000_000_000, lineGB: 10), "room already when it failed: not until it grows")
        XCTAssertTrue(quota.roomy(free: 41_500_000_000, lineGB: 10))
    }

    func testOneNoticeACrossing() {
        var crossings = DiskLowCrossings()
        XCTAssertFalse(crossings.update("home", level: .ok))
        XCTAssertTrue(crossings.update("home", level: .low), "went under: told")
        XCTAssertFalse(crossings.update("home", level: .critical), "still under: not again")
        XCTAssertFalse(crossings.update("home", level: .ok))
        XCTAssertTrue(crossings.update("home", level: .low), "under again after being above: told again")
        XCTAssertTrue(crossings.update("device:7", level: .low), "another volume is its own")
    }

    // MARK: The tab's mark

    func testTheDiskMarksATabAndGoesWhenThereIsRoom() {
        var activity = TabActivity()
        XCTAssertFalse(activity.diskFull("disk full — 180 MB available", visible: true), "a tab in front isn't marked")
        XCTAssertTrue(activity.diskFull("disk full — 180 MB available", visible: false))
        XCTAssertEqual(activity.mark, .failed)
        XCTAssertTrue(activity.fromDisk)
        XCTAssertFalse(activity.diskFull("disk full — 120 MB available", visible: false), "a newer figure, said quietly")
        XCTAssertEqual(activity.note, "disk full — 120 MB available")
        XCTAssertTrue(activity.diskRecovered())
        XCTAssertEqual(activity.mark, .none)
        XCTAssertFalse(activity.fromDisk)
        // Something else marked it since: the disk's room takes nothing off.
        activity.diskFull("disk full — 180 MB available", visible: false)
        _ = activity.budgetPassed("Over today's budget")
        XCTAssertFalse(activity.fromDisk)
        XCTAssertFalse(activity.diskRecovered())
        XCTAssertNotEqual(activity.mark, .none)
    }

    // MARK: DiskMCP

    func testTheToolsAreReadOnlyAndBehindTheirSetting() {
        for name in DiskMCP.reads {
            XCTAssertTrue(MCPToolAnnotations.hints(for: name).readOnly, name)
            XCTAssertFalse(MCPToolAnnotations.hints(for: name).destructive, name)
            XCTAssertTrue(DiskMCP.handles(name))
        }
        XCTAssertEqual(Set(DiskMCP.tools.compactMap { $0["name"] as? String }), Set(DiskMCP.names))
        // Stage 6: one write, to the Trash, asked; nothing that cleans or deletes.
        XCTAssertEqual(Set(DiskMCP.names).subtracting(DiskMCP.reads), ["disk_trash"])
        XCTAssertFalse(DiskMCP.names.contains { $0.contains("delete") || $0.contains("clean") })
        XCTAssertTrue(SettingsSchema.heldKeys.contains("disk.agentAccess"))
        XCTAssertTrue(AgentToolsSummary.keys.contains("disk.agentAccess"))
    }

    func testACallOutsideItsCheckoutOrFromNoPaneGetsNothing() async throws {
        let saved = DiskMCP.scene
        defer { DiskMCP.scene = saved }
        DiskMCP.scene = { _ in nil }
        do {
            _ = try await DiskMCP.call("disk_checkout", ["path": "../elsewhere"], pane: "p1")
            XCTFail("a path outside is refused")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("never .."), error.message)
        }
        do {
            _ = try await DiskMCP.call("disk_checkout", ["limit": 500], pane: "p1")
            XCTFail("a limit over 100 is refused")
        } catch is BrowserMCP.ToolError {}
        let none = try await DiskMCP.call("disk_free", [:], pane: "p1")
        XCTAssertEqual(none["isError"] as? Bool, true, "a pane no window has gets nothing")
    }

    func testDiskCheckoutReadsTheCensusRelativeToTheCheckout() async throws {
        let tree = try DiskTreeBuilder("agents-checkout")
        try tree.file("src/main.swift", bytes: 2_000)
        try tree.file(".build/debug/app", bytes: 1_200_000)
        try tree.file("node_modules/pkg/index.js", bytes: 900_000)
        try tree.file(".gitignore", bytes: 0)
        try tree.file("Package.swift", bytes: 100)
        try tree.file("package.json", bytes: 10)
        try ".build\nnode_modules\n".write(toFile: tree.path(".gitignore"), atomically: true, encoding: .utf8)
        func git(_ arguments: [String]) throws { _ = try Git.runBlocking(Git.executable, arguments, in: tree.base, success: [0], timeout: 20) }
        try git(["init", "-q", "-b", "main"])
        try git(["-c", "user.email=t@t", "-c", "user.name=t", "add", "src", ".gitignore", "Package.swift", "package.json"])
        try git(["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "init"])
        let top = DiskCensus.standard(tree.base.path)
        let savedScene = DiskMCP.scene
        let savedCensus = DiskMCP.census
        defer {
            DiskMCP.resetForTesting()
            DiskMCP.scene = savedScene
            DiskMCP.census = savedCensus
        }
        DiskMCP.census = DiskCensus()
        DiskMCP.scene = { _ in DiskMCP.Scene(checkout: top, tabNote: nil, known: [DiskKnownCheckout(path: top, repository: top, branch: "main", isMain: true)]) }
        let answer = try await DiskMCP.call("disk_checkout", [:], pane: "p1")
        let text = try XCTUnwrap(((answer["content"] as? [[String: Any]])?.first?["text"]) as? String)
        XCTAssertTrue(text.contains(".build/"), text)
        XCTAssertFalse(text.contains(tree.base.path), "no absolute path: \(text)")
        XCTAssertFalse(text.contains(NSUserName()), "never the home's name")
        let worktrees = try await DiskMCP.call("disk_worktrees", [:], pane: "p1")
        let listed = try XCTUnwrap(((worktrees["content"] as? [[String: Any]])?.first?["text"]) as? String)
        XCTAssertTrue(listed.contains("main (main checkout, yours)"), listed)
        XCTAssertFalse(listed.contains(tree.base.path), listed)
    }

    // MARK: Agents section

    func testTheAgentsSectionListsTranscriptsByCheckoutAndOffersNoClean() throws {
        let base = AppEnvironment.diskHome.appendingPathComponent("agents-\(UUID().uuidString)")
        let projects = base.appendingPathComponent("claude-projects")
        let sessions = base.appendingPathComponent("codex-sessions")
        let checkout = "/tmp/work/signalbox"
        let folder = ClaudeUsageReader.projectFolder(for: checkout)
        try FileManager.default.createDirectory(at: projects.appendingPathComponent(folder), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: projects.appendingPathComponent("-tmp-elsewhere"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: sessions.appendingPathComponent("2026/11"), withIntermediateDirectories: true)
        let known = [
            DiskKnownCheckout(path: checkout, repository: checkout, branch: "main", isMain: true),
            DiskKnownCheckout(path: checkout + "/.claude/worktrees/fix", repository: checkout, branch: "fix", isMain: false),
        ]
        let entries = DiskPageModel.agentCatalog(claudeProjects: projects, codexSessions: sessions, known: known)
        let names = entries.map(\.name)
        XCTAssertTrue(names.contains("Claude Code · signalbox · main"), "\(names)")
        XCTAssertTrue(names.contains("Claude Code · -tmp-elsewhere"), "\(names)")
        XCTAssertTrue(names.contains("Codex · 2026-11"), "\(names)")
        XCTAssertTrue(names.contains("Claude's worktree · signalbox · fix"), "\(names)")
        for entry in entries { XCTAssertFalse(entry.clean.cleans, "\(entry.name): read only, no cleaning verb") }
        XCTAssertEqual(entries.first { $0.name.hasPrefix("Claude Code") }?.clean, .none(DiskPageModel.claudeRetention))
    }
}
