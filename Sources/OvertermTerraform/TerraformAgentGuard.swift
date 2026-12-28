import Foundation

/// Agents launched with Terraform's writes denied (analysis 3.4, D-8):
/// for a checkout with a production root, `terraform.agentWriteGuard` (on
/// by default) adds to the command Overterm types to start an agent — New
/// Task's, an agent tab's, a resumed one's — for that launch only:
/// - Claude Code: `--disallowedTools` with `Bash(…)` deny rules for each
///   write of `terraform`, `tofu` and `terragrunt` (`claudeRules`), in
///   three forms: the documented prefix (`Bash(terraform apply:*)`), the
///   operation after flags (`Bash(*terraform * apply*)`: `-chdir=…`,
///   `terragrunt run --all apply`) and after an assignment
///   (`Bash(* terraform apply*)`: `TF_WORKSPACE=prod terraform apply`).
///   **Checked statically, not run** (running an agent reaches its model
///   provider): Claude Code 2.1.322's own `--disallowedTools` splitter
///   keeps commas and spaces inside a rule's parentheses, and its rule
///   linter takes a `*` anywhere in a `Bash` rule. Whether each rule
///   matches at run time, and holds under `--dangerously-skip-permissions`,
///   is its documentation's word only — said in Settings and the docs.
/// - opencode: `OPENCODE_PERMISSION` — JSON merged into its permission
///   rules after every config layer — with `bash` patterns set to `deny`
///   (`opencodePermission`), the same three forms. Its matcher anchors
///   the whole command, `*` any run, and checks each command of a chain;
///   the last matching rule wins, and ours are merged after the user's.
/// - Gemini CLI: `--admin-policy <file>` — a policy file of Overterm's
///   (`geminiPolicy`, `AgentLaunchFiles`) whose `deny` rules for
///   `run_shell_command` hold at the admin tier, over any approval; it
///   leaves the user's own policies in place (`--policy` would replace
///   them). Gemini ignores it where an administrator's policies are
///   installed (`/Library/Application Support/GeminiCli/policies`): then
///   not guarded, and said.
/// - Codex: no per-command deny for one launch (its rules files live in
///   its home, none named by a flag): not guarded, and its pane says so
///   (`.notGuarded`).
/// - pi: no approvals and no deny of its own (an extension would be
///   code of ours running in it): not guarded, said.
/// opencode's and Gemini's are checked against their source, not run.
///
/// It writes nothing to the user's agent configuration and puts no shim on
/// PATH (a shim stays rejected, D-8); a script, `bash -c` or `make apply`
/// get around it — the pane header and the Inbox still see the terraform
/// process and the agent's ask. Pure.
package enum TerraformAgentGuard {
    package enum Launch: Equatable, Sendable {
        /// Nothing added: no root marked production, or the setting is off.
        case none
        /// The deny rules are on its command line.
        case denied
        /// An agent with no way to deny: said on its pane.
        case notGuarded(String)
    }

    /// The writes denied, as a command's words say them after the tool:
    /// `state` is every state command (`rm`, `mv`, `push`; `list` and
    /// `show` too — the agent's reads go through `tf_` tools); `refresh`
    /// writes state with no prompt; `test` with real providers creates and
    /// destroys real infrastructure (2.9); `env` is what `workspace` was called.
    package static let deniedOperations = [
        "apply", "destroy", "import", "taint", "untaint", "force-unlock", "state", "workspace delete", "env delete", "refresh", "test", "apply-all", "destroy-all",
    ]
    /// Flags that write wherever they are: `init -migrate-state` and
    /// `-force-copy` move state to a new backend.
    package static let deniedFlags = ["-auto-approve", "-migrate-state", "-force-copy"]
    package static let tools = ["terraform", "tofu", "terragrunt"]

    /// Claude Code's `Bash(…)` rules (see above).
    package static let claudeRules: [String] = tools.flatMap { tool in
        deniedOperations.flatMap { operation in
            ["Bash(\(tool) \(operation):*)", "Bash(*\(tool) * \(operation)*)", "Bash(* \(tool) \(operation)*)"]
        } + deniedFlags.map { "Bash(*\(tool) *\($0)*)" }
    }

    package static let codexNote = "Codex has no per-command deny: its terraform writes aren't blocked — the header and the Inbox still show them"
    package static let piNote = "pi asks before nothing and has no per-command deny: its terraform writes aren't blocked — the header still shows them"
    package static let geminiAdminNote =
        "Gemini CLI ignores Overterm's deny policy where an administrator's policies are installed: its terraform writes aren't blocked by Overterm"

    /// What `agent` gets in a checkout where a guard applies.
    /// `geminiAdminPolicies`: an administrator's Gemini policies are in
    /// place, so `--admin-policy` would be ignored.
    package static func launch(for agent: Agent, applies: Bool, geminiAdminPolicies: Bool = false) -> Launch {
        guard applies else { return .none }
        switch agent {
        case .claude, .opencode: return .denied
        case .gemini: return geminiAdminPolicies ? .notGuarded(geminiAdminNote) : .denied
        case .codex: return .notGuarded(codexNote)
        case .pi: return .notGuarded(piNote)
        }
    }

    /// What Settings ▸ Agents' table says of the guard for `agent`
    /// (AGT-N7), from `launch` itself where a guard applies: Claude
    /// Code's rules unverified — checked against its splitter, not run,
    /// their matching its documentation's word —; opencode's and Gemini
    /// CLI's guarded, their matchers read in their source; the rest not
    /// possible, with the note their pane shows.
    package static func support(for agent: Agent, geminiAdminPolicies: Bool = false) -> (AgentCapabilities.Guard, String) {
        switch launch(for: agent, applies: true, geminiAdminPolicies: geminiAdminPolicies) {
        case .denied:
            switch agent {
            case .claude: return (.unverified, "--disallowedTools deny rules, checked against Claude Code's own splitter, not run")
            case .opencode: return (.guarded, "OPENCODE_PERMISSION deny rules, merged after your own")
            case .gemini: return (.guarded, "an --admin-policy file of deny rules")
            case .codex, .pi: return (.notPossible, "")
            }
        case .notGuarded(let note): return (.notPossible, note)
        case .none: return (.notPossible, "")
        }
    }

    /// `base` (the agent's command with what its launch adds) with the
    /// deny rules: Claude Code's last — `--disallowedTools` takes every
    /// word after it, so nothing may follow it; opencode's in front, its
    /// variable; Gemini's `--admin-policy` last. One word each,
    /// single-quoted for the shell. `geminiPolicy`: the policy file's path.
    package static func command(_ base: String, launch: Launch, agent: Agent = .claude, geminiPolicy: String? = nil) -> String {
        guard launch == .denied else { return base }
        return denials.command(base, agent: agent, geminiPolicy: geminiPolicy)
    }

    /// What this guard adds to a launch's denials (`AgentDenials`: with the
    /// kill guard's, one `--disallowedTools` word, one
    /// `OPENCODE_PERMISSION`, one Gemini policy file).
    package static var denials: AgentDenials {
        AgentDenials(claude: claudeRules, opencode: opencodeRules, gemini: geminiPolicyRules, geminiName: "terraform")
    }

    /// opencode's `permission.bash` rules: each Claude rule's pattern, as
    /// opencode's wildcard reads it (`*` any run, the whole command).
    package static let opencodeRules: [String] = tools.flatMap { tool in
        deniedOperations.flatMap { ["\(tool) \($0)*", "*\(tool) * \($0)*", "* \(tool) \($0)*"] } + deniedFlags.map { "*\(tool) *\($0)*" }
    }

    /// Keys in order: opencode takes the last rule that matches.
    package static var opencodePermission: String { AgentDenials(opencode: opencodeRules).opencodePermission }

    /// Gemini CLI's policy: `deny` for `run_shell_command` by prefix
    /// (`commandPrefix`, a word boundary after it) and, for the two other
    /// forms and the flags, by `commandRegex` — matched from the start of
    /// the command's JSON value, so `[^"]*` stays inside it.
    package static let geminiPolicyRules: String = {
        func literal(_ text: String) -> String { "'" + text + "'" }
        let prefixes = tools.flatMap { tool in deniedOperations.map { "\(tool) \($0)" } }
        var regexes = tools.flatMap { tool in
            deniedOperations.flatMap { ["[^\"]*\(tool) [^\"]* \($0)", "[^\"]* \(tool) \($0)"] }
        }
        regexes += tools.flatMap { tool in deniedFlags.map { "[^\"]*\(tool) [^\"]*\($0)" } }
        var text = "\n# Terraform's writes, denied for this launch.\n"
        text += "[[rule]]\ntoolName = \"run_shell_command\"\ncommandPrefix = [" + prefixes.map(literal).joined(separator: ", ")
        text += "]\ndecision = \"deny\"\npriority = 900\n"
        for regex in regexes {
            text += "\n[[rule]]\ntoolName = \"run_shell_command\"\ncommandRegex = " + literal(regex) + "\ndecision = \"deny\"\npriority = 900\n"
        }
        return text
    }()

    /// Gemini's policy file when only this guard applies.
    package static var geminiPolicy: String { AgentDenials(gemini: geminiPolicyRules, geminiName: "terraform").geminiFile.text }

    /// Whether `command` (a typed line) carries the deny rules.
    package static func carriesRules(_ command: String) -> Bool {
        // The kill guard's rules may follow in the same word.
        command.contains("--disallowedTools '" + claudeRules.joined(separator: ","))
    }

    /// Whether `command` would be denied by `rules`, as Claude Code's
    /// documentation reads them: `X:*` a prefix ending at a word, `*` any
    /// run of characters elsewhere. The tests' model of the matcher — not
    /// Claude Code's own code. Pure.
    package static func denies(_ command: String, rules: [String] = claudeRules) -> Bool {
        rules.contains { rule in
            guard rule.hasPrefix("Bash("), rule.hasSuffix(")") else { return false }
            let pattern = String(rule.dropFirst("Bash(".count).dropLast())
            if pattern.hasSuffix(":*") {
                let prefix = String(pattern.dropLast(2))
                return command == prefix || command.hasPrefix(prefix + " ")
            }
            let regex = "^" + NSRegularExpression.escapedPattern(for: pattern).replacingOccurrences(of: "\\*", with: ".*") + "$"
            return command.range(of: regex, options: .regularExpression) != nil
        }
    }
}

/// Which checkouts have a production root, for the guard at an agent's
/// launch (3.4). Nothing marked production in Settings, no checkout has
/// one: nothing is guarded and nothing read. With something marked it
/// fails closed: a launch in a checkout not known to have none is guarded.
/// - **Production** is kept until the checkout's Terraform files change
///   (`forget`) or the classes' settings do — a mark taken off lifts it at
///   the next read; one still on the root itself holds meanwhile.
/// - **None** is kept only from a complete read — one `git ls-files`
///   (`TerraformRootScan.list`), not capped, every root classified — and
///   only while the classes' settings and the remembered production
///   identities are what they were then: a root raised by hand, a pattern
///   or account changed, an identity the header remembered, each makes it
///   unknown again. Each launch it answers also starts a read again, so a
///   production root merged into a worktree the panel never shows reaches
///   the next launch.
/// - **A mark not understood** (`TerraformClassSettings.notRead`) isn't
///   "nothing marked": no checkout is known to have none meanwhile.
/// - **Unknown** — never read, read and capped, not listable — is guarded,
///   and read off the main thread (`decide`, once at a time a checkout).
/// No walk, no file read on the main thread. New Task awaits `decide`.
@MainActor
package final class TerraformAgentGuards {
    package static let shared = TerraformAgentGuards()

    package enum Verdict: Equatable {
        /// Its production roots' paths ("." for the top), under these settings.
        case production([String], TerraformClassSettings)
        /// None, as read under these settings and identities.
        case noProduction(TerraformClassSettings, Set<TerraformStateIdentity>)
    }

    private var verdicts: [String: Verdict] = [:]
    private var deciding: Set<String> = []
    /// Reads started (`decide`): a test counts them.
    package private(set) var reads = 0

    private static func key(_ checkout: URL) -> String { checkout.resolvingSymlinksInPath().standardizedFileURL.path }

    /// The checkout a launch's folder is in: the nearest folder above with a `.git`.
    package nonisolated static func checkout(of folder: URL) -> URL { TerraformProcesses.checkout(of: folder) ?? folder.standardizedFileURL }

    /// True: a production root; false: none, still valid; nil: unknown (guarded).
    package func known(_ checkout: URL) -> Bool? {
        let current = TerraformClassSettings.current
        guard current.marksProduction else { return false }
        switch verdicts[Self.key(checkout)] {
        case .production(let paths, let settings):
            let marked = paths.contains { TerraformRootSettings.entry(for: $0, in: current.roots)?.rootClass == .production }
            return settings == current || marked ? true : nil
        case .noProduction(let settings, let identities):
            // A complete read says nothing of a mark that wasn't understood.
            guard current.notRead.isEmpty, settings == current, identities == TerraformRootStore.shared.productionIdentities else { return nil }
            return false
        case nil: return nil
        }
    }

    /// The paths of `checkout`'s production roots, as last read.
    package func productionRoots(_ checkout: URL) -> [String] {
        if known(checkout) == true, case .production(let paths, _) = verdicts[Self.key(checkout)] { return paths }
        return []
    }

    /// A read of `checkout`'s roots (the panel's, a tool's): production
    /// kept; none only when `complete` (the listing wasn't capped).
    package func record(_ checkout: URL, roots: [TerraformRootCard], complete: Bool, settings: TerraformClassSettings, identities: Set<TerraformStateIdentity>) {
        let key = Self.key(checkout)
        let production = roots.filter { $0.isProduction || $0.workspaceClasses.values.contains(.production) }.map { $0.path.isEmpty ? "." : $0.path }
        if !production.isEmpty {
            verdicts[key] = .production(production, settings)
        } else if complete {
            // A production verdict stays until the files change (`forget`) or the marks do.
            if case .production(_, settings) = verdicts[key] { return }
            verdicts[key] = .noProduction(settings, identities)
        }
    }

    package func forget(_ checkout: URL) { verdicts[Self.key(checkout)] = nil }

    /// Reads `checkout`'s roots now (one `git ls-files`, the facts off the
    /// main thread) and keeps what they say; true when it is, or may be,
    /// production — nil listing or capped and nothing production found.
    @discardableResult
    package func decide(_ checkout: URL) async -> Bool {
        let settings = TerraformClassSettings.current
        guard settings.marksProduction else { return false }
        reads += 1
        let identities = TerraformRootStore.shared.productionIdentities
        let profile = AppEnvironment.guardsTerraform ? nil : ShellEnvironment.known()?["AWS_PROFILE"]
        guard let listing = await TerraformRootScan.list(checkout) else { return known(checkout) != false }
        let assembled = await TerraformPanelModel.blocking {
            TerraformPanelModel.assemble(
                checkout: checkout, listing: listing, worktrees: [], settings: settings, identities: identities, awsProfile: profile, changed: [])
        }
        record(checkout, roots: assembled.roots, complete: !listing.capped, settings: settings, identities: identities)
        return known(checkout) != false
    }

    /// The guard for `agent` started in `folder`, now: Settings, then what
    /// is known of its checkout — unknown is guarded once something is
    /// marked — and a read started for the next launch.
    package func launch(for agent: Agent, in folder: URL) -> TerraformAgentGuard.Launch {
        let settings = Settings.shared
        guard settings.terraformEnabled, settings.terraformAgentWriteGuard else { return .none }
        let checkout = Self.checkout(of: folder)
        let applies = known(checkout) != false
        let key = Self.key(checkout)
        if TerraformClassSettings.current.marksProduction, deciding.insert(key).inserted {
            Task { [weak self] in
                await self?.decide(checkout)
                self?.deciding.remove(key)
            }
        }
        return TerraformAgentGuard.launch(
            for: agent, applies: applies, geminiAdminPolicies: agent == .gemini && applies && AgentLaunchFiles.geminiAdminPoliciesDefined())
    }
}
