import CryptoKit
import Foundation

/// A task's one "Isolation" choice (Decision Y15 of
/// docs/design/sandbox/macos-analysis.md): nothing, or the agent's own
/// sandbox on this Mac, or a Linux container of its own
/// (`AgentContainerOffer`: Linux projects, Docker Desktop, Claude Code).
/// One choice, never a second switch.
package enum AgentIsolation: String, Codable, CaseIterable, Identifiable, Sendable {
    case none
    /// The agent CLI's own OS sandbox, turned on for one launch.
    case sandbox
    /// A Linux container for the task's worktree; the agent runs inside.
    case container

    package var id: String { rawValue }

    package var label: String {
        switch self {
        case .none: "None"
        case .sandbox: "Sandbox — the agent's own, on this Mac"
        case .container: "Container — Linux, in Docker Desktop"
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
/// - **Codex**: a permission profile of Overterm's in four `-c` overrides
///   for that launch (Section 11's D shape, checked with Codex 0.174.0;
///   `codexOverrides`): `permissions.overterm.extends=":workspace"`, its
///   `filesystem` granting the shared git folder and a linked worktree's
///   own gitdir writes and their `config`, `hooks`, `info` reads (Y4),
///   `network.enabled` — all or nothing (Y5): on when local ports are
///   wanted (Y6), said "network open" —, and `default_permissions`
///   picking it. The user's `~/.codex` is never written. Arguments that
///   pick Codex's sandbox themselves (`-s`, `--full-auto`, `--yolo`…) win
///   over nothing silently: the sandbox isn't added and the pane says why
///   (`codexOwnSandbox`, `Launch.conflicting`).
/// - **Gemini CLI**: stage 3, after Spike H8.
/// - **opencode, pi**: no sandbox of their own (Y3): said, never offered.
///
/// Stage 2, the same for both launches (`Profile`): the fixed list of
/// credential paths denied for reading (Y8, `credentialPaths`) — those
/// that exist —, the repository's other linked worktrees denied reading
/// and writing (`otherWorktrees`), and the bridge's token stripped from
/// the commands' environment (Y7, as Spike H6 settled it: the agent's own
/// MCP client and hooks keep it). Claude Code: `filesystem.denyRead`,
/// `denyWrite`, `credentials.envVars`; a refusal its commands met is told
/// back by a `PostToolUse` hook and shown on the pane (`refusal(in:)`).
/// Codex: `deny` entries in the profile's `filesystem`,
/// `shell_environment_policy.filters`; it tells nothing back.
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
        /// The repository's shared git folder (the main `.git`), written
        /// by git in any of its worktrees; nil outside a repository.
        package var gitCommon: String?
        /// A linked worktree's own gitdir (`.git/worktrees/<name>`), its
        /// index and `HEAD`; nil in the main checkout.
        package var gitWorktree: String?
        /// Local ports open: listening, and reaching every local service (Y6).
        package var loopback: Bool
        /// A `Package.swift` or an Xcode project at the checkout's top:
        /// its builds and tests fail inside (H4), so they run outside, asked (Y12).
        package var macOSProject: Bool
        /// Credential paths denied for reading (Y8): `credentialPaths`
        /// that exist on this Mac.
        package var credentials: [String]
        /// The repository's other linked worktrees, denied reading and
        /// writing: another task's files and secrets (`.env`) are not this
        /// one's. The main checkout isn't among them — the shared `.git`
        /// is in it; its files are outside the writable roots anyway.
        package var otherWorktrees: [String]

        package init(
            gitInfo: String? = nil, gitCommon: String? = nil, gitWorktree: String? = nil, loopback: Bool = true, macOSProject: Bool = false,
            credentials: [String] = [], otherWorktrees: [String] = []
        ) {
            self.gitInfo = gitInfo
            self.gitCommon = gitCommon
            self.gitWorktree = gitWorktree
            self.loopback = loopback
            self.macOSProject = macOSProject
            self.credentials = credentials
            self.otherWorktrees = otherWorktrees
        }

        /// Every path denied for reading, in order: credentials, then the
        /// other worktrees.
        package var deniedReads: [String] { credentials + otherWorktrees }
    }

    /// What a pane's agent was started with.
    package enum Launch: Equatable, Sendable {
        /// Not asked.
        case none
        /// In its own sandbox, made from `Profile`.
        case sandboxed(Profile)
        /// Asked, but the agent has none Overterm can turn on: why.
        case notPossible(String)
        /// Asked, but the launch's own arguments pick the agent's sandbox
        /// (the flag named): Overterm's isn't added, and the pane says so.
        case conflicting(String)
        /// In a Linux container (`AgentContainerPane`): the pane's shell
        /// is a `docker exec` into it.
        case contained(AgentContainerPane)
        /// Was in a container that a restore couldn't reach: why. The
        /// pane is this Mac's shell, nothing started in it.
        case containerGone(String)

        /// What the session keeps, so a restored pane comes back sandboxed
        /// — a conflicting one asks again, and is sandboxed once the
        /// arguments no longer pick their own.
        package var isolation: AgentIsolation? {
            switch self {
            case .sandboxed, .conflicting: .sandbox
            case .contained: .container
            case .none, .notPossible, .containerGone: nil
            }
        }
    }

    /// `facts` with every agent's sandbox switch set, for reading what a
    /// sandboxed launch adds (`added`): Claude Code's and Codex's.
    package static func asked(_ facts: AgentLaunch.Facts) -> AgentLaunch.Facts {
        var asked = facts
        if asked.claudeSandboxSettings == nil { asked.claudeSandboxSettings = "<sandbox settings>" }
        if asked.codexSandbox == nil { asked.codexSandbox = Profile() }
        return asked
    }

    /// What a sandboxed launch of `agent` adds to its line, named (its
    /// first word); nil when it adds nothing — the agent has no sandbox
    /// Overterm turns on. Made from `AgentLaunch.make`.
    package static func added(_ agent: Agent, facts: AgentLaunch.Facts = .init()) -> String? {
        var plain = facts
        // What it takes, whatever this launch's arguments say (`conflict`).
        plain.arguments = ""
        plain.taskArguments = ""
        plain.claudeSandboxSettings = nil
        plain.codexSandbox = nil
        let with = AgentLaunch.make(agent, asked(plain))
        let without = AgentLaunch.make(agent, plain)
        guard with != without else { return nil }
        let word = AgentCapabilities.added(with, over: without) ?? "its launch"
        // Codex's are all `-c`: named by what they make.
        return word == "-c" ? "a permission profile in -c overrides" : word
    }

    /// Whether New Task offers the sandbox for `agent`.
    package static func offered(_ agent: Agent) -> Bool { added(agent) != nil }

    /// Why `agent` gets none, in New Task's and Settings' words.
    package static func whyNot(_ agent: Agent) -> String {
        switch agent {
        case .claude: "Claude Code takes its sandbox for one launch"
        case .codex: "Codex takes its sandbox for one launch, as a permission profile"
        case .gemini: "Not yet — Gemini CLI's sandbox comes after a check of how it relaunches itself"
        case .opencode: "No sandbox — opencode has none of its own"
        case .pi: "No sandbox — pi has none of its own"
        }
    }

    /// The launch a pane gets when `isolation` is asked for `agent`;
    /// `arguments`: everything else on its line — the permission mode's
    /// flags, Settings ▸ Agents' and the task's arguments.
    package static func launch(for agent: Agent, isolation: AgentIsolation, profile: Profile, arguments: String = "") -> Launch {
        guard isolation == .sandbox else { return .none }
        guard offered(agent) else { return .notPossible(whyNot(agent)) }
        if let flag = conflict(agent, arguments: arguments) { return .conflicting(flag) }
        return .sandboxed(profile)
    }

    /// The flag in `arguments` that leaves no room for Overterm's sandbox:
    /// one that picks Codex's itself, or a settings file of the person's own
    /// for Claude Code, whose sandbox is in Overterm's. Nil when none does.
    package static func conflict(_ agent: Agent, arguments: String) -> String? {
        switch agent {
        case .codex: codexOwnSandbox(arguments)
        case .claude: AgentLaunch.bringsOwnSettings(arguments) ? AgentLaunch.settingsFlag : nil
        case .opencode, .pi, .gemini: nil
        }
    }

    /// Why a conflicting launch has no sandbox, in the pane's, New Task's
    /// and Settings' words.
    package static func conflictNote(_ agent: Agent, flag: String) -> String {
        let why =
            agent == .claude
            ? "name your own settings file (\(flag)), and a launch has one"
            : "pick its sandbox themselves (\(flag))"
        return "\(agent.productName)'s arguments \(why), so Overterm's isn't added and \(agent.productName) runs as they say — "
            + "remove it from the permission mode, Settings ▸ Agents' arguments or the task's to have it"
    }

    // MARK: Claude Code

    /// The `sandbox` block of Claude Code's settings for `profile`: on, or
    /// Claude Code doesn't start (`failIfUnavailable`: without it, and by
    /// default, its commands run outside a sandbox that couldn't start, or
    /// that failed later in the session, under a chip that says "sandbox"),
    /// local ports as Y6 says, `.git/info` and the other worktrees denied
    /// writes, the credentials and the other worktrees denied reads, and
    /// the bridge's token kept out of its commands' environment (Y7).
    package static func claudeSandbox(_ profile: Profile) -> [String: Any] {
        var sandbox: [String: Any] = [
            "enabled": true, "failIfUnavailable": true, "network": ["allowLocalBinding": profile.loopback],
            "credentials": ["envVars": strippedVariables.map { ["name": $0, "mode": "deny"] }],
        ]
        var filesystem: [String: Any] = [:]
        let writes = (profile.gitInfo.map { [$0] } ?? []) + profile.otherWorktrees
        if !writes.isEmpty { filesystem["denyWrite"] = writes }
        if !profile.deniedReads.isEmpty { filesystem["denyRead"] = profile.deniedReads }
        if !filesystem.isEmpty { sandbox["filesystem"] = filesystem }
        return sandbox
    }

    /// The variables a sandboxed command's environment goes without: the
    /// bridge's token (Y7). The agent keeps it — its MCP client expands it,
    /// its hooks post with it (Spike H6) — so its tools still work. A
    /// first layer, not a wall: H6 read it back out of the agent's own
    /// environment (`KERN_PROCARGS2`).
    package static let strippedVariables = [AgentHooks.tokenVariable]

    /// The hook a sandboxed launch adds to the hooks file's: each Bash
    /// command's result posted to the pane's hook address, for the
    /// refusals the sandbox made (`refusal(in:)`).
    package static let refusalHookEvent = "PostToolUse"

    /// Overterm's `--settings` file for a sandboxed launch: the hooks
    /// file's settings (`hooks`, its JSON text) with the `sandbox` block
    /// beside them, and — when there are hooks — a `PostToolUse` one for
    /// Bash, so a command the sandbox refused is said on the pane. One
    /// file, so whether two `--settings` merge never matters.
    package static func claudeSettings(hooks: String?, profile: Profile) -> String {
        var settings: [String: Any] = [:]
        if let hooks, let data = hooks.data(using: .utf8), let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
            settings = object
            var events = object["hooks"] as? [String: Any] ?? [:]
            events[refusalHookEvent] = [
                ["matcher": "Bash", "hooks": [["type": "command", "command": AgentHooks.command, "async": true, "timeout": 5]]]
            ]
            settings["hooks"] = events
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

    // MARK: Codex

    /// The permission profile's name, Overterm's in the launch's overrides.
    package static let codexProfileName = "overterm"

    /// Codex's flags that pick its sandbox, or none: with any of them the
    /// profile isn't added — which one wins over `default_permissions` was
    /// never checked, and a silent loser would say "sandbox" falsely.
    package static let codexSandboxFlags = ["-s", "--sandbox", "--full-auto", "--dangerously-bypass-approvals-and-sandbox", "--yolo"]
    /// Config keys a `-c` of the user's may set that pick or shape it.
    package static let codexSandboxKeys = ["sandbox_mode", "sandbox_workspace_write", "default_permissions", "permissions."]

    /// The first word of `arguments` that picks Codex's sandbox itself:
    /// a flag of `codexSandboxFlags` (`--sandbox=…`, `-sread-only` too),
    /// or a `-c`/`--config` setting one of `codexSandboxKeys`. Pure.
    package static func codexOwnSandbox(_ arguments: String) -> String? {
        let words = arguments.split(whereSeparator: \.isWhitespace).map { $0.trimmingCharacters(in: CharacterSet(charactersIn: "'\"")) }
        func picksKey(_ value: String) -> Bool {
            let key = value.trimmingCharacters(in: CharacterSet(charactersIn: "'\"")).prefix { $0 != "=" }.trimmingCharacters(in: .whitespaces)
            return codexSandboxKeys.contains { $0.hasSuffix(".") ? key.hasPrefix($0) : key == $0 || key.hasPrefix($0 + ".") }
        }
        for (index, word) in words.enumerated() {
            if word == "--" { return nil }
            if codexSandboxFlags.contains(word) { return word }
            if word.hasPrefix("--sandbox=") { return "--sandbox" }
            if word.hasPrefix("-s"), !word.hasPrefix("--"), word.count > 2 { return "-s" }
            if word == "-c" || word == "--config", index + 1 < words.count, picksKey(words[index + 1]) {
                return word + " " + words[index + 1].prefix { $0 != "=" }
            }
            for prefix in ["--config=", "-c="] where word.hasPrefix(prefix) {
                let value = String(word.dropFirst(prefix.count))
                if picksKey(value) { return prefix.dropLast() + " " + value.prefix { $0 != "=" } }
            }
            if word.hasPrefix("-c"), !word.hasPrefix("--"), word.count > 2, !word.hasPrefix("-c="), picksKey(String(word.dropFirst(2))) {
                return "-c " + word.dropFirst(2).prefix { $0 != "=" }
            }
        }
        return nil
    }

    /// One TOML basic string: `"` and `\` escaped, control characters as
    /// `\uXXXX`. Pure.
    package static func tomlString(_ text: String) -> String {
        var out = "\""
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case _ where scalar.value < 0x20 || scalar.value == 0x7F: out += String(format: "\\u%04X", scalar.value)
            default: out.unicodeScalars.append(scalar)
            }
        }
        return out + "\""
    }

    /// The profile's `filesystem` entries, in order: the shared git folder
    /// and a linked worktree's own gitdir written — the index, `HEAD`,
    /// objects and refs, without which no commit works (H2, columns A–C)
    /// — and the shared folder's `config`, `hooks` and `info` read (Y4,
    /// column D). In the main checkout (no gitdir of its own) its `.git`
    /// is the gitdir: granted once, the same three read. Outside a
    /// repository, none: plain `:workspace`.
    package static func codexFilesystem(_ profile: Profile) -> [(path: String, access: String)] {
        var entries: [(path: String, access: String)] = []
        if let common = profile.gitCommon {
            entries.append((common, "write"))
            if let own = profile.gitWorktree, own != common { entries.append((own, "write")) }
            let base = URL(fileURLWithPath: common, isDirectory: true)
            for name in ["config", "hooks", "info"] { entries.append((base.appendingPathComponent(name).path, "read")) }
        }
        // Stage 2: the credentials and the other worktrees, neither read nor written.
        for path in profile.deniedReads { entries.append((path, "deny")) }
        return entries
    }

    /// The `-c` that keeps the bridge's token out of Codex's commands
    /// (Y7): `shell_environment_policy`'s keyed filters, which merge with
    /// the user's own (the legacy `exclude` list given by `-c` would
    /// replace theirs). Codex's MCP client reads `bearer_token_env_var`
    /// from its own process, untouched [code, Spike H6].
    package static var codexTokenFilter: String {
        strippedVariables.map { "-c " + AgentLaunch.quoted("shell_environment_policy.filters.\($0)=\"exclude\"") }.joined(separator: " ")
    }

    /// The `-c` overrides of a sandboxed Codex launch, each one shell
    /// word: the profile extending `:workspace`, its filesystem, its
    /// network (open when local ports are wanted — Codex has no
    /// loopback-only switch without its experimental proxy, Y5), and
    /// `default_permissions` picking it. Paths are TOML strings inside a
    /// single-quoted word. Pure.
    package static func codexOverrides(_ profile: Profile) -> String {
        let name = codexProfileName
        var values = ["permissions.\(name).extends=\":workspace\""]
        let entries = codexFilesystem(profile)
        if !entries.isEmpty {
            values.append("permissions.\(name).filesystem={" + entries.map { tomlString($0.path) + "=" + tomlString($0.access) }.joined(separator: ",") + "}")
        }
        values.append("permissions.\(name).network.enabled=\(profile.loopback)")
        values.append("default_permissions=\"\(name)\"")
        return values.map { "-c " + AgentLaunch.quoted($0) }.joined(separator: " ") + " " + codexTokenFilter
    }

    // MARK: What it refused

    /// A command of a sandboxed agent that met a refusal: what failed
    /// because of the sandbox (stage 2), told back by Claude Code's
    /// `PostToolUse` hook (`AgentHooks.refusalLine`). Codex tells nothing
    /// back while it runs; its pane says nothing of this kind.
    package struct Refusal: Equatable, Sendable {
        /// The command, masked (`AgentHooks.detail`).
        package var command: String
        /// The line of its output that says so, masked.
        package var line: String
        package var at: Date
        /// How many refusals this pane has met so far, this one included.
        package var count: Int

        package init(command: String, line: String, at: Date = Date(), count: Int = 1) {
            self.command = command
            self.line = line
            self.at = at
            self.count = count
        }

        /// The header's words.
        package var text: String { count > 1 ? "refused \(count)× · \(AgentHooks.clipped(command, 40))" : "refused · \(AgentHooks.clipped(command, 40))" }

        /// The header's help: what failed, the line, and the way out (Y11).
        package func help(agent: Agent?) -> String {
            let name = agent?.productName ?? "The agent"
            return
                "Probably refused by the sandbox: \(command) — “\(line)”. Credentials (~/.ssh, ~/.aws, ~/.kube…), other worktrees, Docker's socket and anything outside this checkout are closed to its commands. \(name) may retry it outside the sandbox, asking first."
        }
    }

    // MARK: The chip

    /// The pane chip's words and its help; nil when nothing was asked.
    package static func said(_ launch: Launch, agent: Agent? = .claude) -> (text: String, help: String)? {
        switch launch {
        case .none:
            return nil
        case .notPossible(let why):
            return ("no sandbox", why + ".")
        case .conflicting(let flag):
            return ("no sandbox · \(flag)", conflictNote(agent ?? .codex, flag: flag) + ".")
        case .contained(let pane):
            return (pane.chip, pane.help)
        case .containerGone(let why):
            return (AgentContainerPane.goneChip, AgentContainerPane.goneHelp(why))
        case .sandboxed(let profile):
            let name = agent?.productName ?? "The agent"
            let codex = agent == .codex
            var help = [
                codex
                    ? "\(name)'s own sandbox, turned on for this launch by a permission profile in -c overrides: its shell commands write only in this worktree, temp and the repository's shared .git — never its config, hooks or info"
                    : "\(name)'s own sandbox, turned on for this launch by Overterm's settings file: its shell commands write only in this checkout, temp and the repository's shared .git — never its config, hooks or info",
                networkNote(agent, loopback: profile.loopback),
                codex
                    ? "Docker's socket and SSH's agent are out of reach"
                    : "Docker's socket and SSH's agent are out of reach; the Keychain asks before giving anything",
                credentialsNote(profile),
                "Overterm's bridge token isn't in its commands' environment; \(codex ? "Codex's" : "its") MCP tools still have it",
                codex ? "Codex itself and its MCP tools run outside the sandbox" : "The agent itself, its MCP tools and its hooks run outside the sandbox",
                "A command that fails inside may be retried outside: \(name) asks first",
            ]
            if profile.macOSProject { help.append(buildsNote) }
            var text = "sandbox · " + networkWords(agent, loopback: profile.loopback)
            if profile.macOSProject { text += " · builds outside" }
            return (text, help.joined(separator: ". ") + ".")
        }
    }

    /// What a launch denies its commands reading (Y8), in the chip's help.
    package static func credentialsNote(_ profile: Profile) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL.path
        let named = profile.credentials.map { $0.hasPrefix(home + "/") ? "~" + $0.dropFirst(home.count) : $0 }
        var parts: [String] = []
        if !named.isEmpty { parts.append("Its commands can't read " + named.joined(separator: ", ")) }
        if !profile.otherWorktrees.isEmpty {
            parts.append(
                "\(profile.otherWorktrees.count == 1 ? "the repository's other worktree" : "the repository's \(profile.otherWorktrees.count) other worktrees") can't be read or written")
        }
        guard !parts.isEmpty else { return "No credential folder to deny was found" }
        return parts.joined(separator: "; ")
    }

    /// The chip's network words: Claude Code opens local ports alone;
    /// Codex can only open the whole network (Y5), so it says so.
    package static func networkWords(_ agent: Agent?, loopback: Bool) -> String {
        agent == .codex ? (loopback ? "network open" : "network closed") : (loopback ? "loopback open" : "loopback closed")
    }

    /// What the network setting means for `agent`, in the chip's help and
    /// New Task's note.
    package static func networkNote(_ agent: Agent?, loopback: Bool) -> String {
        if agent == .codex {
            return loopback
                ? "The network is open: Codex has no switch for local ports alone, so a dev server can listen, and every local service — another worktree's server, a database, Overterm's bridge — and the internet can be reached; the Keychain asks before giving anything (agents.sandboxLoopback)"
                : "The network is closed: nothing listens, nothing local or remote is reached — installs from a registry and the Keychain fail inside (agents.sandboxLoopback)"
        }
        return loopback
            ? "Local ports open: a dev server can listen, and every local service — another worktree's server, a database, Overterm's bridge — can be reached (agents.sandboxLoopback)"
            : "Local ports closed: nothing can listen or reach a local service (agents.sandboxLoopback)"
    }

    /// Y12, said wherever a macOS project's sandbox is.
    package static let buildsNote =
        "This is a macOS project: its builds and tests (swift build, swift test, xcodebuild) don't work inside the sandbox, so they run outside it — asked each time"

    // MARK: The checkout

    /// `folder`'s profile: its repository's shared git folder and
    /// `.git/info`, a linked worktree's own gitdir, whether it is a macOS
    /// project, and the loopback setting.
    /// `home`: whose credential paths are denied (the account's, but in
    /// a test).
    package static func profile(
        in folder: URL, loopback: Bool, home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> Profile {
        let top = checkoutTop(of: folder)
        let dirs = top.flatMap { gitDirectories(of: $0) }
        let common = dirs?.common.standardizedFileURL
        let own = dirs.flatMap { $0.gitdir.standardizedFileURL == $0.common.standardizedFileURL ? nil : $0.gitdir.standardizedFileURL }
        let credentials = credentialPaths(home: home).filter { FileManager.default.fileExists(atPath: $0) }
        let others = common.map { otherWorktrees(common: $0, except: top ?? folder) } ?? []
        return Profile(
            gitInfo: common?.appendingPathComponent("info", isDirectory: true).standardizedFileURL.path, gitCommon: common?.path,
            gitWorktree: own?.path, loopback: loopback, macOSProject: isMacOSProject(top ?? folder), credentials: credentials,
            otherWorktrees: others)
    }

    /// Y8's fixed list under `home`, the same for every agent that takes
    /// it: SSH's keys, the clouds' and the clusters' credentials, `gh`'s
    /// token, Docker's config, `.netrc`, and the Keychains' files (the
    /// Keychain itself asks before giving anything: Y9). Pure.
    package static func credentialPaths(home: URL) -> [String] {
        [
            ".ssh", ".aws", ".kube", ".config/gh", ".config/gcloud", ".azure", ".docker/config.json", ".netrc", ".git-credentials",
            "Library/Keychains",
        ].map { home.appendingPathComponent($0).standardizedFileURL.path }
    }

    /// The repository's linked worktrees but the one at `top`: each named
    /// by its gitdir's `gitdir` file (`<worktree>/.git`) under the shared
    /// folder's `worktrees/`, those still there. Files only, no git run;
    /// bounded.
    package static func otherWorktrees(common: URL, except top: URL) -> [String] {
        let base = common.appendingPathComponent("worktrees", isDirectory: true)
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: base.path)) ?? []).sorted().prefix(256)
        let own = top.standardizedFileURL.resolvingSymlinksInPath().path
        var found: [String] = []
        for name in names {
            guard let text = try? String(contentsOf: base.appendingPathComponent(name).appendingPathComponent("gitdir"), encoding: .utf8) else {
                continue
            }
            let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard line.hasPrefix("/") else { continue }
            let folder = URL(fileURLWithPath: line).deletingLastPathComponent().standardizedFileURL
            guard FileManager.default.fileExists(atPath: folder.path), folder.resolvingSymlinksInPath().path != own else { continue }
            found.append(folder.path)
        }
        return found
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
    package static func gitCommonDirectory(of top: URL) -> URL? { gitDirectories(of: top)?.common.standardizedFileURL }

    /// A checkout's gitdir (its `.git` folder, or the one its `.git` file
    /// names) and the shared folder (`commondir`, else the gitdir).
    package static func gitDirectories(of top: URL) -> (gitdir: URL, common: URL)? {
        let dotGit = top.appendingPathComponent(".git")
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: dotGit.path, isDirectory: &isDirectory) else { return nil }
        if isDirectory.boolValue { return (dotGit.standardizedFileURL, dotGit.standardizedFileURL) }
        guard let text = try? String(contentsOf: dotGit, encoding: .utf8),
            let line = text.split(separator: "\n").first(where: { $0.hasPrefix("gitdir:") })
        else { return nil }
        let path = line.dropFirst("gitdir:".count).trimmingCharacters(in: .whitespaces)
        let gitdir = (path.hasPrefix("/") ? URL(fileURLWithPath: path, isDirectory: true) : top.appendingPathComponent(path, isDirectory: true))
            .standardizedFileURL
        guard let common = try? String(contentsOf: gitdir.appendingPathComponent("commondir"), encoding: .utf8) else { return (gitdir, gitdir) }
        let named = common.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !named.isEmpty else { return (gitdir, gitdir) }
        let url = named.hasPrefix("/") ? URL(fileURLWithPath: named, isDirectory: true) : gitdir.appendingPathComponent(named, isDirectory: true)
        return (gitdir, url.standardizedFileURL)
    }

    /// A `Package.swift`, an `.xcodeproj` or an `.xcworkspace` at `top`.
    package static func isMacOSProject(_ top: URL) -> Bool {
        if FileManager.default.fileExists(atPath: top.appendingPathComponent("Package.swift").path) { return true }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: top.path)) ?? []
        return names.contains { $0.hasSuffix(".xcodeproj") || $0.hasSuffix(".xcworkspace") }
    }
}
