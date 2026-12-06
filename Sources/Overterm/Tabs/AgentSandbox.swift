import CryptoKit
import Foundation

/// A task's one "Isolation" choice (Decision Y15 of
/// docs/design/sandbox/macos-analysis.md): nothing, or the agent's own
/// sandbox on this Mac. A Linux container joins it later as a third case;
/// it is not a second switch.
package enum AgentIsolation: String, Codable, CaseIterable, Identifiable, Sendable {
    case none
    /// The agent CLI's own OS sandbox, turned on for one launch.
    case sandbox

    package var id: String { rawValue }

    package var label: String {
        switch self {
        case .none: "None"
        case .sandbox: "Sandbox — the agent's own, on this Mac"
        }
    }
}

/// An agent in its own OS sandbox, switched on per launch (stage 1 of
/// docs/design/sandbox/macos-analysis.md, Claude Code's half; the
/// decisions Y1–Y15 there, the spikes in its Section 11):
///
/// - **Claude Code**: `sandbox.enabled` in Overterm's own `--settings` file
///   for that launch — the hooks file's content merged in when hooks are on
///   (`AgentHooks`), never anything written into the user's configuration.
///   Its Seatbelt profile covers Bash commands and their children; the
///   agent itself, its MCP client (the bridge) and its hooks stay outside.
///   Added: `filesystem.denyWrite` of the main repository's `.git/info`
///   (Y4 — Claude already refuses `config` and `hooks`, H1), and
///   `network.allowLocalBinding` (Y6: dev servers listen, and every local
///   port is reachable — said on the chip; `agents.sandboxLoopback` closes
///   it). The unsandboxed retry is left as the CLI has it: asked through
///   its permissions (Y11) — a stricter `allowUnsandboxedCommands: false`
///   of the user's own stays theirs.
/// - **Codex**: waits for a check with its real CLI (Section 11: the D
///   shape, through a permission profile in `-c` overrides). Its seam is
///   `AgentLaunch.Facts` and `AgentLaunchFiles.facts`' `.codex` case.
/// - **Gemini CLI**: stage 3, after Spike H8.
/// - **opencode, pi**: no sandbox of their own (Y3): said, never offered.
///
/// What a launch takes is read from `AgentLaunch.make` itself (`added`),
/// so New Task's choice, the pane's chip and Settings ▸ Agents' column
/// can't disagree with the line typed (Y13). Pure but for `profile(in:)`,
/// which reads a few files of the checkout.
package enum AgentSandbox {
    /// What one launch's sandbox is made from: the checkout's facts.
    package struct Profile: Equatable, Sendable {
        /// The main repository's `.git/info`, denied writes (Y4); nil
        /// outside a repository.
        package var gitInfo: String?
        /// Local ports open: listening, and reaching every local service (Y6).
        package var loopback: Bool
        /// A `Package.swift` or an Xcode project at the checkout's top:
        /// its builds and tests fail inside (H4), so they run outside, asked (Y12).
        package var macOSProject: Bool

        package init(gitInfo: String? = nil, loopback: Bool = true, macOSProject: Bool = false) {
            self.gitInfo = gitInfo
            self.loopback = loopback
            self.macOSProject = macOSProject
        }
    }

    /// What a pane's agent was started with.
    package enum Launch: Equatable, Sendable {
        /// Not asked.
        case none
        /// In its own sandbox, made from `Profile`.
        case sandboxed(Profile)
        /// Asked, but the agent has none Overterm can turn on: why.
        case notPossible(String)

        /// What the session keeps, so a restored pane comes back sandboxed.
        package var isolation: AgentIsolation? {
            if case .sandboxed = self { return .sandbox }
            return nil
        }
    }

    /// `facts` with every agent's sandbox switch set, for reading what a
    /// sandboxed launch adds (`added`). Only Claude Code's exists yet.
    package static func asked(_ facts: AgentLaunch.Facts) -> AgentLaunch.Facts {
        var asked = facts
        if asked.claudeSandboxSettings == nil { asked.claudeSandboxSettings = "<sandbox settings>" }
        return asked
    }

    /// What a sandboxed launch of `agent` adds to its line, named (its
    /// first word); nil when it adds nothing — the agent has no sandbox
    /// Overterm turns on. Made from `AgentLaunch.make`.
    package static func added(_ agent: Agent, facts: AgentLaunch.Facts = .init()) -> String? {
        var plain = facts
        plain.claudeSandboxSettings = nil
        let with = AgentLaunch.make(agent, asked(plain))
        let without = AgentLaunch.make(agent, plain)
        guard with != without else { return nil }
        return AgentCapabilities.added(with, over: without) ?? "its launch"
    }

    /// Whether New Task offers the sandbox for `agent`.
    package static func offered(_ agent: Agent) -> Bool { added(agent) != nil }

    /// Why `agent` gets none, in New Task's and Settings' words.
    package static func whyNot(_ agent: Agent) -> String {
        switch agent {
        case .claude: "Claude Code takes its sandbox for one launch"
        case .codex: "Not yet — Codex's sandbox is next, after a check with its own CLI (a linked worktree needs its git folders granted)"
        case .gemini: "Not yet — Gemini CLI's sandbox comes after a check of how it relaunches itself"
        case .opencode: "No sandbox — opencode has none of its own"
        case .pi: "No sandbox — pi has none of its own"
        }
    }

    /// The launch a pane gets when `isolation` is asked for `agent`.
    package static func launch(for agent: Agent, isolation: AgentIsolation, profile: Profile) -> Launch {
        guard isolation == .sandbox else { return .none }
        return offered(agent) ? .sandboxed(profile) : .notPossible(whyNot(agent))
    }

    // MARK: Claude Code

    /// The `sandbox` block of Claude Code's settings for `profile`.
    package static func claudeSandbox(_ profile: Profile) -> [String: Any] {
        var sandbox: [String: Any] = ["enabled": true, "network": ["allowLocalBinding": profile.loopback]]
        if let info = profile.gitInfo { sandbox["filesystem"] = ["denyWrite": [info]] }
        return sandbox
    }

    /// Overterm's `--settings` file for a sandboxed launch: the hooks
    /// file's settings (`hooks`, its JSON text) with the `sandbox` block
    /// beside them. One file, so whether two `--settings` merge never matters.
    package static func claudeSettings(hooks: String?, profile: Profile) -> String {
        var settings: [String: Any] = [:]
        if let hooks, let data = hooks.data(using: .utf8), let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
            settings = object
        }
        settings["sandbox"] = claudeSandbox(profile)
        guard let data = try? JSONSerialization.data(withJSONObject: settings, options: [.sortedKeys, .withoutEscapingSlashes, .prettyPrinted]) else {
            return "{}"
        }
        return String(decoding: data, as: UTF8.self) + "\n"
    }

    /// The file's name: its content's hash, so two checkouts' files never
    /// overwrite each other under a running agent.
    package static func claudeSettingsName(_ text: String) -> String {
        let digest = SHA256.hash(data: Data(text.utf8)).prefix(6).map { String(format: "%02x", $0) }.joined()
        return "claude-sandbox-\(digest).json"
    }

    // MARK: The chip

    /// The pane chip's words and its help; nil when nothing was asked.
    package static func said(_ launch: Launch, agent: Agent? = .claude) -> (text: String, help: String)? {
        switch launch {
        case .none:
            return nil
        case .notPossible(let why):
            return ("no sandbox", why + ".")
        case .sandboxed(let profile):
            let name = agent?.productName ?? "The agent"
            var help = [
                "\(name)'s own sandbox, turned on for this launch by Overterm's settings file: its shell commands write only in this checkout, temp and the repository's shared .git — never its config, hooks or info",
                profile.loopback
                    ? "Local ports open: a dev server can listen, and every local service — another worktree's server, a database, Overterm's bridge — can be reached (agents.sandboxLoopback)"
                    : "Local ports closed: nothing can listen or reach a local service (agents.sandboxLoopback)",
                "Docker's socket and SSH's agent are out of reach; the Keychain asks before giving anything",
                "The agent itself, its MCP tools and its hooks run outside the sandbox",
                "A command that fails inside may be retried outside: \(name) asks first",
            ]
            if profile.macOSProject { help.append(buildsNote) }
            var text = "sandbox · " + (profile.loopback ? "loopback open" : "loopback closed")
            if profile.macOSProject { text += " · builds outside" }
            return (text, help.joined(separator: ". ") + ".")
        }
    }

    /// Y12, said wherever a macOS project's sandbox is.
    package static let buildsNote =
        "This is a macOS project: its builds and tests (swift build, swift test, xcodebuild) don't work inside the sandbox, so they run outside it — asked each time"

    // MARK: The checkout

    /// `folder`'s profile: its repository's `.git/info`, whether it is a
    /// macOS project, and the loopback setting.
    package static func profile(in folder: URL, loopback: Bool) -> Profile {
        let top = checkoutTop(of: folder)
        let info = top.flatMap { gitCommonDirectory(of: $0) }?.appendingPathComponent("info", isDirectory: true).standardizedFileURL.path
        return Profile(gitInfo: info, loopback: loopback, macOSProject: isMacOSProject(top ?? folder))
    }

    /// The checkout `folder` is in: the nearest folder up holding `.git`
    /// (a folder, or a linked worktree's file). Bounded, and never past `/`.
    package static func checkoutTop(of folder: URL) -> URL? {
        var current = folder.standardizedFileURL
        for _ in 0..<64 {
            if FileManager.default.fileExists(atPath: current.appendingPathComponent(".git").path) { return current }
            guard current.pathComponents.count > 1 else { return nil }
            current = current.deletingLastPathComponent()
        }
        return nil
    }

    /// The repository's shared git folder for a checkout's top: `.git`
    /// itself, or — a linked worktree — the main `.git` its gitdir's
    /// `commondir` names. Files only, no git run.
    package static func gitCommonDirectory(of top: URL) -> URL? {
        let dotGit = top.appendingPathComponent(".git")
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: dotGit.path, isDirectory: &isDirectory) else { return nil }
        if isDirectory.boolValue { return dotGit.standardizedFileURL }
        guard let text = try? String(contentsOf: dotGit, encoding: .utf8),
            let line = text.split(separator: "\n").first(where: { $0.hasPrefix("gitdir:") })
        else { return nil }
        let path = line.dropFirst("gitdir:".count).trimmingCharacters(in: .whitespaces)
        let gitdir = path.hasPrefix("/") ? URL(fileURLWithPath: path, isDirectory: true) : top.appendingPathComponent(path, isDirectory: true)
        guard let common = try? String(contentsOf: gitdir.appendingPathComponent("commondir"), encoding: .utf8) else {
            return gitdir.standardizedFileURL
        }
        let named = common.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !named.isEmpty else { return gitdir.standardizedFileURL }
        let url = named.hasPrefix("/") ? URL(fileURLWithPath: named, isDirectory: true) : gitdir.appendingPathComponent(named, isDirectory: true)
        return url.standardizedFileURL
    }

    /// A `Package.swift`, an `.xcodeproj` or an `.xcworkspace` at `top`.
    package static func isMacOSProject(_ top: URL) -> Bool {
        if FileManager.default.fileExists(atPath: top.appendingPathComponent("Package.swift").path) { return true }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: top.path)) ?? []
        return names.contains { $0.hasSuffix(".xcodeproj") || $0.hasSuffix(".xcworkspace") }
    }
}
