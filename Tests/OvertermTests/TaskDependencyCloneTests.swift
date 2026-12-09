import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore

/// New Task's Clone Dependencies (docs/design/disk/analysis.md, stage 6;
/// `TaskDependencyClone`): APFS clones of folders a rule calls
/// Dependencies that git ignores in both checkouts — never a copy, never
/// over a folder, never across volumes. Temporary folders and the test's
/// own repositories only.
final class TaskDependencyCloneTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-clone-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    // MARK: Clone Dependencies

    private func git(_ arguments: [String], in directory: URL) throws {
        _ = try Git.runBlocking(Git.executable, ["-c", "user.email=t@t", "-c", "user.name=t"] + arguments, in: directory, success: [0], timeout: 20)
    }

    /// A repository with package.json, node_modules ignored and filled,
    /// dist ignored too (Build output: never cloned), and a worktree.
    private func repository(ignore: String = "node_modules\ndist\n") throws -> (repo: URL, worktree: URL) {
        let repo = folder.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo.appendingPathComponent("node_modules/pkg"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: repo.appendingPathComponent("dist"), withIntermediateDirectories: true)
        try Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
        try ignore.write(to: repo.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        try Data(repeating: 7, count: 300_000).write(to: repo.appendingPathComponent("node_modules/pkg/index.js"))
        try Data(repeating: 1, count: 1_000).write(to: repo.appendingPathComponent("dist/out.js"))
        try git(["init", "-q", "-b", "main"], in: repo)
        try git(["add", "."], in: repo)
        try git(["commit", "-q", "-m", "init"], in: repo)
        let worktree = folder.appendingPathComponent("repo-wt")
        try git(["worktree", "add", "-q", "-b", "feature", worktree.path], in: repo)
        return (repo, worktree)
    }

    func testDependenciesAreClonedNeverCopied() throws {
        let (repo, worktree) = try repository()
        guard TaskDependencyClone.volume(of: worktree.path)?.clones == true else { throw XCTSkip("the temporary volume can't clone") }
        let report = TaskDependencyClone.clone(from: repo, into: worktree)
        XCTAssertEqual(report.cloned, ["node_modules"], "\(report)")
        XCTAssertEqual(report.refused, [], "dist is Build output: not this feature's, not mentioned")
        let source = repo.appendingPathComponent("node_modules/pkg/index.js")
        let clone = worktree.appendingPathComponent("node_modules/pkg/index.js")
        XCTAssertEqual(try Data(contentsOf: clone), try Data(contentsOf: source))
        let keys: Set<URLResourceKey> = [.fileContentIdentifierKey, .mayShareFileContentKey]
        let a = try source.resourceValues(forKeys: keys)
        let b = try clone.resourceValues(forKeys: keys)
        XCTAssertEqual(b.mayShareFileContent, true, "a clone shares its blocks")
        XCTAssertEqual(a.fileContentIdentifier, b.fileContentIdentifier, "the same content: cloned, not copied")
        XCTAssertFalse(FileManager.default.fileExists(atPath: worktree.appendingPathComponent("dist").path))
        let left = try FileManager.default.contentsOfDirectory(atPath: worktree.path).filter { $0.contains("overterm-clone") }
        XCTAssertEqual(left, [], "no staging folder left")
    }

    func testAFolderTheWorktreeHasIsNeverOverwritten() throws {
        let (repo, worktree) = try repository()
        guard TaskDependencyClone.volume(of: worktree.path)?.clones == true else { throw XCTSkip("the temporary volume can't clone") }
        try FileManager.default.createDirectory(at: worktree.appendingPathComponent("node_modules"), withIntermediateDirectories: true)
        try Data("mine".utf8).write(to: worktree.appendingPathComponent("node_modules/mine.txt"))
        let report = TaskDependencyClone.clone(from: repo, into: worktree)
        XCTAssertEqual(report.cloned, [])
        XCTAssertEqual(report.refused.map(\.path), ["node_modules"])
        XCTAssertTrue(report.refused.first?.why.contains("already has it") == true, "\(report)")
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: worktree.appendingPathComponent("node_modules").path), ["mine.txt"], "left as it is")
        // And the clone itself refuses a target that is there.
        XCTAssertNotNil(TaskDependencyClone.cloneFolder(repo.appendingPathComponent("node_modules").path, to: worktree.appendingPathComponent("node_modules").path))
    }

    func testAFolderTheWorktreeDoesntIgnoreIsRefused() throws {
        let (repo, worktree) = try repository()
        // The new branch stops ignoring node_modules.
        try "dist\n".write(to: worktree.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        let report = TaskDependencyClone.clone(from: repo, into: worktree)
        XCTAssertEqual(report.cloned, [])
        XCTAssertEqual(report.refused, [.init(path: "node_modules", why: "git doesn't ignore it in the new worktree")])
        XCTAssertFalse(FileManager.default.fileExists(atPath: worktree.appendingPathComponent("node_modules").path))
    }

    func testAnotherVolumeOrOneThatCantCloneIsRefusedCleanly() {
        let apfs = TaskDependencyClone.Volume(device: 1, clones: true)
        XCTAssertNil(TaskDependencyClone.refusal(ignoredInWorktree: true, targetExists: false, parentInside: true, sourceVolume: apfs, targetVolume: apfs))
        XCTAssertEqual(
            TaskDependencyClone.refusal(
                ignoredInWorktree: true, targetExists: false, parentInside: true, sourceVolume: apfs, targetVolume: .init(device: 2, clones: true)),
            "the new worktree is on another volume: a clone can't cross volumes, and nothing is copied")
        let hfs = TaskDependencyClone.Volume(device: 1, clones: false)
        XCTAssertEqual(
            TaskDependencyClone.refusal(ignoredInWorktree: true, targetExists: false, parentInside: true, sourceVolume: hfs, targetVolume: hfs),
            "the volume can't clone (not APFS): nothing is copied")
        XCTAssertNotNil(TaskDependencyClone.refusal(ignoredInWorktree: true, targetExists: false, parentInside: true, sourceVolume: nil, targetVolume: apfs))
        XCTAssertNotNil(TaskDependencyClone.refusal(ignoredInWorktree: true, targetExists: false, parentInside: false, sourceVolume: apfs, targetVolume: apfs))
    }

    func testAWorldOnAnotherVolumeClonesNothing() throws {
        let (repo, worktree) = try repository()
        var world = TaskDependencyClone.World.live
        world.volume = { path in TaskDependencyClone.Volume(device: path.contains("repo-wt") ? 2 : 1, clones: true) }
        let report = TaskDependencyClone.clone(from: repo, into: worktree, world: world)
        XCTAssertEqual(report.cloned, [])
        XCTAssertEqual(report.refused.map(\.path), ["node_modules"])
        XCTAssertFalse(FileManager.default.fileExists(atPath: worktree.appendingPathComponent("node_modules").path), "nothing copied instead")
    }

    func testCandidatesAreTheRulesDependencyNamesOnly() {
        XCTAssertEqual(
            TaskDependencyClone.candidates(["node_modules", "dist", ".venv", "packages/a/node_modules", "node_modules/x/node_modules", ".env", ".terraform/providers", "Pods", "build"]),
            [".venv", "Pods", "node_modules", "packages/a/node_modules"], "dependencies by rule; nothing inside another; never inside State")
    }
}
