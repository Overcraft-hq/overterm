import XCTest

@testable import Overterm
@testable import OvertermCore

/// Stage 1 of docs/design/sandbox/macos-analysis.md: Claude Code's
/// settings file and Codex's `-c` permission profile a sandboxed launch
/// names, the checkout's facts they are made from, and New Task's choice,
/// the chip and Settings' column read from the same launch code.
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

    func testClaudeCodeAndCodexAreOfferedTheSandbox() {
        XCTAssertTrue(AgentSandbox.offered(.claude))
        XCTAssertEqual(AgentSandbox.added(.claude), "--settings")
        XCTAssertTrue(AgentSandbox.offered(.codex))
        XCTAssertEqual(AgentSandbox.added(.codex), "a permission profile in -c overrides")
        for agent in [Agent.gemini, .opencode, .pi] {
            XCTAssertFalse(AgentSandbox.offered(agent), agent.rawValue)
            XCTAssertEqual(AgentSandbox.launch(for: agent, isolation: .sandbox, profile: .init()), .notPossible(AgentSandbox.whyNot(agent)))
        }
        XCTAssertTrue(AgentSandbox.whyNot(.opencode).contains("No sandbox"))
        XCTAssertEqual(AgentSandbox.launch(for: .claude, isolation: .none, profile: .init()), .none)
        XCTAssertEqual(AgentSandbox.launch(for: .claude, isolation: .sandbox, profile: .init()), .sandboxed(.init()))
        XCTAssertEqual(AgentSandbox.launch(for: .codex, isolation: .sandbox, profile: .init()), .sandboxed(.init()))
    }

    func testSettingsColumnIsReadFromTheLaunch() {
        let claude = AgentCapabilities.make(.claude, facts: .init(serving: true), terraform: nil)
        XCTAssertTrue(claude.sandbox)
        XCTAssertTrue(claude.sandboxHow.contains("--settings"), claude.sandboxHow)
        XCTAssertTrue(claude.sandboxHow.contains("local ports open"), claude.sandboxHow)
        let closed = AgentCapabilities.make(.claude, facts: .init(serving: true), terraform: nil, loopback: false)
        XCTAssertTrue(closed.sandboxHow.contains("closed"), closed.sandboxHow)
        let codex = AgentCapabilities.make(.codex, facts: .init(serving: true), terraform: nil)
        XCTAssertTrue(codex.sandbox)
        XCTAssertTrue(codex.sandboxHow.contains("-c overrides"), codex.sandboxHow)
        XCTAssertTrue(codex.sandboxHow.contains("the network open"), codex.sandboxHow)
        XCTAssertFalse(codex.sandboxHow.contains("local ports open"), codex.sandboxHow)
        let shut = AgentCapabilities.make(.codex, facts: .init(serving: true), terraform: nil, loopback: false)
        XCTAssertTrue(shut.sandboxHow.contains("the network closed"), shut.sandboxHow)
        // Settings' own arguments picking Codex's sandbox: said, in the row.
        let yolo = AgentCapabilities.make(.codex, facts: .init(arguments: "--yolo", serving: true), terraform: nil)
        XCTAssertTrue(yolo.sandboxHow.hasPrefix("Not with these arguments"), yolo.sandboxHow)
        XCTAssertTrue(yolo.sandboxHow.contains("--yolo"), yolo.sandboxHow)
    }

    // MARK: Codex

    private let worktreeProfile = AgentSandbox.Profile(
        gitInfo: "/r/repo/.git/info", gitCommon: "/r/repo/.git", gitWorktree: "/r/repo/.git/worktrees/repo-wt-x", loopback: true)

    func testCodexOverridesInALinkedWorktreeAreShapeD() {
        let line = AgentSandbox.codexOverrides(worktreeProfile)
        XCTAssertEqual(
            line,
            #"-c 'permissions.overterm.extends=":workspace"' -c 'permissions.overterm.filesystem={"/r/repo/.git"="write","/r/repo/.git/worktrees/repo-wt-x"="write","/r/repo/.git/config"="read","/r/repo/.git/hooks"="read","/r/repo/.git/info"="read"}' -c 'permissions.overterm.network.enabled=true' -c 'default_permissions="overterm"'"#
        )
        XCTAssertFalse(line.contains("--sandbox"), "no -s with the profile (never checked together)")
        XCTAssertFalse(line.contains("--add-dir"), "the main .git by --add-dir opens config and hooks (H2's B)")
    }

    func testCodexOverridesInAPlainRepositoryGrantItsGitFolderOnce() {
        let plain = AgentSandbox.Profile(gitInfo: "/r/repo/.git/info", gitCommon: "/r/repo/.git", gitWorktree: nil, loopback: false)
        let entries = AgentSandbox.codexFilesystem(plain)
        XCTAssertEqual(entries.map(\.path), ["/r/repo/.git", "/r/repo/.git/config", "/r/repo/.git/hooks", "/r/repo/.git/info"])
        XCTAssertEqual(entries.map(\.access), ["write", "read", "read", "read"])
        XCTAssertTrue(AgentSandbox.codexOverrides(plain).contains("'permissions.overterm.network.enabled=false'"))
        // The same folder named as its own gitdir isn't granted twice.
        var same = plain
        same.gitWorktree = "/r/repo/.git"
        XCTAssertEqual(AgentSandbox.codexFilesystem(same).count, 4)
        // Outside a repository: plain :workspace, no filesystem entry.
        let nowhere = AgentSandbox.codexOverrides(.init(loopback: true))
        XCTAssertFalse(nowhere.contains("filesystem"), nowhere)
        XCTAssertTrue(nowhere.contains("extends=\":workspace\""), nowhere)
        XCTAssertTrue(nowhere.hasSuffix("-c 'default_permissions=\"overterm\"'"), nowhere)
    }

    func testCodexPathsAreEscapedForTOMLAndTheShell() {
        XCTAssertEqual(AgentSandbox.tomlString(#"/a "b"\c"#), #""/a \"b\"\\c""#)
        XCTAssertEqual(AgentSandbox.tomlString("/a\tb\nc"), #""/a\u0009b\u000Ac""#)
        XCTAssertEqual(AgentSandbox.tomlString("/Users/ayşe/İş"), "\"/Users/ayşe/İş\"")
        let odd = AgentSandbox.Profile(gitCommon: #"/r/it's "q"\x/.git"#, loopback: true)
        let line = AgentSandbox.codexOverrides(odd)
        // The single quote closes and reopens the shell word; TOML gets \" and \\.
        XCTAssertTrue(line.contains(#"{"/r/it'\''s \"q\"\\x/.git"="write""#), line)
    }

    func testCodexOverridesRideOnItsLaunchAfterTheBridge() {
        var facts = AgentLaunch.Facts(arguments: "--model o9", serving: true)
        facts.codexSandbox = worktreeProfile
        let line = AgentLaunch.make(.codex, facts).line("codex")
        XCTAssertTrue(line.hasPrefix("codex --model o9 -c \"mcp_servers."), line)
        XCTAssertTrue(line.hasSuffix(AgentSandbox.codexOverrides(worktreeProfile)), line)
        facts.codexSandbox = nil
        XCTAssertFalse(AgentLaunch.make(.codex, facts).line("codex").contains("permissions.overterm"))
        // Claude's switch never reaches Codex's line, nor Codex's Claude's.
        var claude = AgentLaunch.Facts(serving: true)
        claude.codexSandbox = worktreeProfile
        XCTAssertFalse(AgentLaunch.make(.claude, claude).line("claude").contains("permissions.overterm"))
    }

    func testCodexArgumentsThatPickTheirOwnSandboxConflict() {
        for (arguments, flag) in [
            ("--sandbox read-only", "--sandbox"), ("-s workspace-write", "-s"), ("--sandbox=danger-full-access", "--sandbox"),
            ("-sread-only", "-s"), ("--full-auto", "--full-auto"), ("--model o9 --yolo", "--yolo"),
            ("--dangerously-bypass-approvals-and-sandbox", "--dangerously-bypass-approvals-and-sandbox"),
            ("-c sandbox_mode=\"read-only\"", "-c sandbox_mode"), ("-c 'sandbox_workspace_write.network_access=true'", "-c sandbox_workspace_write.network_access"),
            ("--config default_permissions=\"mine\"", "--config default_permissions"), ("-c permissions.mine.extends=\":workspace\"", "-c permissions.mine.extends"),
            ("--config=sandbox_mode=read-only", "--config sandbox_mode"), ("-csandbox_mode=read-only", "-c sandbox_mode"),
        ] {
            XCTAssertEqual(AgentSandbox.codexOwnSandbox(arguments), flag, arguments)
            XCTAssertEqual(
                AgentSandbox.launch(for: .codex, isolation: .sandbox, profile: worktreeProfile, arguments: arguments), .conflicting(flag), arguments)
        }
        for arguments in ["", "--model o9", "--ask-for-approval untrusted", "-c model=\"o9\"", "--search", "-- --sandbox read-only", "-c mcp_servers.x.url=y"] {
            XCTAssertNil(AgentSandbox.codexOwnSandbox(arguments), arguments)
        }
        // Claude Code's line has no such flag: its arguments never conflict.
        XCTAssertNil(AgentSandbox.conflict(.claude, arguments: "--sandbox read-only"))
        // Every mode Settings offers Codex: the ones that pick a sandbox conflict, said.
        let picks = Agent.codex.permissionModes.filter { AgentSandbox.codexOwnSandbox($0.flags) != nil }.map(\.value)
        XCTAssertEqual(Set(picks), ["read-only", "auto"])
    }

    func testAConflictingLaunchIsSaidAndKeptForTheRestore() {
        let launch = AgentSandbox.Launch.conflicting("--full-auto")
        let said = AgentSandbox.said(launch, agent: .codex)
        XCTAssertEqual(said?.text, "no sandbox · --full-auto")
        XCTAssertTrue(said?.help.contains("Overterm's isn't added") == true, said?.help ?? "")
        XCTAssertEqual(launch.isolation, .sandbox, "fixed arguments make the restored pane sandboxed")
    }

    func testCodexChipSaysTheNetworkNotLoopback() {
        let open = AgentSandbox.said(.sandboxed(worktreeProfile), agent: .codex)
        XCTAssertEqual(open?.text, "sandbox · network open")
        XCTAssertTrue(open?.help.contains("-c overrides") == true)
        XCTAssertTrue(open?.help.contains("the internet") == true, open?.help ?? "")
        var shut = worktreeProfile
        shut.loopback = false
        shut.macOSProject = true
        XCTAssertEqual(AgentSandbox.said(.sandboxed(shut), agent: .codex)?.text, "sandbox · network closed · builds outside")
        XCTAssertEqual(AgentSandbox.said(.sandboxed(shut), agent: .claude)?.text, "sandbox · loopback closed · builds outside")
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
        XCTAssertEqual(profile.gitCommon, repo.appendingPathComponent(".git").standardizedFileURL.path)
        XCTAssertEqual(profile.gitWorktree, gitdir.standardizedFileURL.path)
        XCTAssertEqual(
            AgentSandbox.profile(in: repo, loopback: false),
            .init(gitInfo: info, gitCommon: repo.appendingPathComponent(".git").standardizedFileURL.path, gitWorktree: nil, loopback: false, macOSProject: false))
        // Nowhere: no repository, nothing denied.
        let plain = root.appendingPathComponent("plain", isDirectory: true)
        try FileManager.default.createDirectory(at: plain.appendingPathComponent("App.xcodeproj"), withIntermediateDirectories: true)
        XCTAssertNil(AgentSandbox.checkoutTop(of: URL(fileURLWithPath: "/")))
        XCTAssertTrue(AgentSandbox.isMacOSProject(plain))
    }
}
