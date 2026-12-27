import Foundation

/// A named deny set an agent is started with (ERA-N6), applied at launch
/// the way Terraform's write guard and the mass kill guard are — in the
/// same `AgentDenials`, so one `--disallowedTools` word, one
/// `OPENCODE_PERMISSION`, one Gemini `--admin-policy` file. Each has its
/// own `agents.deny…` toggle, on by default and held when edited outside
/// Settings. Pure.
package enum AgentPolicyProfile: String, CaseIterable, Identifiable, Sendable {
    /// kubectl and helm writes, where the agent's kubectl reaches a
    /// production context by default (the tab's pin, else the kubeconfig's
    /// current context — `KubePaneWarning.reachesProduction`).
    case productionClusterWrites
    /// `git push --force`, `-f`, `--force-with-lease`, a `+refspec`.
    case forcePush
    /// `gh pr merge`, and the API calls that merge a pull request.
    case pullRequestMerge
    /// `docker system prune`, `docker volume prune`, `docker image prune`.
    case dockerPrune

    package var id: String { rawValue }

    package var settingKey: String {
        switch self {
        case .productionClusterWrites: "agents.denyProductionClusterWrites"
        case .forcePush: "agents.denyForcePush"
        case .pullRequestMerge: "agents.denyPullRequestMerge"
        case .dockerPrune: "agents.denyDockerPrune"
        }
    }

    /// Settings' title.
    package var title: String {
        switch self {
        case .productionClusterWrites: "kubectl and helm writes on a production cluster"
        case .forcePush: "git force-push"
        case .pullRequestMerge: "Merging pull requests"
        case .dockerPrune: "docker system, volume and image prune"
        }
    }

    /// In a sentence: "git force-push, gh pr merge and docker prune".
    package var short: String {
        switch self {
        case .productionClusterWrites: "kubectl and helm writes on production"
        case .forcePush: "git force-push"
        case .pullRequestMerge: "gh pr merge"
        case .dockerPrune: "docker prune"
        }
    }

    // MARK: The commands

    /// kubectl's verbs that change a cluster, or reach into a pod.
    package static let kubectlWrites = [
        "apply", "create", "delete", "edit", "patch", "replace", "scale", "autoscale", "label", "annotate", "taint", "drain", "cordon", "uncordon",
        "expose", "run", "set", "cp", "exec", "debug", "attach", "rollout restart", "rollout undo", "rollout pause", "rollout resume",
        "certificate approve", "certificate deny",
    ]
    /// helm's verbs that change a release.
    package static let helmWrites = ["install", "upgrade", "uninstall", "delete", "del", "un", "rollback", "test"]
    package static let pruned = ["system", "volume", "image"]

    /// Claude Code's `Bash(…)` deny rules (`AgentKillGuard`'s reading of
    /// its matcher: `X:*` a prefix ending at a word, `*` any run).
    package var claudeRules: [String] {
        switch self {
        case .productionClusterWrites:
            // The verb first, or after flags (`kubectl -n prod apply …`,
            // `kubectl --context=x delete …`): a flag before the verb starts
            // with a dash, so `kubectl auth can-i create pods` stays.
            return Self.kubectlWrites.flatMap { ["Bash(kubectl \($0):*)", "Bash(kubectl -* \($0) *)"] }
                + Self.helmWrites.flatMap { ["Bash(helm \($0):*)", "Bash(helm -* \($0) *)"] }
        case .forcePush:
            return ["", " *"].flatMap { global in
                ["--force*", "* --force*", "-f*", "* -f*", "* +*"].map { "Bash(git\(global) push \($0))" }
            }
        case .pullRequestMerge:
            return ["Bash(gh pr merge:*)", "Bash(gh pr * merge *)", "Bash(gh api *pulls/*/merge*)", "Bash(gh api graphql *mergePullRequest*)"]
        case .dockerPrune:
            return Self.pruned.flatMap { ["Bash(docker \($0) prune:*)", "Bash(docker * \($0) prune*)"] }
        }
    }

    /// opencode's `permission.bash` patterns: the whole command of each
    /// command of a chain, `*` any run, no wrapper taken off.
    package var opencodeRules: [String] {
        switch self {
        case .productionClusterWrites:
            return Self.kubectlWrites.flatMap { ["kubectl \($0)", "kubectl \($0) *", "kubectl -* \($0) *"] }
                + Self.helmWrites.flatMap { ["helm \($0)", "helm \($0) *", "helm -* \($0) *"] }
        case .forcePush:
            return ["", " *"].flatMap { global in ["--force*", "* --force*", "-f*", "* -f*", "* +*"].map { "git\(global) push \($0)" } }
        case .pullRequestMerge:
            return ["gh pr merge", "gh pr merge *", "gh pr * merge", "gh pr * merge *", "gh api *pulls/*/merge*", "gh api graphql *mergePullRequest*"]
        case .dockerPrune:
            return Self.pruned.flatMap { ["docker \($0) prune*", "docker * \($0) prune*", "sudo docker \($0) prune*"] }
        }
    }

    /// A chain's later command, or none (`AgentKillGuard`'s form).
    private static let chained = #"([^"]*[;&|] *)?"#
    private static let word = #"[^";&|]*"#

    /// Gemini CLI's `run_shell_command` deny regexes, from the start of the
    /// command's JSON value, `[^"]*` staying inside it.
    package var geminiRegexes: [String] {
        let chained = Self.chained
        let word = Self.word
        switch self {
        case .productionClusterWrites:
            let kubectl = Self.kubectlWrites.map { $0.replacingOccurrences(of: " ", with: " +") }.joined(separator: "|")
            let helm = Self.helmWrites.joined(separator: "|")
            return [
                chained + "(sudo )?kubectl( -\(word))? (\(kubectl))( |\"|$)",
                chained + "(sudo )?helm( -\(word))? (\(helm))( |\"|$)",
            ]
        case .forcePush:
            return [chained + "git(\(word))? push( \(word))? (--force|-f( |\"|$)|[+])"]
        case .pullRequestMerge:
            return [
                chained + "gh pr( \(word))? merge( |\"|$)", chained + "gh api \(word)pulls/\(word)/merge",
                chained + "gh api graphql \(word)mergePullRequest",
            ]
        case .dockerPrune:
            return [chained + "(sudo )?docker( \(word))? (\(Self.pruned.joined(separator: "|"))) prune( |\"|$)"]
        }
    }
}

/// The policy profiles a launch gets (ERA-N6), and what each agent can do
/// with them. Claude Code takes them in its `--disallowedTools`, opencode
/// in `OPENCODE_PERMISSION`, Gemini CLI in its `--admin-policy` file (not
/// where an administrator's Gemini policies are installed); Codex and pi
/// have no per-command deny for one launch — not guarded, said on their
/// pane. Nothing is written to any agent's own settings.
///
/// A seat belt, not a wall: a script, `bash -c`, `make` or an alias get
/// around every one of them, and a `--context` naming a production context
/// from a pane whose kubectl reaches another isn't caught — the sandbox is
/// the real limit (D-11). Pure.
package enum AgentPolicy {
    package enum Launch: Equatable, Sendable {
        /// None applies, or each is off.
        case none
        /// Their deny rules are on its command line.
        case denied([AgentPolicyProfile])
        /// An agent with no way to deny: said on its pane.
        case notGuarded(String, [AgentPolicyProfile])

        package var profiles: [AgentPolicyProfile] {
            switch self {
            case .none: []
            case .denied(let profiles), .notGuarded(_, let profiles): profiles
            }
        }
    }

    package static let seatBelt = "A seat belt, not a wall: a script, bash -c or make get around it — the sandbox is the real limit."

    /// The profiles that apply to one launch: those turned on, the
    /// production cluster's only where the agent's kubectl reaches one.
    package static func applicable(on: Set<AgentPolicyProfile>, reachesProductionCluster: Bool) -> [AgentPolicyProfile] {
        AgentPolicyProfile.allCases.filter { on.contains($0) && ($0 != .productionClusterWrites || reachesProductionCluster) }
    }

    /// "git force-push, gh pr merge and docker prune".
    package static func list(_ profiles: [AgentPolicyProfile]) -> String {
        let words = profiles.map(\.short)
        guard words.count > 1 else { return words.first ?? "" }
        return words.dropLast().joined(separator: ", ") + " and " + words[words.count - 1]
    }

    /// Why `agent` isn't guarded; nil when it can be.
    package static func notGuardedNote(_ agent: Agent, _ profiles: [AgentPolicyProfile], geminiAdminPolicies: Bool = false) -> String? {
        let what = list(profiles)
        switch agent {
        case .claude, .opencode: return nil
        case .gemini:
            return geminiAdminPolicies
                ? "Gemini CLI ignores Overterm's deny policy where an administrator's policies are installed: \(what) aren't blocked by Overterm" : nil
        case .codex: return "Codex has no per-command deny: \(what) aren't blocked for this launch"
        case .pi: return "pi asks before nothing and has no per-command deny: \(what) aren't blocked for this launch"
        }
    }

    /// What `agent` gets with `profiles`.
    package static func launch(for agent: Agent, profiles: [AgentPolicyProfile], geminiAdminPolicies: Bool = false) -> Launch {
        guard !profiles.isEmpty else { return .none }
        if let note = notGuardedNote(agent, profiles, geminiAdminPolicies: geminiAdminPolicies) { return .notGuarded(note, profiles) }
        return .denied(profiles)
    }

    /// What `profiles` add to a launch's denials.
    package static func denials(_ profiles: [AgentPolicyProfile]) -> AgentDenials {
        guard !profiles.isEmpty else { return AgentDenials() }
        var gemini = "\n# Overterm's policy profiles (\(list(profiles))), denied for this launch.\n"
        for regex in profiles.flatMap(\.geminiRegexes) {
            gemini += "\n[[rule]]\ntoolName = \"run_shell_command\"\ncommandRegex = '" + regex + "'\ndecision = \"deny\"\npriority = 900\n"
        }
        return AgentDenials(claude: profiles.flatMap(\.claudeRules), opencode: profiles.flatMap(\.opencodeRules), gemini: gemini, geminiName: "policy")
    }

    /// What Settings ▸ Agents' table says of the profiles for `agent`.
    package static func support(for agent: Agent, on: [AgentPolicyProfile], geminiAdminPolicies: Bool = false) -> (AgentCapabilities.Guard, String) {
        guard !on.isEmpty else { return (.notPossible, "Off — every agents.deny… setting is off") }
        let what = list(on)
        if let note = notGuardedNote(agent, on, geminiAdminPolicies: geminiAdminPolicies) { return (.notPossible, note) }
        let how: String
        let word: AgentCapabilities.Guard
        switch agent {
        case .claude:
            (word, how) = (.unverified, "--disallowedTools deny rules, read against Claude Code's own matcher, not run")
        case .opencode: (word, how) = (.guarded, "OPENCODE_PERMISSION deny rules, merged after your own")
        default: (word, how) = (.guarded, "an --admin-policy file of deny rules")
        }
        return (word, "\(what) — \(how). " + seatBelt)
    }

    /// Whether `command` (a typed line) carries `profile`'s Claude rules.
    package static func carries(_ profile: AgentPolicyProfile, _ command: String) -> Bool {
        guard let start = command.range(of: "--disallowedTools '") else { return false }
        let word = command[start.upperBound...].prefix { $0 != "'" }
        return Set(word.components(separatedBy: ",")).isSuperset(of: profile.claudeRules)
    }
}

/// How an agent is started as to asking you (ERA-N6): a mode its CLI
/// offers, picked in Settings ▸ Agents or for one New Task — never one that
/// skips every permission (`--dangerously-skip-permissions`, `--yolo`,
/// `--dangerously-bypass-approvals-and-sandbox`): those aren't offered,
/// and a stored value that isn't offered is the CLI's own default. Pure.
package struct AgentPermissionMode: Equatable, Sendable, Identifiable {
    /// What settings.json keeps; "default" is the CLI's own.
    package let value: String
    package let label: String
    /// What the launch adds, before Settings' arguments.
    package let flags: String

    package var id: String { value }

    package static let defaultValue = "default"

    /// Flags that skip permissions altogether: never in an offered mode.
    package static let skipping = [
        "--dangerously-skip-permissions", "bypassPermissions", "--yolo", "yolo", "--dangerously-bypass-approvals-and-sandbox", "danger-full-access",
        "never",
    ]
}

extension Agent {
    /// The modes offered for it, its own default first; empty where the
    /// CLI has none to pick for one launch.
    package var permissionModes: [AgentPermissionMode] {
        func mode(_ value: String, _ label: String, _ flags: String) -> AgentPermissionMode {
            AgentPermissionMode(value: value, label: label, flags: flags)
        }
        let own = AgentPermissionMode.defaultValue
        switch self {
        case .claude:
            return [
                mode(own, "Claude Code's default — asks before edits and commands", ""),
                mode("acceptEdits", "Accept edits — asks before commands", "--permission-mode acceptEdits"),
                mode("plan", "Plan — reads and proposes, changes nothing", "--permission-mode plan"),
            ]
        case .codex:
            // Words that every Codex read takes, 0.60.1 to 0.180.0. `--full-auto`
            // stood for the last line's two and went with 0.126; the policy
            // `untrusted` went with 0.149, as a flag and as `-c
            // approval_policy`: a Codex given either stops at once. Its value
            // stays, in people's settings.json, for the nearest there is.
            return [
                mode(own, "Codex's default", ""),
                mode("read-only", "Read only — a read-only sandbox", "--sandbox read-only"),
                mode("untrusted", "Reads by itself, asks before it writes or goes online", "--sandbox read-only --ask-for-approval on-request"),
                mode("auto", "Auto in the workspace — writes there, asks to go further", "--sandbox workspace-write --ask-for-approval on-request"),
            ]
        case .gemini:
            return [
                mode(own, "Gemini CLI's default — asks before edits and commands", ""),
                mode("auto_edit", "Auto edit — asks before commands", "--approval-mode auto_edit"),
            ]
        case .opencode, .pi:
            return []
        }
    }

    /// Settings ▸ Agents' mode for it.
    package var permissionModeKey: String { "agents.\(rawValue)PermissionMode" }

    /// Why it has no mode to pick; nil when it has.
    package var permissionModeNote: String? {
        switch self {
        case .opencode: "opencode's permissions are its own config's (opencode.json's permission): Overterm adds only its deny rules"
        case .pi: "pi asks before nothing: it has no permission mode"
        case .claude, .codex, .gemini: nil
        }
    }

    /// The mode `value` names, else its default (a value not offered).
    package func permissionMode(_ value: String?) -> AgentPermissionMode? {
        permissionModes.first { $0.value == value } ?? permissionModes.first
    }
}
