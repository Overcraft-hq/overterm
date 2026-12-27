import Foundation

/// Agents launched with mass process kills denied (ACT-N3, D-13): an
/// agent in one worktree that frees "its" port with `pkill node` kills
/// every worktree's server. With `agents.killGuard` (on by default, held
/// when edited outside Settings), the command Overterm types to start an
/// agent — New Task's, an agent tab's, a resumed or restored one's — gets,
/// for that launch only, deny rules for:
/// - `pkill` and `killall`, whatever their arguments (by name, `-f` by
///   command line: both reach every worktree's processes);
/// - `kill` of a process group or of everything: a dash target after a
///   flag (`kill -9 -1`, `kill -TERM -4242`), `kill -- -4242`, `kill 0`;
/// - `kill` of what a command found (`kill -9 $(lsof -ti :3000)`, a
///   backquoted one) or of what a pipe gave `xargs`
///   (`lsof -ti :3000 | xargs kill`).
/// `kill <pid>` stays: the agent's own processes, by `proc_mine`, and a
/// port's holder, by `port_holder`, are named there by pid.
///
/// The spike (D-13), read in Claude Code 2.1.322's own code, not run (a
/// session reaches its model provider): a `Bash(…)` rule with `*` is an
/// anchored regex, `*` any run, blanks collapsed; `X:*` matches `X` or
/// `X …`, and `xargs X …` too. A deny rule is tried against the whole
/// command and each command of a pipe or chain, with redirections, leading
/// assignments, `sudo`/`env`/`nohup`/`timeout`/`nice`/`exec`/`command`…
/// and a path's directory (`/usr/bin/pkill`) taken off first. So the
/// prefix rules cover `sudo pkill -f x` and `cd a && pkill x`. Whether the
/// rules hold under `--dangerously-skip-permissions` is its documentation's
/// word. opencode and Gemini CLI get the same in their own forms, as
/// Terraform's guard gives them (`TerraformAgentGuard`); Codex and pi have
/// no per-command deny for one launch: not guarded, said on their pane.
///
/// A seat belt, not a wall: a script, `bash -c`, `make` or a `kill` of a
/// list of pids typed out get around it — the sandbox is the real limit
/// (D-11). Pure.
package enum AgentKillGuard {
    package enum Launch: Equatable, Sendable {
        /// Nothing added: the setting is off.
        case none
        /// The deny rules are on its command line.
        case denied
        /// An agent with no way to deny: said on its pane.
        case notGuarded(String)
    }

    /// Claude Code's `Bash(…)` deny rules (see above).
    package static let claudeRules: [String] = [
        "Bash(pkill:*)", "Bash(killall:*)",
        // A group, or every process the user has.
        "Bash(kill -* -*)", "Bash(kill -- -*)", "Bash(kill 0)", "Bash(kill * 0)",
        // Whatever a command or a pipe found.
        "Bash(kill *$(*)", "Bash(kill *`*)", "Bash(xargs kill:*)", "Bash(xargs * kill)", "Bash(xargs * kill *)",
    ]

    /// opencode's `permission.bash` patterns: its matcher anchors the whole
    /// command, `*` any run, each command of a chain — but takes no
    /// wrapper off, so `sudo`'s are said too.
    package static let opencodeRules: [String] = [
        "pkill*", "killall*", "sudo pkill*", "sudo killall*",
        "kill -* -*", "kill -- -*", "kill 0", "kill * 0",
        "kill *$(*", "kill *`*", "xargs kill*", "xargs * kill", "xargs * kill *",
    ]

    /// Gemini CLI's policy rules (`TerraformAgentGuard.geminiPolicy`'s
    /// forms): `deny` for `run_shell_command` by prefix — a word boundary
    /// after it — and by regex from the start of the command's JSON value,
    /// `[^"]*` staying inside it.
    package static let geminiPrefixes = ["pkill", "killall", "sudo pkill", "sudo killall", "xargs kill"]
    /// A chain's later command, or none: `cd a && pkill x`.
    private static let chained = #"([^"]*[;&|] *)?"#
    package static let geminiRegexes = [
        chained + #"(sudo )?(pkill|killall)( |"|$)"#,
        chained + #"kill -[^";&|]* -"#,
        chained + #"kill -- -"#,
        chained + #"kill( -[^";&| ]+)* 0( |"|$)"#,
        chained + #"kill [^";&|]*[$][(]"#,
        chained + #"kill [^";&|]*`"#,
        #"[^"]*xargs( [^";&|]*)? kill( |"|$)"#,
    ]

    package static var geminiPolicyRules: String {
        func literal(_ text: String) -> String { "'" + text + "'" }
        var text = "\n# Mass process kills (pkill, killall, kill of a group or of what a command found), denied for this launch.\n"
        text += "[[rule]]\ntoolName = \"run_shell_command\"\ncommandPrefix = [" + geminiPrefixes.map(literal).joined(separator: ", ")
        text += "]\ndecision = \"deny\"\npriority = 900\n"
        for regex in geminiRegexes {
            text += "\n[[rule]]\ntoolName = \"run_shell_command\"\ncommandRegex = " + literal(regex) + "\ndecision = \"deny\"\npriority = 900\n"
        }
        return text
    }

    /// Gemini's policy when only this guard applies.
    package static var geminiPolicy: String { "# Overterm: mass process kills denied for this launch (--admin-policy). Written by Overterm.\n" + geminiPolicyRules }

    package static let codexNote =
        "Codex has no per-command deny: pkill, killall and kill of a group aren't blocked — Activity's port_holder and proc_mine name what to stop instead"
    package static let piNote = "pi asks before nothing and has no per-command deny: pkill, killall and kill of a group aren't blocked"
    package static let geminiAdminNote =
        "Gemini CLI ignores Overterm's deny policy where an administrator's policies are installed: its mass kills aren't blocked by Overterm"

    /// What `agent` gets with the guard `enabled`. `geminiAdminPolicies`:
    /// an administrator's Gemini policies are in place, so `--admin-policy`
    /// would be ignored.
    package static func launch(for agent: Agent, enabled: Bool, geminiAdminPolicies: Bool = false) -> Launch {
        guard enabled else { return .none }
        switch agent {
        case .claude, .opencode: return .denied
        case .gemini: return geminiAdminPolicies ? .notGuarded(geminiAdminNote) : .denied
        case .codex: return .notGuarded(codexNote)
        case .pi: return .notGuarded(piNote)
        }
    }

    /// What Settings ▸ Agents' table says of the guard for `agent`.
    package static func support(for agent: Agent, geminiAdminPolicies: Bool = false) -> (AgentCapabilities.Guard, String) {
        switch launch(for: agent, enabled: true, geminiAdminPolicies: geminiAdminPolicies) {
        case .denied:
            switch agent {
            case .claude: return (.unverified, "--disallowedTools deny rules, read against Claude Code's own matcher, not run")
            case .opencode: return (.guarded, "OPENCODE_PERMISSION deny rules, merged after your own")
            case .gemini: return (.guarded, "an --admin-policy file of deny rules")
            case .codex, .pi: return (.notPossible, "")
            }
        case .notGuarded(let note): return (.notPossible, note)
        case .none: return (.notPossible, "")
        }
    }

    /// What this guard adds to a launch's denials.
    package static var denials: AgentDenials { AgentDenials(claude: claudeRules, opencode: opencodeRules, gemini: geminiPolicyRules, geminiName: "kill") }

    /// Whether `command` (a typed line) carries Claude Code's rules.
    package static func carriesRules(_ command: String) -> Bool {
        guard let start = command.range(of: "--disallowedTools '") else { return false }
        let word = command[start.upperBound...].prefix { $0 != "'" }
        return Set(word.components(separatedBy: ",")).isSuperset(of: claudeRules)
    }

    /// Whether `command` would be denied by `rules`, as read in Claude
    /// Code's matcher: the whole command and each command of a pipe or
    /// chain, each also with leading assignments, the wrappers it takes off
    /// and a path's directory gone; `X:*` a prefix ending at a word (or
    /// after `xargs `), `*` any run of characters elsewhere. The tests'
    /// model — not Claude Code's own code. Pure.
    package static func denies(_ command: String, rules: [String] = claudeRules) -> Bool {
        let candidates = ([command] + parts(of: command)).flatMap { [$0, unwrapped($0)] }.map(collapsed)
        return candidates.contains { candidate in rules.contains { matches(rule: $0, candidate) } }
    }

    private static func matches(rule: String, _ command: String) -> Bool {
        guard rule.hasPrefix("Bash("), rule.hasSuffix(")") else { return false }
        let pattern = String(rule.dropFirst("Bash(".count).dropLast())
        if pattern.hasSuffix(":*") {
            let prefix = String(pattern.dropLast(2))
            return [prefix, "xargs " + prefix].contains { command == $0 || command.hasPrefix($0 + " ") }
        }
        var regex = NSRegularExpression.escapedPattern(for: pattern).replacingOccurrences(of: "\\*", with: ".*")
        if regex.hasSuffix(" .*"), pattern.filter({ $0 == "*" }).count == 1 { regex = String(regex.dropLast(3)) + "( .*)?" }
        if command.range(of: "^" + regex + "$", options: .regularExpression) != nil { return true }
        return command.range(of: "^xargs " + regex + "$", options: .regularExpression) != nil
    }

    /// The commands of a pipe or chain, split outside quotes.
    private static func parts(of command: String) -> [String] {
        var parts: [String] = []
        var current = ""
        var quote: Character?
        var characters = Array(command)[...]
        while let character = characters.popFirst() {
            if let open = quote {
                if character == open { quote = nil }
                current.append(character)
            } else if character == "'" || character == "\"" {
                quote = character
                current.append(character)
            } else if "|;&".contains(character) {
                if characters.first == character { characters.removeFirst() }
                parts.append(current)
                current = ""
            } else {
                current.append(character)
            }
        }
        parts.append(current)
        return parts.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// `command` with leading assignments, the wrappers Claude Code takes
    /// off (and their options) and the first word's directory gone.
    private static func unwrapped(_ command: String) -> String {
        var words = command.split(separator: " ").map(String.init)
        let wrappers: Set<String> = ["sudo", "doas", "env", "nohup", "time", "nice", "exec", "command", "builtin", "noglob", "setsid"]
        while let first = words.first {
            if first.range(of: #"^[A-Za-z_][A-Za-z0-9_]*\+?="#, options: .regularExpression) != nil {
                words.removeFirst()
            } else if wrappers.contains((first as NSString).lastPathComponent) {
                words.removeFirst()
                while words.first?.hasPrefix("-") == true { words.removeFirst() }
            } else if (first as NSString).lastPathComponent == "timeout" {
                words.removeFirst()
                while words.first?.hasPrefix("-") == true { words.removeFirst() }
                if !words.isEmpty { words.removeFirst() }
            } else {
                break
            }
        }
        if let first = words.first { words[0] = (first as NSString).lastPathComponent }
        return words.joined(separator: " ")
    }

    private static func collapsed(_ text: String) -> String {
        text.split(whereSeparator: { $0 == " " || $0 == "\t" }).joined(separator: " ")
    }
}

/// The deny rules one launch carries, from every guard that applies
/// (Terraform's, the kill guard's): Claude Code's in one
/// `--disallowedTools` word — it takes every word after it, so one word,
/// last —, opencode's in one `OPENCODE_PERMISSION`, Gemini's in one
/// `--admin-policy` file. Pure.
package struct AgentDenials: Equatable, Sendable {
    package var claude: [String] = []
    package var opencode: [String] = []
    /// Gemini policy rules (TOML), without the file's header.
    package var gemini: String = ""
    /// The names of the guards in it, for the Gemini file's name.
    package var geminiNames: [String] = []

    package init(claude: [String] = [], opencode: [String] = [], gemini: String = "", geminiName: String? = nil) {
        self.claude = claude
        self.opencode = opencode
        self.gemini = gemini
        self.geminiNames = geminiName.map { [$0] } ?? []
    }

    package var isEmpty: Bool { claude.isEmpty && opencode.isEmpty && gemini.isEmpty }

    package static func + (lhs: AgentDenials, rhs: AgentDenials) -> AgentDenials {
        var sum = lhs
        sum.claude += rhs.claude
        sum.opencode += rhs.opencode
        sum.gemini += rhs.gemini
        sum.geminiNames += rhs.geminiNames
        return sum
    }

    /// opencode's `OPENCODE_PERMISSION`: every pattern `deny`, in order.
    package var opencodePermission: String {
        let rules = opencode.map { "\(AgentLaunch.json([$0]).dropFirst().dropLast()):\"deny\"" }.joined(separator: ",")
        return "{\"bash\":{" + rules + "}}"
    }

    /// The Gemini policy file's name and text.
    package var geminiFile: (name: String, text: String) {
        let name = "gemini-" + geminiNames.joined(separator: "-") + "-deny.toml"
        return (name, "# Overterm: commands denied for this launch (--admin-policy). Written by Overterm.\n" + gemini)
    }

    /// `base` with the rules as `agent` takes them, Gemini's file written:
    /// what a pane types. Throws where they couldn't be given to it — an
    /// agent is never started without what its pane says it is denied.
    package func line(_ base: String, agent: Agent, in directory: URL = AgentLaunchFiles.directory) throws(AgentRefusal) -> String {
        guard agent == .gemini, !gemini.isEmpty else { return command(base, agent: agent) }
        let file = geminiFile
        do {
            return command(base, agent: agent, geminiPolicy: try AgentLaunchFiles.written(file.name, file.text, in: directory))
        } catch {
            throw AgentRefusal(agent: agent, file: directory.appendingPathComponent(file.name).path, why: error.localizedDescription)
        }
    }

    /// `base` with the rules, as `agent` takes them. `geminiPolicy`: the
    /// policy file's path; with rules and no file, no line at all.
    package func command(_ base: String, agent: Agent, geminiPolicy: String? = nil) -> String {
        switch agent {
        case .claude: return claude.isEmpty ? base : base + " --disallowedTools '" + claude.joined(separator: ",") + "'"
        case .opencode: return opencode.isEmpty ? base : "OPENCODE_PERMISSION=" + AgentLaunch.quoted(opencodePermission) + " " + base
        case .gemini:
            if gemini.isEmpty { return base }
            return geminiPolicy.map { base + " --admin-policy " + AgentLaunch.quoted($0) } ?? ""
        case .codex, .pi: return base
        }
    }
}
