import XCTest

@testable import Overterm
@testable import OvertermCore

/// Stage 1 of docs/design/sandbox/macos-analysis.md, Claude Code's half:
/// the settings file a sandboxed launch names, the checkout's facts it is
/// made from, and New Task's choice, the chip and Settings' column read
/// from the same launch code.
final class AgentSandboxTests: XCTestCase {
    private func object(_ text: String) -> [String: Any] {
        (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any] ?? [:]
    }

    func testTheSandboxBlockDeniesGitInfoAndSaysLoopback() {
        let text = AgentSandbox.claudeSettings(hooks: nil, profile: .init(gitInfo: "/r/repo/.git/info", loopback: true))
        let sandbox = object(text)["sandbox"] as? [String: Any] ?? [:]
        XCTAssertEqual(sandbox["enabled"] as? Bool, true)
        XCTAssertEqual((sandbox["filesystem"] as? [String: Any])?["denyWrite"] as? [String], ["/r/repo/.git/info"])
        XCTAssertEqual((sandbox["network"] as? [String: Any])?["allowLocalBinding"] as? Bool, true)
        // The unsandboxed retry is left to the CLI and the user's own settings (Y11).
        XCTAssertNil(sandbox["allowUnsandboxedCommands"])
        XCTAssertNil(object(text)["hooks"])

        let closed = object(AgentSandbox.claudeSettings(hooks: nil, profile: .init(gitInfo: nil, loopback: false)))["sandbox"] as? [String: Any] ?? [:]
        XCTAssertEqual((closed["network"] as? [String: Any])?["allowLocalBinding"] as? Bool, false)
        XCTAssertNil(closed["filesystem"], "outside a repository nothing to deny")
    }

    func testTheHooksAreMergedIntoTheSameFile() {
        let hooks = AgentHooks.claudeSettings()
        let merged = object(AgentSandbox.claudeSettings(hooks: hooks, profile: .init(gitInfo: "/r/.git/info")))
        XCTAssertNotNil(merged["sandbox"])
        let mergedHooks = merged["hooks"] as? [String: Any]
        let ownHooks = object(hooks)["hooks"] as? [String: Any]
        XCTAssertEqual(mergedHooks.map { Set($0.keys) }, ownHooks.map { Set($0.keys) })
        XCTAssertFalse(AgentSandbox.claudeSettings(hooks: hooks, profile: .init()).contains("OVERTERM_MCP_TOKEN="), "no token value in the file")
    }

    func testTheFileIsNamedByItsContent() {
        let a = AgentSandbox.claudeSettings(hooks: nil, profile: .init(gitInfo: "/a/.git/info"))
        let b = AgentSandbox.claudeSettings(hooks: nil, profile: .init(gitInfo: "/b/.git/info"))
        XCTAssertNotEqual(AgentSandbox.claudeSettingsName(a), AgentSandbox.claudeSettingsName(b))
        XCTAssertEqual(AgentSandbox.claudeSettingsName(a), AgentSandbox.claudeSettingsName(a))
        XCTAssertTrue(AgentSandbox.claudeSettingsName(a).hasPrefix("claude-sandbox-"))
    }

    func testTheLaunchNamesTheSandboxFileInTheHooksPlace() {
        var facts = AgentLaunch.Facts(serving: true)
        facts.claudeHooks = "/S/claude-hooks.json"
        facts.claudeSandboxSettings = "/S/claude-sandbox-abc.json"
        let line = AgentLaunch.make(.claude, facts).line("claude")
        XCTAssertTrue(line.contains("--settings '/S/claude-sandbox-abc.json'"), line)
        XCTAssertFalse(line.contains("claude-hooks.json"), "one --settings: the sandbox file carries the hooks")
        XCTAssertEqual(line.components(separatedBy: "--settings").count, 2)
    }

    func testOnlyClaudeCodeIsOfferedTheSandboxNow() {
        XCTAssertTrue(AgentSandbox.offered(.claude))
        XCTAssertEqual(AgentSandbox.added(.claude), "--settings")
        for agent in [Agent.codex, .gemini, .opencode, .pi] {
            XCTAssertFalse(AgentSandbox.offered(agent), agent.rawValue)
            XCTAssertEqual(AgentSandbox.launch(for: agent, isolation: .sandbox, profile: .init()), .notPossible(AgentSandbox.whyNot(agent)))
        }
        XCTAssertTrue(AgentSandbox.whyNot(.opencode).contains("No sandbox"))
        XCTAssertTrue(AgentSandbox.whyNot(.codex).contains("Not yet"))
        XCTAssertEqual(AgentSandbox.launch(for: .claude, isolation: .none, profile: .init()), .none)
        XCTAssertEqual(AgentSandbox.launch(for: .claude, isolation: .sandbox, profile: .init()), .sandboxed(.init()))
    }

    func testSettingsColumnIsReadFromTheLaunch() {
        let claude = AgentCapabilities.make(.claude, facts: .init(serving: true), terraform: nil)
        XCTAssertTrue(claude.sandbox)
        XCTAssertTrue(claude.sandboxHow.contains("--settings"), claude.sandboxHow)
        XCTAssertTrue(claude.sandboxHow.contains("open"), claude.sandboxHow)
        let closed = AgentCapabilities.make(.claude, facts: .init(serving: true), terraform: nil, loopback: false)
        XCTAssertTrue(closed.sandboxHow.contains("closed"), closed.sandboxHow)
        let codex = AgentCapabilities.make(.codex, facts: .init(serving: true), terraform: nil)
        XCTAssertFalse(codex.sandbox)
        XCTAssertEqual(codex.sandboxHow, AgentSandbox.whyNot(.codex))
    }

    func testTheChipSaysWhatTheLaunchHas() {
        XCTAssertNil(AgentSandbox.said(.none))
        let open = AgentSandbox.said(.sandboxed(.init(gitInfo: "/r/.git/info", loopback: true, macOSProject: false)))
        XCTAssertEqual(open?.text, "sandbox · loopback open")
        XCTAssertTrue(open?.help.contains("every local service") == true)
        XCTAssertFalse(open?.help.contains("macOS project") == true)
        let mac = AgentSandbox.said(.sandboxed(.init(loopback: false, macOSProject: true)))
        XCTAssertEqual(mac?.text, "sandbox · loopback closed · builds outside")
        XCTAssertTrue(mac?.help.contains("asked each time") == true)
        XCTAssertEqual(AgentSandbox.said(.notPossible("No sandbox — pi has none of its own"))?.text, "no sandbox")
        XCTAssertEqual(AgentSandbox.Launch.sandboxed(.init()).isolation, .sandbox)
        XCTAssertNil(AgentSandbox.Launch.none.isolation)
    }

    func testAResumeKeepsItsIsolationAndOldFilesStillDecode() throws {
        let saved = AgentResume(agent: .claude, session: "s", isolation: .sandbox)
        let again = try JSONDecoder().decode(AgentResume.self, from: JSONEncoder().encode(saved))
        XCTAssertEqual(again.isolation, .sandbox)
        let old = try JSONDecoder().decode(AgentResume.self, from: Data(#"{"agent":"claude","session":"s"}"#.utf8))
        XCTAssertNil(old.isolation)
    }

    func testTheProfileFindsTheMainRepositorysGitInfoFromALinkedWorktree() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("sandbox-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let repo = root.appendingPathComponent("repo", isDirectory: true)
        let gitdir = repo.appendingPathComponent(".git/worktrees/repo-wt-x", isDirectory: true)
        try FileManager.default.createDirectory(at: gitdir, withIntermediateDirectories: true)
        try "../..\n".write(to: gitdir.appendingPathComponent("commondir"), atomically: true, encoding: .utf8)
        let worktree = root.appendingPathComponent("repo-wt-x", isDirectory: true)
        try FileManager.default.createDirectory(at: worktree.appendingPathComponent("Sources"), withIntermediateDirectories: true)
        try "gitdir: \(gitdir.path)\n".write(to: worktree.appendingPathComponent(".git"), atomically: true, encoding: .utf8)
        try "// swift-tools-version:5.9\n".write(to: worktree.appendingPathComponent("Package.swift"), atomically: true, encoding: .utf8)

        let info = repo.appendingPathComponent(".git/info").standardizedFileURL.path
        let profile = AgentSandbox.profile(in: worktree.appendingPathComponent("Sources"), loopback: true)
        XCTAssertEqual(profile.gitInfo, info)
        XCTAssertTrue(profile.macOSProject)
        // The main checkout: its own .git.
        XCTAssertEqual(AgentSandbox.profile(in: repo, loopback: false), .init(gitInfo: info, loopback: false, macOSProject: false))
        // Nowhere: no repository, nothing denied.
        let plain = root.appendingPathComponent("plain", isDirectory: true)
        try FileManager.default.createDirectory(at: plain.appendingPathComponent("App.xcodeproj"), withIntermediateDirectories: true)
        XCTAssertNil(AgentSandbox.checkoutTop(of: URL(fileURLWithPath: "/")))
        XCTAssertTrue(AgentSandbox.isMacOSProject(plain))
    }
}
