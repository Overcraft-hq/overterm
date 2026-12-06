import Foundation

/// What an agent's own hooks tell Overterm about one pane (ERA-G2): its
/// turn began, a tool is about to run, it asks to run one, it waits, its
/// turn ended — as data, not read off the screen. The screen check
/// (`AgentScreenCheck`) stays the fallback for every agent and every pane
/// whose hooks say nothing.
///
/// Claude Code only (docs/design/agent-hooks/spike.md): started from
/// Overterm it gets `--settings <file>` — Overterm's file, the same for
/// every pane, merged with the user's own hooks (checked against 2.1.322:
/// both the user's and the launch's fire), nothing written into
/// `~/.claude`. Each hook is `async` (it never holds the agent up and can
/// decide nothing) and runs `command`: a fixed line that posts the hook's
/// stdin to the pane's own path on the bridge (`OVERTERM_HOOK_URL`) with
/// the pane's token, read from `OVERTERM_MCP_TOKEN` and handed to curl on
/// its stdin — never in a file, never in an argument. Pure.
package enum AgentHooks {
    /// The pane's hook address, beside its MCP one (`BrowserBridge`).
    package static let urlVariable = "OVERTERM_HOOK_URL"

    /// Claude Code's events Overterm listens to.
    package static let claudeEvents = ["UserPromptSubmit", "PreToolUse", "PermissionRequest", "Notification", "Stop"]

    /// The one line every hook runs. Its stdin (the hook's JSON) moves to
    /// fd 3; curl reads its config — the Authorization header, the token
    /// expanded by the shell's builtin `printf` — on stdin and the body
    /// from fd 3. Exits 0 whatever happens: exit 2 from a PreToolUse hook
    /// would block the tool. Nothing when the pane has no hook address.
    package static let command =
        "[ -n \"$\(urlVariable)\" ] && [ -n \"$\(tokenVariable)\" ] && { exec 3<&0; printf 'header = \"Authorization: Bearer %s\"\\n' \"$\(tokenVariable)\" | curl -s -m 2 -o /dev/null -K - -H 'Content-Type: application/json' -H 'Expect:' --data-binary @/dev/fd/3 \"$\(urlVariable)\"; }; exit 0"

    /// The pane's token's variable (`BrowserBridge.tokenVariable`).
    package static let tokenVariable = "OVERTERM_MCP_TOKEN"

    /// Claude Code's `--settings` file: each event, every tool, the line above.
    package static func claudeSettings() -> String {
        var hooks: [String: Any] = [:]
        for event in claudeEvents {
            var entry: [String: Any] = ["hooks": [["type": "command", "command": command, "async": true, "timeout": 5]]]
            if event == "PreToolUse" || event == "PermissionRequest" { entry["matcher"] = "*" }
            hooks[event] = [entry]
        }
        let object: [String: Any] = ["hooks": hooks]
        guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes, .prettyPrinted]) else {
            return "{}"
        }
        return String(decoding: data, as: UTF8.self) + "\n"
    }

    /// One hook's news.
    package enum Event: Equatable, Sendable {
        /// A prompt was sent: a turn begins.
        case turnStarted
        /// A tool is about to run (asked and allowed, or allowed outright).
        case toolStarting(Tool)
        /// It asks the person to allow a tool.
        case asks(Tool)
        /// It waits: for a permission (`asking`), or for a prompt.
        case waits(asking: Bool, message: String)
        /// The turn ended; its last words' first line, masked.
        case turnEnded(String?)
        /// A command finished with what looks like a sandbox's refusal
        /// (`refusalLine`): the command, and that line, masked. Only a
        /// sandboxed launch's settings ask for this hook (`AgentSandbox`).
        case refused(Tool, line: String)
    }

    /// A tool, as a card says it: its name and what it acts on, masked.
    package struct Tool: Equatable, Sendable {
        package var name: String
        package var detail: String?

        package init(name: String, detail: String? = nil) {
            self.name = name
            self.detail = detail
        }

        /// "Bash: npm test", "Edit: Sources/App.swift", "WebFetch".
        package var text: String { detail.map { "\(name): \($0)" } ?? name }
    }

    /// The longest detail or message kept.
    package static let limit = 200

    /// A hook's JSON (Claude Code's: `hook_event_name`, `tool_name`,
    /// `tool_input`, `notification_type`, `last_assistant_message`) as an
    /// event, nil for one Overterm doesn't use or can't read.
    package static func parse(_ data: Data) -> Event? {
        guard data.count <= 1 << 20, let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let name = object["hook_event_name"] as? String
        else { return nil }
        func tool() -> Tool? {
            guard let tool = object["tool_name"] as? String, !tool.isEmpty else { return nil }
            return Tool(name: clipped(tool, 60), detail: detail(tool: tool, input: object["tool_input"] as? [String: Any] ?? [:]))
        }
        switch name {
        case "UserPromptSubmit": return .turnStarted
        case "PreToolUse": return tool().map { .toolStarting($0) }
        case "PermissionRequest": return tool().map { .asks($0) }
        case "Notification":
            let kind = object["notification_type"] as? String ?? ""
            let message = clipped(object["message"] as? String ?? "", limit)
            switch kind {
            case "permission_prompt", "elicitation_dialog": return .waits(asking: true, message: message)
            case "idle_prompt": return .waits(asking: false, message: message)
            default: return nil
            }
        case "PostToolUse":
            guard object["tool_name"] as? String == "Bash", let tool = tool() else { return nil }
            let response = object["tool_response"]
            let text: String
            if let fields = response as? [String: Any] {
                text = [fields["stdout"], fields["stderr"]].compactMap { $0 as? String }.joined(separator: "\n")
            } else {
                text = response as? String ?? ""
            }
            return refusalLine(in: text).map { .refused(tool, line: $0) }
        case "Stop":
            let last = (object["last_assistant_message"] as? String)?.split(separator: "\n").first { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            return .turnEnded(last.map { mask(clipped(String($0), limit)) })
        default: return nil
        }
    }

    /// What Seatbelt's refusals look like in a command's output: the errno
    /// it gives (`EPERM`, "Operation not permitted", zsh's lower case
    /// too) and Claude Code's own `<sandbox_violations>` block.
    package static let refusalMarkers = ["Operation not permitted", "operation not permitted", "<sandbox_violations>"]

    /// The first line of `output` that says a sandbox refused something,
    /// masked and clipped; nil when none does. Spike H6's denied reads
    /// and writes all said "Operation not permitted". Pure.
    package static func refusalLine(in output: String) -> String? {
        guard output.utf8.count <= 1 << 20 else { return nil }
        for line in output.split(separator: "\n", omittingEmptySubsequences: true) where refusalMarkers.contains(where: line.contains) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            return clipped(mask(trimmed == "<sandbox_violations>" ? "The sandbox reported a violation" : trimmed), limit)
        }
        return nil
    }

    /// What a tool acts on: a command (its secrets masked), a file, a
    /// URL (its password masked), a pattern. Nothing else of its input.
    package static func detail(tool: String, input: [String: Any]) -> String? {
        func string(_ key: String) -> String? { (input[key] as? String).flatMap { $0.isEmpty ? nil : $0 } }
        let value: String?
        if let command = string("command") {
            value = mask(command.replacingOccurrences(of: "\n", with: " "))
        } else if let path = string("file_path") ?? string("notebook_path") ?? string("path") {
            value = path
        } else if let url = string("url") {
            value = Secrets.maskURL(url)
        } else {
            value = string("pattern") ?? string("description")
        }
        return value.map { clipped($0, limit) }
    }

    /// A command's or a message's secrets out: secret-looking flags and
    /// assignments (`Secrets.maskArguments`), URLs' passwords.
    package static func mask(_ text: String) -> String {
        let words = text.split(separator: " ", omittingEmptySubsequences: false).map(String.init)
        return Secrets.maskURLs(in: Secrets.maskArguments(words).joined(separator: " "))
    }

    package static func clipped(_ text: String, _ count: Int) -> String {
        text.count > count ? String(text.prefix(count - 1)) + "…" : text
    }
}

/// One pane's agent as its hooks last said (ERA-G2): working, asking,
/// or done with its turn — known, not guessed. Pure.
package struct AgentHookPane: Equatable, Sendable {
    package enum Phase: Equatable, Sendable {
        case working
        /// Asks the person to allow something; the tool when it said which.
        case asking
        /// Its turn ended, or it waits for a prompt: what is typed now is
        /// read as the next prompt.
        case idle
    }

    package var phase: Phase
    /// The tool it runs or asks about, as last said.
    package var tool: AgentHooks.Tool?
    /// What it said when it last waited, or its turn's last words.
    package var message: String?
    /// When the phase began.
    package var since: Date

    package init(phase: Phase, tool: AgentHooks.Tool? = nil, message: String? = nil, since: Date) {
        self.phase = phase
        self.tool = tool
        self.message = message
        self.since = since
    }

    /// `state` after `event` (nil: nothing heard from this pane yet).
    package static func after(_ state: AgentHookPane?, _ event: AgentHooks.Event, now: Date = Date()) -> AgentHookPane {
        func moved(_ phase: Phase) -> Date { state?.phase == phase ? state?.since ?? now : now }
        switch event {
        case .turnStarted:
            return AgentHookPane(phase: .working, since: now)
        case .toolStarting(let tool):
            return AgentHookPane(phase: .working, tool: tool, since: moved(.working))
        case .asks(let tool):
            return AgentHookPane(phase: .asking, tool: tool, message: state?.message, since: moved(.asking))
        case .waits(asking: true, let message):
            // The permission dialog's notice: the tool its request named stays.
            let tool = state?.phase == .asking || state?.phase == .working ? state?.tool : nil
            return AgentHookPane(phase: .asking, tool: tool, message: message.isEmpty ? nil : message, since: moved(.asking))
        case .waits(asking: false, let message):
            return AgentHookPane(phase: .idle, message: message.isEmpty ? state?.message : message, since: moved(.idle))
        case .turnEnded(let last):
            return AgentHookPane(phase: .idle, message: last, since: now)
        case .refused(let tool, _):
            // Said on the pane (`AgentSandbox.Refusal`); its phase goes on as it was.
            return state ?? AgentHookPane(phase: .working, tool: tool, since: now)
        }
    }

    /// What the tab's mark and the Inbox's card say while it asks.
    package func askText(agent: String) -> String {
        if let tool { return "\(agent) asks to run \(tool.text)" }
        return message ?? "\(agent) asks for permission"
    }
}
