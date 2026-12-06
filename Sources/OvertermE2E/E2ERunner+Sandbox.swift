#if E2E
import AppKit
import Foundation

/// Stage 1 of docs/design/sandbox/macos-analysis.md, Claude Code's half:
/// a task whose Isolation is Sandbox starts Claude Code with Overterm's
/// own `--settings` file — the hooks and the `sandbox` block, the main
/// repository's `.git/info` denied, loopback as the setting says — and its
/// pane's chip says what that line holds. Codex's half: its permission
/// profile in `-c` overrides (Section 11's D shape), the chip from the same
/// line. Never a real agent: the tabs' agents aren't started.
extension E2ERunner {
    func sandboxChecks() async {
        let repo = scratch.appendingPathComponent("sandboxed")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for (key, value) in [("user.email", "ada@example.com"), ("user.name", "Ada")] { try? await git(["config", key, value], in: repo) }
        try? "// swift-tools-version:5.9\n".write(to: repo.appendingPathComponent("Package.swift"), atomically: true, encoding: .utf8)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "Start"], in: repo)

        // Off unless asked (Y2): no sandbox on a plain launch.
        let plain = app.agentCommand(.claude, in: repo)
        check("a plain launch has no sandbox", plain.sandbox == .none && !plain.command.contains("claude-sandbox-"), plain.command)

        // New Task with Isolation: Sandbox, its agent not started.
        let tab: Tab?
        do {
            tab = try await app.createTask(repo: repo, branch: "feat/boxed", base: "main", agent: .claude, startAgent: false, isolation: .sandbox)
        } catch {
            return check("a sandboxed task is created", false, error.localizedDescription)
        }
        guard let tab, let pane = tab.terminals.first, let worktree = pane.workingDirectory.map({ URL(fileURLWithPath: $0) }) else {
            return check("a sandboxed task's tab", false)
        }
        guard case .sandboxed(let profile) = pane.sandbox else { return check("its pane knows it is sandboxed", false, "\(pane.sandbox)") }
        let info = repo.appendingPathComponent(".git/info").resolvingSymlinksInPath().path
        check(
            "the main repository's .git/info is denied, from the linked worktree",
            profile.gitInfo.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == info, "\(profile.gitInfo ?? "nil") vs \(info)")
        check("a Package.swift makes it a macOS project", profile.macOSProject)
        check("loopback open by default (Y6)", profile.loopback)

        // The line New Task's tab would type, and the file it names.
        let launch = app.agentCommand(.claude, in: worktree, isolation: .sandbox)
        check("the launch and the pane agree", launch.sandbox == pane.sandbox, "\(launch.sandbox)")
        let settings = launch.command.components(separatedBy: "--settings '").dropFirst().first?.prefix { $0 != "'" }.description ?? ""
        check(
            "one --settings, Overterm's sandbox file",
            settings.hasPrefix(AgentLaunchFiles.directory.path) && settings.contains("claude-sandbox-")
                && launch.command.components(separatedBy: "--settings").count == 2, launch.command)
        let text = (try? String(contentsOf: URL(fileURLWithPath: settings), encoding: .utf8)) ?? ""
        let json = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any] ?? [:]
        let sandbox = json["sandbox"] as? [String: Any] ?? [:]
        check("it turns the sandbox on", sandbox["enabled"] as? Bool == true, text)
        let denied = ((sandbox["filesystem"] as? [String: Any])?["denyWrite"] as? [String]) ?? []
        check("it denies .git/info", denied.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == [info], "\(denied)")
        check("it opens loopback, as the chip says", (sandbox["network"] as? [String: Any])?["allowLocalBinding"] as? Bool == true, text)
        check("the hooks come with it", !BrowserBridge.shared.takesHooks || json["hooks"] != nil, text)
        let mode = (try? FileManager.default.attributesOfItem(atPath: settings))?[.posixPermissions] as? Int
        check("written for the user alone", mode == 0o600, "\(mode ?? -1)")
        check("nothing written into the repository", !FileManager.default.fileExists(atPath: worktree.appendingPathComponent(".claude").path))

        // The chip: drawn from the same launch.
        let said = AgentSandbox.said(pane.sandbox, agent: .claude)
        check("the chip's words", said?.text == "sandbox · loopback open · builds outside", said?.text ?? "nil")
        Self.accessibilityTree(true)
        let drawn = await eventually(5) {
            Self.accessibilityElementTexts(self.window.contentView ?? NSView()).contains { $0.contains("sandbox · loopback open") }
        }
        check("its pane's header says it", drawn)
        Self.accessibilityTree(false)

        // The setting closes loopback, and the line says so.
        Settings.shared.set("agents.sandboxLoopback", .bool(false))
        let closed = app.agentCommand(.claude, in: worktree, isolation: .sandbox)
        if case .sandboxed(let shut) = closed.sandbox {
            check("loopback closed, said", !shut.loopback && AgentSandbox.said(closed.sandbox)?.text.contains("loopback closed") == true)
        } else {
            check("still sandboxed with loopback closed", false)
        }
        check("another file for another profile", !closed.command.contains(settings), closed.command)
        Settings.shared.set("agents.sandboxLoopback", .bool(true))

        await codexSandboxChecks(repo: repo)

        // Settings ▸ Agents' column, from the same launch code.
        let rows = AgentCapabilities.all()
        check("Settings says Claude Code takes it", rows.first { $0.agent == .claude }?.sandbox == true)
        check("and Codex too", rows.first { $0.agent == .codex }.map { $0.sandbox && $0.sandboxHow.contains("network open") } == true)

        // The session keeps it: the census's record carries the pane's isolation.
        check("the pane's isolation is what a restore reads", pane.sandbox.isolation == .sandbox)
    }

    /// Codex in a sandboxed task: the line New Task's tab would type holds
    /// the profile its pane's chip says — the shared `.git` and the
    /// worktree's gitdir written, `config`, `hooks`, `info` read, the
    /// network as the setting says — and arguments that pick Codex's own
    /// sandbox get none of it, said.
    private func codexSandboxChecks(repo: URL) async {
        let tab: Tab?
        do {
            tab = try await app.createTask(repo: repo, branch: "feat/boxed-codex", base: "main", agent: .codex, startAgent: false, isolation: .sandbox)
        } catch {
            return check("a sandboxed Codex task is created", false, error.localizedDescription)
        }
        guard let tab, let pane = tab.terminals.first, let folder = pane.workingDirectory.map({ URL(fileURLWithPath: $0) }) else {
            return check("a sandboxed Codex task's tab", false)
        }
        guard case .sandboxed(let profile) = pane.sandbox else { return check("Codex's pane knows it is sandboxed", false, "\(pane.sandbox)") }
        let launch = app.agentCommand(.codex, in: folder, isolation: .sandbox)
        check("Codex's launch and its pane agree", launch.sandbox == pane.sandbox, "\(launch.sandbox)")
        check("its line carries the permission profile", launch.command.contains(AgentSandbox.codexOverrides(profile)), launch.command)
        check("picked by default_permissions", launch.command.contains("-c 'default_permissions=\"overterm\"'"), launch.command)
        check("no -s or --add-dir beside it", !launch.command.contains("--sandbox") && !launch.command.contains("--add-dir"), launch.command)

        func real(_ path: String?) -> String { path.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } ?? "nil" }
        let common = repo.appendingPathComponent(".git").resolvingSymlinksInPath().path
        check("the shared .git is granted", real(profile.gitCommon) == common, "\(real(profile.gitCommon)) vs \(common)")
        check(
            "and the linked worktree's own gitdir", real(profile.gitWorktree).hasPrefix(common + "/worktrees/"), real(profile.gitWorktree))
        let entries = AgentSandbox.codexFilesystem(profile)
        check(
            "written: the two git folders; read: config, hooks, info",
            entries.filter { $0.access == "write" }.count == 2
                && entries.filter { $0.access == "read" }.map { URL(fileURLWithPath: $0.path).lastPathComponent } == ["config", "hooks", "info"],
            "\(entries)")
        check("network on, as local ports are wanted", launch.command.contains("'permissions.overterm.network.enabled=true'"), launch.command)

        // The chip: from the same launch, the network said as it is.
        let said = AgentSandbox.said(pane.sandbox, agent: .codex)
        check("Codex's chip says the network, not loopback", said?.text == "sandbox · network open · builds outside", said?.text ?? "nil")
        Self.accessibilityTree(true)
        let drawn = await eventually(5) {
            Self.accessibilityElementTexts(self.window.contentView ?? NSView()).contains { $0.contains("sandbox · network open") }
        }
        check("Codex's pane header says it", drawn)
        Self.accessibilityTree(false)

        Settings.shared.set("agents.sandboxLoopback", .bool(false))
        let closed = app.agentCommand(.codex, in: folder, isolation: .sandbox)
        check(
            "the setting closes Codex's network, line and chip alike",
            closed.command.contains("'permissions.overterm.network.enabled=false'")
                && AgentSandbox.said(closed.sandbox, agent: .codex)?.text.hasPrefix("sandbox · network closed") == true, closed.command)
        Settings.shared.set("agents.sandboxLoopback", .bool(true))

        // Arguments that pick Codex's own sandbox: none of Overterm's, said.
        let auto = app.agentCommand(.codex, in: folder, arguments: "--full-auto", isolation: .sandbox)
        check("--full-auto conflicts, visibly", auto.sandbox == .conflicting("--full-auto"), "\(auto.sandbox)")
        check("and Overterm's profile stays off that line", !auto.command.contains("permissions.overterm"), auto.command)
        let mode = app.agentCommand(.codex, in: folder, mode: "read-only", isolation: .sandbox)
        check("a permission mode with --sandbox conflicts too", mode.sandbox == .conflicting("--sandbox"), "\(mode.sandbox)")
        check("a conflict still restores as Sandbox", auto.sandbox.isolation == .sandbox)
        check("nothing written into the worktree", !FileManager.default.fileExists(atPath: folder.appendingPathComponent(".codex").path))
    }
}
#endif
