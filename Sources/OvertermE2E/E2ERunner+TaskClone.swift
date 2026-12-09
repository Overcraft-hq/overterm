#if E2E
import AppKit
import Foundation

/// New Task's Clone Dependencies (docs/design/disk/analysis.md, stage 6),
/// in the `task` scenario: the sheet offers it, ticked as the setting says;
/// a task made with it gets the repository's `node_modules` — ignored by
/// git in both, Dependencies by rule — as an APFS clone (the same content,
/// shared), Build output left behind and not mentioned; one made without
/// it gets nothing; a worktree that already has the folder keeps its own.
extension E2ERunner {
    func taskCloneChecks(repo: URL) async {
        check("the setting ticks Clone Dependencies by default", Settings.shared.cloneDependencies)
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("node_modules/pkg"), withIntermediateDirectories: true)
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("dist"), withIntermediateDirectories: true)
        try? Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
        try? "node_modules\ndist\n".write(to: repo.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        try? Data(repeating: 7, count: 400_000).write(to: repo.appendingPathComponent("node_modules/pkg/index.js"))
        try? Data(repeating: 1, count: 4_000).write(to: repo.appendingPathComponent("dist/out.js"))
        try? await git(["add", "package.json", ".gitignore"], in: repo)
        try? await git(["-c", "user.email=e2e@example.com", "-c", "user.name=e2e", "commit", "-q", "-m", "node"], in: repo)

        var heard: [TaskDependencyClone.Report] = []
        app.dependencyCloneRecorder = { heard.append($0) }
        defer { app.dependencyCloneRecorder = nil }
        do {
            try await app.createTask(repo: repo, branch: "feat/cloned", base: "main", agent: nil, cloneDependencies: true)
        } catch {
            return check("createTask with Clone Dependencies", false, error.localizedDescription)
        }
        let path = TaskCreator.worktreePath(repo: repo, branch: "feat/cloned", location: Settings.shared.worktreeLocation)
        let clonable = TaskDependencyClone.volume(of: path.path)?.clones == true
        check("said once it was done", heard.count == 1, "\(heard)")
        if clonable {
            check("node_modules cloned into the new worktree", heard.first?.cloned == ["node_modules"] && heard.first?.refused == [], "\(heard)")
            let source = repo.appendingPathComponent("node_modules/pkg/index.js")
            let clone = path.appendingPathComponent("node_modules/pkg/index.js")
            let keys: Set<URLResourceKey> = [.fileContentIdentifierKey, .mayShareFileContentKey]
            let a = try? source.resourceValues(forKeys: keys)
            let b = try? clone.resourceValues(forKeys: keys)
            check("a clone, not a copy: the same content, shared", b?.mayShareFileContent == true && a?.fileContentIdentifier == b?.fileContentIdentifier)
        } else {
            check("a volume that can't clone: refused, nothing copied", heard.first?.cloned == [] && !FileManager.default.fileExists(atPath: path.appendingPathComponent("node_modules").path))
        }
        check("Build output is not cloned", !FileManager.default.fileExists(atPath: path.appendingPathComponent("dist").path))
        check("git sees nothing new in the worktree", ((try? await Git.run(["status", "--porcelain"], in: path)) ?? "unread").isEmpty)

        // Without it: nothing.
        heard = []
        do {
            try await app.createTask(repo: repo, branch: "feat/not-cloned", base: "main", agent: nil)
        } catch {
            return check("createTask without Clone Dependencies", false, error.localizedDescription)
        }
        let plain = TaskCreator.worktreePath(repo: repo, branch: "feat/not-cloned", location: Settings.shared.worktreeLocation)
        check("unticked: nothing cloned, nothing said", heard.isEmpty && !FileManager.default.fileExists(atPath: plain.appendingPathComponent("node_modules").path))

        // A worktree that has it keeps its own.
        try? FileManager.default.createDirectory(at: plain.appendingPathComponent("node_modules"), withIntermediateDirectories: true)
        try? Data("mine".utf8).write(to: plain.appendingPathComponent("node_modules/mine.txt"))
        let again = await app.cloneTaskDependencies(from: repo, into: plain)
        check("a folder the worktree has is never overwritten", again.cloned.isEmpty && again.refused.first?.why.contains("already has it") == true, "\(again)")
        check(
            "…and is left as it is",
            (try? FileManager.default.contentsOfDirectory(atPath: plain.appendingPathComponent("node_modules").path)) == ["mine.txt"])
    }
}
#endif
