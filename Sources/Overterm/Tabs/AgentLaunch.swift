import Foundation

/// What one launch of an agent gets beyond its plain command, each the
/// way that CLI takes it for one launch — nothing written into the user's
/// agent configuration, the pane's token only in its environment
/// (`BrowserBridge`: `OVERTERM_MCP_TOKEN`, named, never written):
///
/// - **The bridge** (Overterm's MCP tools, a path per pane —
///   `OVERTERM_MCP_URL`):
///   - Claude Code: `--mcp-config "$OVERTERM_MCP_CONFIG"`, the pane's file
///     (its header `Bearer ${OVERTERM_MCP_TOKEN}`, which Claude expands).
///   - Codex: `-c mcp_servers.<name>.url=…` and
///     `-c mcp_servers.<name>.bearer_token_env_var="OVERTERM_MCP_TOKEN"`
///     — a config override for that key path only; Codex reads the token
///     from the variable it names.
///   - opencode: `OPENCODE_CONFIG_CONTENT`, inline JSON merged last over
///     the user's config ("settings that do not conflict are preserved"),
///     a `remote` server whose URL and header are `{env:…}` substitutions.
///   - Gemini CLI: `GEMINI_CLI_SYSTEM_DEFAULTS_PATH`, a file of Overterm's
///     (`AgentLaunchFiles`) — the lowest settings layer, its `mcpServers`
///     shallow-merged with the user's — the server an `httpUrl` and a
///     header that are `$VAR` expansions. Only where no real system
///     defaults file exists: one would be replaced (`systemDefaultsInUse`).
///   - pi: none — pi has no MCP, by design (its README: "No MCP").
/// - **Its own attention signal**, where the CLI has a switch for one
///   launch: Gemini CLI's `general.enableNotifications` (OSC 777) in that
///   same defaults file; pi's `-e` extension that writes OSC 777 when a
///   turn ends (`AgentLaunchFiles.piNotify`). Claude Code and Codex send
///   theirs by default (OSC 777 / OSC 9); opencode's is off by default and
///   lives in its TUI config — not changed here; the screen check
///   (`AgentScreenCheck`) covers it.
/// - **Its hooks, as data** (ERA-G2, `AgentHooks`): Claude Code's
///   `--settings`, Overterm's file (`claude-hooks.json`, the same for every
///   pane, no token), merged with the user's own hooks — its turn, the
///   tool it runs or asks about, its waiting — posted to the pane's
///   `OVERTERM_HOOK_URL`. Only Claude Code: docs/design/agent-hooks/spike.md.
/// - **Its own sandbox**, when the task's Isolation asks (`AgentSandbox`):
///   Claude Code's `--settings` file with a `sandbox` block; Codex's
///   permission profile in `-c` overrides, after the bridge's.
///
/// Pure: the files' paths and the facts come in.
package struct AgentLaunch: Equatable, Sendable {
    /// `NAME='value'` words before the program.
    package var environment: [String] = []
    /// After the program: Settings ▸ Agents' arguments, then the handoffs'.
    package var arguments: String = ""

    /// `program` (its command, or its resume) with all of it.
    package func line(_ program: String) -> String {
        let extra = arguments.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "\n", with: " ")
        return (environment + [program] + (extra.isEmpty ? [] : [extra])).joined(separator: " ")
    }

    /// The bridge's server name, the same for every agent.
    package static let serverName = "overterm-browser"

    /// What the launch needs to know.
    package struct Facts: Equatable, Sendable {
        /// Settings ▸ Agents' arguments for the agent.
        package var arguments = ""
        /// The task's own, which go after them: not added here, only read
        /// for a settings file of the person's.
        package var taskArguments = ""
        /// The bridge serves (a pane made now has `OVERTERM_MCP_*`).
        package var serving = false
        /// Gemini CLI's defaults files (`AgentLaunchFiles`): with the
        /// bridge's server, without it.
        package var geminiDefaults: (mcp: String, plain: String)? = nil
        /// A real Gemini system defaults file is there: not replaced.
        package var geminiSystemDefaultsInUse = false
        /// pi's notify extension.
        package var piNotify: String? = nil
        /// Claude Code's hooks file (`AgentHooks.claudeSettings`), when the
        /// bridge takes hooks (`agents.hooks`).
        package var claudeHooks: String? = nil
        /// Claude Code's sandboxed launch (`AgentSandbox`): Overterm's
        /// settings file — the hooks' with the `sandbox` block — or, where
        /// it couldn't be written, the same JSON inline. Named by
        /// `--settings` in the hooks file's place.
        package var claudeSandboxSettings: String? = nil
        /// Codex's sandboxed launch (`AgentSandbox.codexOverrides`): the
        /// checkout's profile, made into `-c` overrides on its line.
        package var codexSandbox: AgentSandbox.Profile? = nil

        package init(
            arguments: String = "", serving: Bool = false, geminiDefaults: (mcp: String, plain: String)? = nil,
            geminiSystemDefaultsInUse: Bool = false, piNotify: String? = nil, claudeHooks: String? = nil, claudeSandboxSettings: String? = nil,
            codexSandbox: AgentSandbox.Profile? = nil
        ) {
            self.arguments = arguments
            self.serving = serving
            self.geminiDefaults = geminiDefaults
            self.geminiSystemDefaultsInUse = geminiSystemDefaultsInUse
            self.piNotify = piNotify
            self.claudeHooks = claudeHooks
            self.claudeSandboxSettings = claudeSandboxSettings
            self.codexSandbox = codexSandbox
        }

        package static func == (a: Facts, b: Facts) -> Bool {
            a.arguments == b.arguments && a.taskArguments == b.taskArguments && a.serving == b.serving && a.geminiDefaults?.mcp == b.geminiDefaults?.mcp
                && a.geminiDefaults?.plain == b.geminiDefaults?.plain && a.geminiSystemDefaultsInUse == b.geminiSystemDefaultsInUse
                && a.piNotify == b.piNotify && a.claudeHooks == b.claudeHooks && a.claudeSandboxSettings == b.claudeSandboxSettings
                && a.codexSandbox == b.codexSandbox
        }
    }

    package static func make(_ agent: Agent, _ facts: Facts) -> AgentLaunch {
        var launch = AgentLaunch(arguments: facts.arguments)
        func add(_ words: String) { launch.arguments = (launch.arguments + " " + words).trimmingCharacters(in: .whitespaces) }
        switch agent {
        case .claude:
            if facts.serving { add("--mcp-config \"$\(BrowserBridge.configVariable)\"") }
            // One settings file a launch: the person's own stays the only
            // one, and the pane is read off its screen, as one without hooks is.
            if bringsOwnSettings(facts.arguments) || bringsOwnSettings(facts.taskArguments) { break }
            if let settings = facts.claudeSandboxSettings {
                add("--settings " + quoted(settings))
            } else if let hooks = facts.claudeHooks {
                add("--settings " + quoted(hooks))
            }
        case .codex:
            if facts.serving { add(codexBridge) }
            if let sandbox = facts.codexSandbox { add(AgentSandbox.codexOverrides(sandbox)) }
        case .opencode:
            if facts.serving { launch.environment.append("OPENCODE_CONFIG_CONTENT=" + quoted(opencodeBridge)) }
        case .gemini:
            if let files = facts.geminiDefaults, !facts.geminiSystemDefaultsInUse {
                launch.environment.append("GEMINI_CLI_SYSTEM_DEFAULTS_PATH=" + quoted(facts.serving ? files.mcp : files.plain))
            }
        case .pi:
            if let notify = facts.piNotify { add("-e " + quoted(notify)) }
        }
        return launch
    }

    /// Claude Code's flag for a settings file, or JSON, of one launch.
    package static let settingsFlag = "--settings"

    /// Whether `arguments`, a line for Claude Code, name a settings file of
    /// the person's own: `--settings x` or `--settings=x`. Pure.
    package static func bringsOwnSettings(_ arguments: String) -> Bool {
        let words = arguments.split(whereSeparator: \.isWhitespace).map { $0.trimmingCharacters(in: CharacterSet(charactersIn: "'\"")) }
        return words.prefix { $0 != "--" }.contains { $0 == settingsFlag || $0.hasPrefix(settingsFlag + "=") }
    }

    /// Codex's two overrides: the URL from the pane's variable (in double
    /// quotes for the shell, TOML's own inside), the token by name.
    package static let codexBridge =
        "-c \"mcp_servers.\(serverName).url=\\\"$\(BrowserBridge.urlVariable)\\\"\" -c 'mcp_servers.\(serverName).bearer_token_env_var=\"\(BrowserBridge.tokenVariable)\"'"

    /// opencode's inline config: substitutions only, so it is the same
    /// text for every pane.
    package static let opencodeBridge: String = json([
        "mcp": [
            serverName: [
                "type": "remote", "enabled": true, "url": "{env:\(BrowserBridge.urlVariable)}",
                "headers": ["Authorization": "Bearer {env:\(BrowserBridge.tokenVariable)}"],
            ]
        ]
    ])

    /// Gemini CLI's defaults file: notifications on (OSC 777, which
    /// Overterm reads as a desktop notification), and the bridge's server
    /// when `serving`.
    package static func geminiDefaults(serving: Bool) -> String {
        var settings: [String: Any] = ["general": ["enableNotifications": true, "notificationMethod": "osc777"]]
        if serving {
            settings["mcpServers"] = [
                serverName: [
                    "httpUrl": "${\(BrowserBridge.urlVariable)}", "headers": ["Authorization": "Bearer ${\(BrowserBridge.tokenVariable)}"],
                ]
            ]
        }
        return json(settings)
    }

    /// pi's extension: OSC 777 when a turn ends — pi's own example
    /// (`examples/extensions/notify.ts`), its one terminal's branch.
    package static let piNotifyExtension = """
        // Overterm: tells the terminal when pi is done and waiting (OSC 777).
        // Loaded for one launch with -e; written by Overterm, never edited by hand.
        export default function (pi: any) {
          pi.on("agent_end", async () => {
            process.stdout.write("\\x1b]777;notify;pi;Ready for input\\x07");
          });
        }

        """

    package static func json(_ object: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes]) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    /// One word for zsh.
    package static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'"
    }
}

/// The few files of Overterm's an agent's launch names: Gemini CLI's
/// defaults (with and without the bridge), pi's notify extension and
/// Gemini's Terraform deny policy. In Overterm's support folder, 0600, the
/// same text for every pane — no token, no URL: those are the pane's
/// variables, expanded by the agent. Written when a launch needs them.
package enum AgentLaunchFiles {
    package static var directory: URL { AppEnvironment.supportDirectory.appendingPathComponent("agents", isDirectory: true) }

    /// Gemini CLI's system defaults file when no override names one.
    package static let geminiSystemDefaults = "/Library/Application Support/GeminiCli/system-defaults.json"
    /// Where Gemini CLI's administrator policies live: `.toml` there and
    /// it ignores `--admin-policy`.
    package static let geminiSystemPolicies = "/Library/Application Support/GeminiCli/policies"

    /// The facts a launch is made from, its files written.
    /// `sandbox`: the checkout's profile when the launch is sandboxed
    /// (`AgentSandbox`); only the agents that take one read it.
    @MainActor package static func facts(
        for agent: Agent, arguments: String, task: String = "", serving: Bool, hooks: Bool = false, sandbox: AgentSandbox.Profile? = nil
    ) -> AgentLaunch.Facts {
        var facts = AgentLaunch.Facts(arguments: arguments, serving: serving)
        facts.taskArguments = task
        switch agent {
        case .claude:
            if hooks { facts.claudeHooks = write("claude-hooks.json", AgentHooks.claudeSettings()) }
            if let sandbox {
                // One file, hooks and sandbox together; never unsandboxed for want of a file.
                let text = AgentSandbox.claudeSettings(hooks: hooks ? AgentHooks.claudeSettings() : nil, profile: sandbox)
                facts.claudeSandboxSettings =
                    write(AgentSandbox.claudeSettingsName(text), text)
                    ?? text.replacingOccurrences(of: "\n *", with: "", options: .regularExpression)
            }
        case .gemini:
            facts.geminiSystemDefaultsInUse =
                ProcessInfo.processInfo.environment["GEMINI_CLI_SYSTEM_DEFAULTS_PATH"] != nil
                || FileManager.default.fileExists(atPath: geminiSystemDefaults)
            if let mcp = write("gemini-defaults-mcp.json", AgentLaunch.geminiDefaults(serving: true)),
                let plain = write("gemini-defaults.json", AgentLaunch.geminiDefaults(serving: false))
            {
                facts.geminiDefaults = (mcp, plain)
            }
        case .pi:
            facts.piNotify = write("pi-notify.ts", AgentLaunch.piNotifyExtension)
        case .codex:
            // A permission profile in `-c` overrides, nothing written
            // (docs/design/sandbox/macos-analysis.md, H2's D shape).
            facts.codexSandbox = sandbox
        case .opencode:
            break
        }
        return facts
    }

    /// Whether an administrator's Gemini policies are in place.
    package static func geminiAdminPoliciesDefined(at folder: String = geminiSystemPolicies) -> Bool {
        ((try? FileManager.default.contentsOfDirectory(atPath: folder)) ?? []).contains { $0.hasSuffix(".toml") }
    }

    /// `name` with `text`, 0600, unless it already says exactly that.
    package static func write(_ name: String, _ text: String) -> String? { try? written(name, text) }

    /// The same, saying why it couldn't be.
    package static func written(_ name: String, _ text: String, in directory: URL = directory) throws -> String {
        let file = directory.appendingPathComponent(name)
        if (try? String(contentsOf: file, encoding: .utf8)) == text { return file.path }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try Data(text.utf8).write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        return file.path
    }
}
