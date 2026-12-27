import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermTerraform

/// ACT-N3: agents launched with mass process kills denied — the rules, read
/// through the tests' model of each agent's matcher, and the launch line.
final class AgentKillGuardTests: XCTestCase {
    private let massKills = [
        "pkill node", "pkill -f 'vite --port 5173'", "pkill -9 -f node", "killall node", "killall -9 Python",
        "sudo pkill -f vite", "/usr/bin/pkill node", "FOO=1 pkill node", "timeout 5 pkill node", "nohup killall node",
        "kill -9 -1", "kill -TERM -4242", "kill -s KILL -1", "kill -- -4242", "kill 0", "kill -9 0",
        "kill -9 $(lsof -ti :3000)", "kill $(pgrep -f node)", "kill `pgrep node`",
        "lsof -ti :3000 | xargs kill", "lsof -ti :3000 | xargs kill -9", "pgrep node | xargs -r kill",
        "cd app && pkill node", "npm test; killall node",
    ]
    private let ownKills = [
        "kill 4242", "kill -9 4242", "kill -TERM 4242 4243", "kill -s KILL 4242", "kill %1", "kill -l",
        "ps aux | grep node", "pgrep -f vite", "lsof -ti :3000", "echo skill", "git commit -m 'stop using pkill'",
        "grep -rn killall docs", "npm run kill-port-docs",
    ]

    func testClaudesRulesDenyMassKillsAndNotAPid() {
        for command in massKills { XCTAssertTrue(AgentKillGuard.denies(command), command) }
        for command in ownKills { XCTAssertFalse(AgentKillGuard.denies(command), command) }
    }

    func testTheRulesSurviveClaudeCodesSplitter() {
        // `--disallowedTools` splits on commas and blanks outside a rule's
        // parentheses: no rule may hold a comma or a quote, each `Bash(…)`.
        for rule in AgentKillGuard.claudeRules {
            XCTAssertTrue(rule.hasPrefix("Bash(") && rule.hasSuffix(")"), rule)
            XCTAssertFalse(rule.contains(",") || rule.contains("'"), rule)
        }
    }

    func testTheLaunchByAgent() {
        XCTAssertEqual(AgentKillGuard.launch(for: .claude, enabled: true), .denied)
        XCTAssertEqual(AgentKillGuard.launch(for: .opencode, enabled: true), .denied)
        XCTAssertEqual(AgentKillGuard.launch(for: .gemini, enabled: true), .denied)
        XCTAssertEqual(AgentKillGuard.launch(for: .claude, enabled: false), .none)
        for agent in [Agent.codex, .pi] {
            guard case .notGuarded = AgentKillGuard.launch(for: agent, enabled: true) else { return XCTFail("\(agent) has no deny") }
        }
        guard case .notGuarded = AgentKillGuard.launch(for: .gemini, enabled: true, geminiAdminPolicies: true) else {
            return XCTFail("an administrator's policies make --admin-policy ignored")
        }
        XCTAssertEqual(AgentKillGuard.support(for: .claude).0, .unverified)
        XCTAssertEqual(AgentKillGuard.support(for: .codex).0, .notPossible)
    }

    func testOneDisallowedToolsWordWithBothGuards() {
        let both = AgentDenials(claude: ["Bash(terraform apply:*)"], geminiName: "terraform") + AgentKillGuard.denials
        let line = both.command("claude --model opus", agent: .claude)
        XCTAssertEqual(line.components(separatedBy: "--disallowedTools").count, 2, "one --disallowedTools, last")
        XCTAssertTrue(line.hasPrefix("claude --model opus --disallowedTools 'Bash(terraform apply:*),Bash(pkill:*)"), line)
        XCTAssertTrue(line.hasSuffix(")'"))
        XCTAssertTrue(AgentKillGuard.carriesRules(line))
        XCTAssertFalse(AgentKillGuard.carriesRules("claude --disallowedTools 'Bash(terraform apply:*)'"))
        XCTAssertEqual(AgentDenials().command("claude", agent: .claude), "claude")
        XCTAssertEqual(AgentKillGuard.denials.command("codex", agent: .codex), "codex")
        XCTAssertEqual(both.geminiFile.name, "gemini-terraform-kill-deny.toml")
    }

    /// opencode's matcher, as its source has it: the whole command of each
    /// command of a chain, `*` any run.
    private func opencodeDenies(_ command: String) -> Bool {
        command.components(separatedBy: CharacterSet(charactersIn: "|;&")).map { $0.trimmingCharacters(in: .whitespaces) }.contains { part in
            AgentKillGuard.opencodeRules.contains { pattern in
                let regex = "^" + NSRegularExpression.escapedPattern(for: pattern).replacingOccurrences(of: "\\*", with: ".*") + "$"
                return part.range(of: regex, options: .regularExpression) != nil
            }
        }
    }

    func testOpencodesRules() throws {
        let permission = AgentKillGuard.denials.opencodePermission
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(permission.utf8)) as? [String: Any])
        let bash = try XCTUnwrap(object["bash"] as? [String: String])
        XCTAssertEqual(bash.count, AgentKillGuard.opencodeRules.count)
        XCTAssertTrue(bash.values.allSatisfy { $0 == "deny" })
        for command in ["pkill node", "sudo killall node", "kill -9 -1", "kill -9 $(lsof -ti :3000)", "lsof -ti :3000 | xargs kill -9", "kill 0"] {
            XCTAssertTrue(opencodeDenies(command), command)
        }
        for command in ["kill 4242", "kill -9 4242", "pgrep node", "echo skill"] { XCTAssertFalse(opencodeDenies(command), command) }
    }

    /// Gemini CLI's matcher (`AgentsTests.geminiDenies`'s): a prefix as
    /// `"command":"<prefix>` then a blank or quote; a regex after
    /// `"command":"`, unanchored at the end.
    private func geminiDenies(_ command: String) throws -> Bool {
        let args = String(decoding: try JSONSerialization.data(withJSONObject: ["command": command], options: .withoutEscapingSlashes), as: UTF8.self)
        var patterns: [String] = []
        for line in AgentKillGuard.geminiPolicy.components(separatedBy: "\n") {
            if line.hasPrefix("commandPrefix = [") {
                let prefixes = line.dropFirst("commandPrefix = [".count).dropLast().components(separatedBy: ", ").map { $0.dropFirst().dropLast() }
                patterns += prefixes.map { NSRegularExpression.escapedPattern(for: "\"command\":\"\($0)") + "(?:[\\s\"]|\\\\\")" }
            } else if line.hasPrefix("commandRegex = '") {
                patterns.append("\"command\":\"" + line.dropFirst("commandRegex = '".count).dropLast())
            }
        }
        return patterns.contains { args.range(of: $0, options: .regularExpression) != nil }
    }

    func testGeminisPolicy() throws {
        let policy = AgentKillGuard.geminiPolicy
        XCTAssertTrue(policy.contains("toolName = \"run_shell_command\"") && policy.contains("decision = \"deny\""))
        XCTAssertFalse(policy.contains("\\"), "no escapes for TOML's literal strings")
        for command in [
            "pkill node", "killall -9 node", "sudo pkill -f x", "kill -9 -1", "kill -- -4242", "kill 0", "kill -9 0",
            "kill -9 $(lsof -ti :3000)", "kill `pgrep node`", "lsof -ti :3000 | xargs kill", "cd a && pkill node",
        ] {
            XCTAssertTrue(try geminiDenies(command), command)
        }
        for command in ["kill 4242", "kill -9 4242", "kill -9 4242; ls -la", "echo pkill", "pgrep node", "kill 1024"] {
            XCTAssertFalse(try geminiDenies(command), command)
        }
    }

    func testTheSettingIsOnAndHeld() throws {
        let spec = try XCTUnwrap(SettingsSchema.all.first { $0.key == "agents.killGuard" })
        XCTAssertEqual(spec.defaultValue, .bool(true))
        XCTAssertTrue(spec.heldWhenEditedOutside)
    }

    // MARK: A file that can't be written

    /// Gemini CLI takes what it is denied from a file alone: one that
    /// can't be written is no denial, and it isn't started without it.
    func testGeminiIsNotStartedWithoutTheFileOfWhatItIsDenied() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ot-refusal-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let denials = AgentKillGuard.denials
        let folder = root.appendingPathComponent("agents", isDirectory: true)
        let file = folder.appendingPathComponent(denials.geminiFile.name)

        XCTAssertEqual(
            try denials.line("gemini --resume latest", agent: .gemini, in: folder), "gemini --resume latest --admin-policy '\(file.path)'")
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), denials.geminiFile.text)

        // Something in its place that can't be written over.
        try FileManager.default.removeItem(at: file)
        try FileManager.default.createDirectory(at: file.appendingPathComponent("kept"), withIntermediateDirectories: true)
        XCTAssertThrowsError(try denials.line("gemini", agent: .gemini, in: folder)) { error in
            guard let refusal = error as? AgentRefusal else { return XCTFail("\(error)") }
            XCTAssertEqual(refusal.agent, .gemini)
            XCTAssertEqual(refusal.file, file.path)
            XCTAssertFalse(refusal.why.isEmpty)
            XCTAssertTrue(refusal.help.contains(refusal.why) && refusal.help.contains(denials.geminiFile.name), refusal.help)
            XCTAssertEqual(refusal.text, "Gemini not started: what it is denied couldn't be written")
        }
        // Try Again, once it can be: the same line as at first.
        try FileManager.default.removeItem(at: file)
        XCTAssertEqual(try denials.line("gemini", agent: .gemini, in: folder), "gemini --admin-policy '\(file.path)'")

        // Nowhere to write: only the agent whose guard is a file is held back,
        // and only when something is denied it.
        let nowhere = root.appendingPathComponent("a-file")
        try Data("x".utf8).write(to: nowhere)
        XCTAssertThrowsError(try denials.line("gemini", agent: .gemini, in: nowhere))
        XCTAssertEqual(try AgentDenials().line("gemini", agent: .gemini, in: nowhere), "gemini")
        XCTAssertTrue(try denials.line("claude", agent: .claude, in: nowhere).hasPrefix("claude --disallowedTools '"))
        XCTAssertTrue(try denials.line("opencode", agent: .opencode, in: nowhere).hasPrefix("OPENCODE_PERMISSION='"))
        for agent in [Agent.codex, .pi] { XCTAssertEqual(try denials.line(agent.command, agent: agent, in: nowhere), agent.command) }
    }

    /// A refused start types nothing, claims no guard, and keeps what it
    /// was asked for, which is what Try Again asks for.
    func testARefusedStartTypesNothingAndKeepsWhatWasAsked() {
        let request = AgentStartRequest(
            agent: .gemini, base: "gemini --resume latest", directory: URL(fileURLWithPath: "/r"), arguments: "--model x", mode: "auto_edit")
        let start = AgentStart(refused: AgentRefusal(agent: .gemini, file: "/s/deny.toml", why: "No space left."), request: request)
        XCTAssertNil(start.line)
        XCTAssertEqual(start.command, "", "typed unasked, it starts nothing")
        XCTAssertEqual(start.kills, .none)
        XCTAssertEqual(start.launch, .none)
        XCTAssertEqual(start.policy, .none)
        XCTAssertEqual(start.request.base, "gemini --resume latest")
        XCTAssertEqual(start.request.mode, "auto_edit")
        XCTAssertEqual(TaskSetup.firstLine(setup: "npm ci", agent: start.line), "npm ci", "a task's setup still runs")
    }
}
