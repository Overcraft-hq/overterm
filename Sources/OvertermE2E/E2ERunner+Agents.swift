#if E2E
import AppKit
import SwiftUI

/// opencode, pi and Gemini CLI as Overterm knows them: in the menus, their
/// launches (the bridge each the way it takes one), their processes
/// recognised, and — none of the stand-ins sending a signal — a question
/// on a pane you aren't looking at marking its tab waiting and reaching
/// the Inbox (`AgentScreenCheck`), the mark gone with the question.
///
/// The agents are stand-ins: system bash run under the agent's name
/// (`exec -a opencode`, `exec -a pi`, `exec -a node … gemini`, as Gemini
/// CLI runs under node), printing the question as each CLI draws it. Never
/// the real CLIs, never the network.
extension E2ERunner {
    package func agentsScenario() async {
        // The menus: one New <Agent> Tab each.
        let fileItems = NSApp.mainMenu?.items.first { $0.submenu?.title == "File" }?.submenu?.items.map(\.title) ?? []
        for agent in Agent.allCases {
            check("File has New \(agent.name) Tab", fileItems.contains("New \(agent.name) Tab"), "\(fileItems)")
        }
        check("the arrow by + lists every agent (Agent.allCases)", Agent.allCases.map(\.name) == ["Claude", "Codex", "opencode", "pi", "Gemini"])

        // Their launches, made and not run.
        check("the bridge listens", await eventually(5) { BrowserBridge.shared.port != nil })
        let serving = BrowserBridge.shared.isServing
        let codex = app.agentCommand(.codex, in: scratch).command
        check("Codex gets the pane's server by -c, the token by name", !serving || codex.contains("bearer_token_env_var=\"OVERTERM_MCP_TOKEN\""), codex)
        let opencode = app.agentCommand(.opencode, in: scratch).command
        check("opencode gets it in OPENCODE_CONFIG_CONTENT", !serving || opencode.contains("OPENCODE_CONFIG_CONTENT='{\"mcp\""), opencode)
        check("with no Terraform root marked production, no Terraform rule", !opencode.contains("terraform apply"), opencode)
        // One marked: the scratch folder isn't known to have none, so the guard holds, failing closed.
        Settings.shared.set("terraform.roots", Self.prodRootMarked)
        let guarded = app.agentCommand(.opencode, in: scratch).command
        check(
            "and Terraform's writes denied in OPENCODE_PERMISSION once a root is marked",
            guarded.hasPrefix("OPENCODE_PERMISSION='{\"bash\"") && guarded.contains("terraform apply"), guarded)
        let gemini = app.agentCommand(.gemini, in: scratch).command
        let defaults = AgentLaunchFiles.directory.appendingPathComponent(serving ? "gemini-defaults-mcp.json" : "gemini-defaults.json")
        check("Gemini gets a defaults file of Overterm's", gemini.contains("GEMINI_CLI_SYSTEM_DEFAULTS_PATH='\(defaults.path)' gemini"), gemini)
        // Terraform's, the kill guard's and the policy profiles' rules in one policy file, named once.
        let policyFile = AgentLaunchFiles.directory.appendingPathComponent("gemini-terraform-kill-policy-deny.toml")
        check("and its Terraform, kill and profiles' policy at the admin tier", gemini.contains("--admin-policy '\(policyFile.path)'"), gemini)
        let policyText = (try? String(contentsOf: policyFile, encoding: .utf8)) ?? ""
        check(
            "the policy holds them all", policyText.contains("terraform apply") && policyText.contains("'pkill'") && policyText.contains("prune"),
            policyText)
        Settings.shared.set("terraform.roots", nil)
        await killGuardChecks(opencode: opencode, gemini: gemini)
        await policyProfileChecks()
        await sandboxChecks()
        let mode = (try? FileManager.default.attributesOfItem(atPath: defaults.path))?[.posixPermissions] as? Int
        let defaultsText = (try? String(contentsOf: defaults, encoding: .utf8)) ?? ""
        check("written for the user alone", mode == 0o600, "\(mode ?? -1)")
        check("the token named, never held", !serving || defaultsText.contains("Bearer ${OVERTERM_MCP_TOKEN}"), defaultsText)
        let pi = app.agentCommand(.pi, in: scratch).command
        check("pi gets its notify extension, and no MCP", pi.contains("-e '") && pi.contains("pi-notify.ts") && !pi.contains("MCP"), pi)

        // The pane's own URL is in its environment.
        if serving {
            app.newTab(in: scratch)
            guard let shell = app.store.selected?.terminal, let port = BrowserBridge.shared.port else { return check("a shell tab", false) }
            check("its shell is up", await eventually(15) { shell.shellReported })
            let url = out("mcp-url")
            shell.insertText("printf %s \"$OVERTERM_MCP_URL\" > \(url.path)")
            shell.pressReturn()
            let want = BrowserBridge.url(port: port, tag: shell.processTag)
            check("a pane's OVERTERM_MCP_URL is its own path", await eventually(8) { (try? String(contentsOf: url, encoding: .utf8)) == want }, want)
        }

        await agentHooksChecks()
        await promptQueueChecks()
        await askAgentSendChecks()

        // The stand-ins: each prints its question and waits.
        let bin = scratch.appendingPathComponent("agents-bin", isDirectory: true)
        try? FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
        let geminiQuestion = """
            ╭──────────────────────────────────────╮
            │ ?  Shell npm run migrate             │
            │ Allow execution of [npm]?            │
            │                                      │
            │ ● 1. Allow once                      │
            │   2. Allow for this session          │
            │   3. No, suggest changes (esc)       │
            ╰──────────────────────────────────────╯
            """
        let opencodeQuestion = """
            ┃  △ Permission required
            ┃  # Shell command
            ┃  $ npm run migrate
            ┃
            ┃  Allow once   Allow always   Reject
            """
        try? geminiQuestion.write(to: bin.appendingPathComponent("gemini-question.txt"), atomically: true, encoding: .utf8)
        try? opencodeQuestion.write(to: bin.appendingPathComponent("opencode-question.txt"), atomically: true, encoding: .utf8)
        let answer = bin.appendingPathComponent("gemini-answer")
        let go = bin.appendingPathComponent("opencode-go")
        // Gemini: one key read, then a second for a second — a Return
        // after the digit would come there (status 0); bash 3.2's timeout is 1.
        let geminiScript = """
            cat '\(bin.path)/gemini-question.txt'
            read -rsn1 a; read -rsn1 -t 1 b; s=$?
            printf '%s|%s' "$a" "$s" > '\(answer.path)'
            printf '\\033[2J\\033[H'; echo '◇  Ready'
            while :; do sleep 1; done
            """
        let opencodeScript = """
            cat '\(bin.path)/opencode-question.txt'
            while [ ! -f '\(go.path)' ]; do sleep 0.2; done
            printf '\\033[2J\\033[H'; echo 'OC | done'
            while :; do sleep 1; done
            """
        let piScript = """
            echo 'π - scratch'
            while :; do sleep 1; done
            """
        try? geminiScript.write(to: bin.appendingPathComponent("gemini"), atomically: true, encoding: .utf8)
        try? opencodeScript.write(to: bin.appendingPathComponent("opencode.sh"), atomically: true, encoding: .utf8)
        try? piScript.write(to: bin.appendingPathComponent("pi.sh"), atomically: true, encoding: .utf8)

        func start(_ agent: Agent, _ line: String) async -> Tab? {
            app.newTab(in: scratch, agent: agent, startAgent: false)
            guard let tab = app.store.selected else { return nil }
            _ = await eventually(15) { tab.terminal.shellReported }
            await pause(0.5)
            // In a subshell: the pane's own shell outlives it.
            tab.terminal.insertText("(\(line))")
            tab.terminal.pressReturn()
            return tab
        }
        guard let geminiTab = await start(.gemini, "exec -a node /bin/bash \(bin.path)/gemini"),
            let opencodeTab = await start(.opencode, "exec -a opencode /bin/bash \(bin.path)/opencode.sh"),
            let piTab = await start(.pi, "exec -a pi /bin/bash \(bin.path)/pi.sh")
        else { return check("three agent tabs", false) }
        // None of them in front of you.
        app.newTab(in: scratch)
        let elsewhere = app.store.selected

        // Recognised by their processes.
        for (tab, agent) in [(geminiTab, Agent.gemini), (opencodeTab, .opencode), (piTab, .pi)] {
            let login = SurfaceProcesses.shared.loginPID(of: tab.terminal)
            check(
                "\(agent.name) is recognised in its pane",
                await eventually(10) {
                    login.flatMap {
                        TerminalWindowController.foregroundAgent(login: $0, tag: tab.terminal.processTag, inspector: ProcessInspector())
                    } == agent
                })
        }

        // Their questions mark their tabs, with no signal sent.
        check(
            "Gemini's question marks its tab waiting",
            await eventually(20) { geminiTab.activity.mark == .waiting && geminiTab.activity.note == "Allow execution of [npm]?" },
            "\(geminiTab.activity.mark) \(geminiTab.activity.note ?? "-")")
        check(
            "opencode's dialog marks its tab waiting",
            await eventually(20) { opencodeTab.activity.mark == .waiting && opencodeTab.activity.note == "Permission required — $ npm run migrate" },
            "\(opencodeTab.activity.mark) \(opencodeTab.activity.note ?? "-")")
        check("pi asks nothing: no mark", piTab.activity.mark == .none, "\(piTab.activity.mark)")

        // The Inbox: Gemini's choices as buttons, opencode's said only.
        app.refreshInbox()
        let geminiEntry = app.inbox.entries.first { $0.id == geminiTab.id }
        let opencodeEntry = app.inbox.entries.first { $0.id == opencodeTab.id }
        check("both are in the Inbox", geminiEntry != nil && opencodeEntry != nil, "\(app.inbox.entries.map(\.title))")
        check(
            "Gemini's choices are read", geminiEntry?.prompt?.choices.map(\.label) == ["Allow once", "Allow for this session", "No, suggest changes (esc)"],
            "\(geminiEntry?.prompt?.choices.map(\.label) ?? [])")
        check("and its card says what it asks", geminiEntry?.headline.contains("wants to run [npm]") == true, geminiEntry?.headline ?? "")
        check("opencode's has no buttons, only its words", opencodeEntry?.prompt == nil && opencodeEntry?.note == "Permission required — $ npm run migrate")

        // Answered from the Inbox: the digit alone, as Gemini takes it.
        if let choice = geminiEntry?.prompt?.default {
            app.answer(choice, in: geminiTab.id)
        }
        check(
            "Gemini gets the digit and no Return", await eventually(8) { (try? String(contentsOf: answer, encoding: .utf8)).map { $0.hasPrefix("1|") && $0 != "1|0" } ?? false },
            (try? String(contentsOf: answer, encoding: .utf8)) ?? "nothing")
        check("its question gone, the mark goes", await eventually(15) { geminiTab.activity.mark == .none && geminiTab.screenAsk == nil })

        // opencode answered in its tab (here: the stand-in moves on).
        try? Data().write(to: go)
        check("opencode's too", await eventually(15) { opencodeTab.activity.mark == .none && opencodeTab.screenAsk == nil })
        await bridgeHintChecks(bin: bin, opencodeTab: opencodeTab, piTab: piTab)
        if let elsewhere { app.store.select(elsewhere) }
        await quietAgentChecks(bin: bin, piTab: piTab)
        await agentReviewChecks(piTab: piTab)
    }

    /// MCP-U5: an agent typed into a plain tab gets none of Overterm's
    /// tools, and its pane's header says so with Copy for the line that
    /// would; Overterm's own opencode tab and pi (no MCP) say nothing.
    func bridgeHintChecks(bin: URL, opencodeTab: Tab, piTab: Tab) async {
        guard BrowserBridge.shared.isServing else { return check("the bridge serves, for the hint", false) }
        app.newTab(in: scratch)
        guard let plain = app.store.selected, let content = app.window?.contentView else { return check("a plain tab", false) }
        let pane = plain.terminal
        _ = await eventually(15) { pane.shellReported }
        await pause(0.5)
        pane.insertText("(exec -a opencode /bin/bash \(bin.path)/pi.sh)")
        pane.pressReturn()
        let blocks = app.blocks(of: pane)
        check(
            "an agent typed into a plain tab: its header says it has no Overterm tools",
            await eventually(15) { blocks.shownBridgeHint?.text == "opencode has no Overterm tools" },
            "\(String(describing: blocks.shownBridgeHint)) seen: \(plain.paneResumes.values.map(\.agent.rawValue))")
        Self.accessibilityTree(true)
        check("drawn in the header, with Copy", await eventually(5) { Self.accessibilityPress("pane.bridgeHint.copy", in: content, press: false) })
        Self.accessibilityTree(false)
        check("Overterm's own opencode tab says nothing", app.blocks(of: opencodeTab.terminal).shownBridgeHint == nil)
        check("nor pi, which has no MCP", app.blocks(of: piTab.terminal).shownBridgeHint == nil)
        if let hint = blocks.shownBridgeHint {
            app.copyBridgeLine(hint, in: pane)
            let copied = NSPasteboard.general.string(forType: .string) ?? ""
            check("Copy puts the line that starts it with the bridge", copied.contains("OPENCODE_CONFIG_CONTENT=") && copied.contains(" opencode"), copied)
            check("and the header says what to do with it", blocks.notice?.text == hint.copied, blocks.notice?.text ?? "nothing")
            blocks.bridgeHintDismissed = hint.identity
            check("dismissed, it goes for this run", blocks.shownBridgeHint == nil)
        }
        pane.pressControlC()
    }

    /// AGT-N8: an agent that says it works — its timer ticking — with
    /// nothing new on its screen goes quiet; new words take it back; an
    /// idle one (pi at its prompt) never is.
    func quietAgentChecks(bin: URL, piTab: Tab) async {
        app.quietAfterOverride = 6
        defer { app.quietAfterOverride = nil }
        let next = bin.appendingPathComponent("quiet-next")
        let script = """
            echo 'Running the migration'
            i=0
            while [ ! -f '\(next.path)' ]; do i=$((i+1)); printf '\\r⠋ Working (%ss • esc to interrupt)' "$i"; sleep 1; done
            printf '\\nMigration applied\\n'
            while :; do i=$((i+1)); printf '\\r⠙ Working (%ss • esc to interrupt)' "$i"; sleep 1; done
            """
        try? script.write(to: bin.appendingPathComponent("working.sh"), atomically: true, encoding: .utf8)
        app.newTab(in: scratch, agent: .opencode, startAgent: false)
        guard let tab = app.store.selected else { return check("a working agent's tab", false) }
        _ = await eventually(15) { tab.terminal.shellReported }
        await pause(0.5)
        tab.terminal.insertText("(exec -a opencode /bin/bash \(bin.path)/working.sh)")
        tab.terminal.pressReturn()
        app.newTab(in: scratch)
        let elsewhere = app.store.selected

        check(
            "a working agent with nothing new goes quiet", await eventually(40) { tab.quiet?.kind == .stalled },
            "\(String(describing: tab.quiet))")
        let words = tab.quiet.map { $0.text(agent: "opencode", now: Date()) } ?? ""
        check("and says so", words.hasPrefix("opencode seems to be working, but nothing new for"), words)
        check("told nobody: the notification is off by default", !Settings.shared.bool("notifications.quiet"))
        check("an idle agent is never quiet", piTab.quiet == nil, "\(String(describing: piTab.quiet))")
        try? Data().write(to: next)
        check("new words on its screen take it back", await eventually(20) { tab.quiet == nil }, "\(String(describing: tab.quiet))")
        if let elsewhere { app.store.select(elsewhere) }
    }
}

extension E2ERunner {
    /// ACT-N3: every launch path's command carries the mass kill rules —
    /// Claude Code's in the one `--disallowedTools` word, last; opencode's
    /// in its `OPENCODE_PERMISSION`; Codex said not guarded on its pane;
    /// the setting off, nothing added.
    func killGuardChecks(opencode: String, gemini: String) async {
        let claude = app.agentCommand(.claude, in: scratch)
        check("Claude Code's launch carries the kill rules", AgentKillGuard.carriesRules(claude.command) && claude.kills == .denied, claude.command)
        check("in the one --disallowedTools word, last", claude.command.components(separatedBy: "--disallowedTools").count == 2 && claude.command.hasSuffix(")'"))
        check("opencode's deny pkill", opencode.contains("\"pkill*\":\"deny\""), opencode)
        let codex = app.agentCommand(.codex, in: scratch)
        check("Codex isn't guarded against kills, and says so", { if case .notGuarded = codex.kills { true } else { false } }())
        check("nothing of it on Codex's line", !codex.command.contains("pkill"), codex.command)

        // A resumed agent is started as a new one is.
        let resumed = app.agentCommand(.claude, base: "claude --resume e2e-session", in: scratch).command
        check("a resumed agent carries them", resumed.hasPrefix("claude --resume e2e-session") && AgentKillGuard.carriesRules(resumed), resumed)

        // The pane remembers, and Codex's header says so.
        app.newTab(in: scratch, agent: .codex, startAgent: false)
        guard let codexTab = app.store.selected, codexTab.agent == .codex else { return check("a Codex tab", false) }
        check("its pane knows it isn't guarded", { if case .notGuarded = codexTab.terminal.killGuard { true } else { false } }())
        Self.accessibilityTree(true)
        check("its header says \"kills not guarded\"", await eventually(5) { Self.accessibilityPress("pane.killsNotGuarded", in: self.window.contentView ?? NSView(), press: false) })
        Self.accessibilityTree(false)
        app.newTab(in: scratch, agent: .claude, startAgent: false)
        check("a Claude tab's pane knows it was guarded", app.store.selected?.terminal.killGuard == .denied)

        // Off: nothing added.
        Settings.shared.set("agents.killGuard", .bool(false))
        let off = app.agentCommand(.claude, in: scratch)
        check("the setting off, no kill rules", !off.command.contains("Bash(pkill") && off.kills == .none, off.command)
        Settings.shared.set("agents.killGuard", .bool(true))
    }

    /// ERA-N6: the policy profiles on every launch path — force-push, gh pr
    /// merge and docker prune always, the production cluster's only where
    /// kubectl reaches one (a pin, else the files' current context; unread,
    /// denied); Codex's pane says "not guarded"; a permission mode picked
    /// in Settings or for one New Task on the line, never a skipping one.
    func policyProfileChecks() async {
        let always: [AgentPolicyProfile] = [.forcePush, .pullRequestMerge, .dockerPrune]
        // Nothing marked production: a cluster's name denies nothing.
        let named = KubeTerminalPin(
            context: "acme-prod", cluster: "acme-prod", user: "acme", namespace: nil, displayName: "acme-prod", isProduction: false)
        let unmarked = app.agentCommand(.claude, in: scratch, kubePin: named)
        check("a tab pinned to an unmarked acme-prod isn't production's", unmarked.policy == .denied(always), "\(unmarked.policy)")
        Settings.shared.set("kubernetes.contexts", .entries(["acme-prod": ["class": .string("production")]]))
        defer { Settings.shared.set("kubernetes.contexts", nil) }
        // The plain kubectl's files read: an isolated run's have no production context.
        await KubeAmbientContexts.shared.readOnce()
        let claude = app.agentCommand(.claude, in: scratch)
        check(
            "Claude Code's launch carries force-push, merge and prune rules", always.allSatisfy { AgentPolicy.carries($0, claude.command) },
            claude.command)
        check("not the production cluster's where kubectl reaches none", claude.policy == .denied(always), "\(claude.policy)")
        check("still one --disallowedTools word", claude.command.components(separatedBy: "--disallowedTools").count == 2)
        let production = KubeTerminalPin(
            context: "acme-prod", cluster: "acme-prod", user: "acme", namespace: nil, displayName: "acme-prod", isProduction: true)
        let pinned = app.agentCommand(.claude, in: scratch, kubePin: production)
        check(
            "a tab pinned to production denies kubectl's and helm's writes",
            pinned.policy == .denied(AgentPolicyProfile.allCases) && AgentPolicy.carries(.productionClusterWrites, pinned.command), pinned.command)
        let dev = KubeTerminalPin(context: "kind-dev", cluster: "kind-dev", user: "dev", namespace: nil, displayName: "kind-dev", isProduction: false)
        check("a tab pinned to a dev context doesn't", app.agentCommand(.claude, in: scratch, kubePin: dev).policy == .denied(always))
        // A class with letters missing: which context is production isn't known.
        let kept = Settings.shared.fileText
        Settings.shared.save(text: "{ \"kubernetes.contexts\": { \"acme-prod\": { \"class\": \"prod\" } } }\n")
        for (name, pin) in [("a plain tab", nil), ("a tab pinned to a dev context", dev)] as [(String, KubeTerminalPin?)] {
            let start = app.agentCommand(.claude, in: scratch, kubePin: pin)
            check(
                "a context's class not understood: \(name) denies kubectl's and helm's writes",
                start.policy == .denied(AgentPolicyProfile.allCases) && AgentPolicy.carries(.productionClusterWrites, start.command), start.command)
        }
        Settings.shared.save(text: kept)
        check(
            "mended, it denies none of them", app.agentCommand(.claude, in: scratch, kubePin: dev).policy == .denied(always),
            "\(Settings.shared.marksNotRead)")
        let opencode = app.agentCommand(.opencode, in: scratch).command
        check("opencode's deny force-push", opencode.contains("\"git push --force*\":\"deny\""), opencode)
        let codex = app.agentCommand(.codex, in: scratch)
        check("Codex isn't guarded, and says so", { if case .notGuarded(_, let profiles) = codex.policy { profiles == always } else { false } }())
        let resumed = app.agentCommand(.claude, base: "claude --resume e2e-session", in: scratch).command
        check("a resumed agent carries them", AgentPolicy.carries(.forcePush, resumed), resumed)

        // The pane: Codex's header says it, in one chip with the kills'.
        app.newTab(in: scratch, agent: .codex, startAgent: false)
        guard let codexTab = app.store.selected, codexTab.agent == .codex else { return check("a Codex tab", false) }
        check("its pane knows the profiles weren't applied", { if case .notGuarded = codexTab.terminal.policyGuard { true } else { false } }())
        let said = KillsNotGuardedLabel.said(kills: codexTab.terminal.killGuard, policy: codexTab.terminal.policyGuard)
        check("its chip says \"not guarded\", a seat belt where it can", said?.text == "not guarded" && said?.help.contains("seat belt") == true)
        Self.accessibilityTree(true)
        check(
            "the chip is drawn",
            await eventually(5) {
                Self.accessibilityElementTexts(self.window.contentView ?? NSView()).contains { $0.contains("not guarded") }
            })
        Self.accessibilityTree(false)

        // A profile off: its rules gone, the others kept.
        Settings.shared.set(AgentPolicyProfile.forcePush.settingKey, .bool(false))
        let off = app.agentCommand(.claude, in: scratch)
        check("force-push off, its rules gone", !AgentPolicy.carries(.forcePush, off.command) && off.policy == .denied([.pullRequestMerge, .dockerPrune]))
        Settings.shared.set(AgentPolicyProfile.forcePush.settingKey, nil)

        // The permission mode: Settings', New Task's over it; a skipping one is never offered.
        Settings.shared.set(Agent.claude.permissionModeKey, .string("acceptEdits"))
        let accepting = app.agentCommand(.claude, in: scratch).command
        check("Settings' mode is on the line", accepting.hasPrefix("claude --permission-mode acceptEdits"), accepting)
        let planning = app.agentCommand(.claude, in: scratch, mode: "plan").command
        check("New Task's mode wins for its task", planning.hasPrefix("claude --permission-mode plan") && !planning.contains("acceptEdits"), planning)
        Settings.shared.set(Agent.claude.permissionModeKey, nil)
        check("by default, no mode added", !app.agentCommand(.claude, in: scratch).command.contains("--permission-mode"))
        check(
            "no offered mode skips permissions",
            Agent.allCases.flatMap(\.permissionModes).allSatisfy { mode in !AgentPermissionMode.skipping.contains { mode.flags.contains($0) } })
    }

    /// ERA-G2: Claude Code's launch names Overterm's hooks file, and the
    /// hook's own line, run in a real pane with that pane's environment,
    /// reaches the bridge — the tab marked with the tool, the Inbox's card
    /// saying it, the mark gone when the agent moves on.
    func agentHooksChecks() async {
        guard BrowserBridge.shared.takesHooks else { return check("the bridge takes hooks (agents.hooks)", false) }
        let claude = app.agentCommand(.claude, in: scratch).command
        let file = AgentLaunchFiles.directory.appendingPathComponent("claude-hooks.json")
        check("Claude gets Overterm's hooks for its launch", claude.contains("--settings '\(file.path)'"), claude)
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        let mode = (try? FileManager.default.attributesOfItem(atPath: file.path))?[.posixPermissions] as? Int
        check(
            "the hooks file is the user's alone, and names the token without holding it",
            mode == 0o600 && text.contains("$OVERTERM_MCP_TOKEN") && !text.contains(BrowserBridge.shared.token(forPane: "e2e-none")), text)
        BrowserBridge.shared.tokens.revoke("e2e-none")

        app.newTab(in: scratch)
        guard let tab = app.store.selected, let pane = app.store.selected?.terminal else { return check("a hook's tab", false) }
        check("its shell is up", await eventually(15) { pane.shellReported })
        app.newTab(in: scratch)  // the hook's tab is behind another
        let hook = out("hook.sh")
        try? AgentHooks.command.write(to: hook, atomically: true, encoding: .utf8)
        let asks = #"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"make deploy --token s3cr3t"}}"#
        let runs = #"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"make deploy"}}"#
        // One command standing in for the agent's run: what its hooks said
        // is forgotten once the command that ran them ends.
        pane.insertText("printf '%s' '\(asks)' | sh \(hook.path); read go; printf '%s' '\(runs)' | sh \(hook.path); sleep 3")
        pane.pressReturn()
        check(
            "a hook marks its tab waiting, the tool in its words",
            await eventually(8) { tab.activity.fromHook && tab.activity.note?.contains("Bash: make deploy") == true }, tab.activity.note ?? "")
        check("the secret in its command masked", tab.activity.note?.contains("s3cr3t") == false, tab.activity.note ?? "")
        app.refreshInbox()
        let entry = app.inbox.entries.first { $0.id == tab.id }
        check("the Inbox's card says the tool as data", entry?.hookTool?.name == "Bash", "\(String(describing: entry?.hookTool))")
        pane.insertText("go")
        pane.pressReturn()
        check("allowed and running, the mark goes", await eventually(8) { tab.activity.mark == .none }, "\(tab.activity.mark)")
        check("the pane is working by its hooks", app.agentHook(ofPane: pane)?.phase == .working)
        check("and forgotten once its run ends", await eventually(8) { app.agentHook(ofPane: pane) == nil })
    }
    /// ERA-N4: a pane's prompt queue goes only when its agent's hooks say
    /// the turn ended — one at a time, never at a question — and says why
    /// it waits in the pane's header. A shell stands in for the agent; the
    /// hooks are told to the window as the bridge would.
    func promptQueueChecks() async {
        app.newTab(in: scratch)
        guard let tab = app.store.selected, let window = app.window, let content = window.contentView else {
            return check("a queue's tab", false)
        }
        let pane = tab.terminal
        check("its shell is up", await eventually(15) { pane.shellReported })
        let blocks = app.blocks(of: pane)
        let tag = pane.processTag
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }

        let first = out("queued-first")
        let second = out("queued-second")
        check("no hooks: queued, never sent on a guess", app.queuePrompt("echo one > \(first.path)", in: pane))
        check("it says it waits for the hooks", blocks.promptQueueHold == .noHooks, "\(String(describing: blocks.promptQueueHold))")
        check("the header says what is queued", await eventually(5) { Self.accessibilityPress("pane.promptQueue", in: content, press: false) })
        app.queuePrompt("echo two > \(second.path)", in: pane)

        app.receiveAgentHook(tag: tag, event: .turnStarted)
        check("held while the turn runs", blocks.promptQueueHold == .working, "\(String(describing: blocks.promptQueueHold))")
        app.receiveAgentHook(tag: tag, event: .asks(AgentHooks.Tool(name: "Bash", detail: "make deploy")))
        check("held at a question", blocks.promptQueueHold == .asking, "\(String(describing: blocks.promptQueueHold))")
        app.receiveAgentHook(tag: tag, event: .turnStarted)
        app.receiveAgentHook(tag: tag, event: .turnEnded(nil))
        check("the turn just ended: settling", blocks.promptQueueHold == .settling, "\(String(describing: blocks.promptQueueHold))")
        check("the first one is typed and sent once it settles", await eventually(8) { FileManager.default.fileExists(atPath: first.path) })
        check("only the first", blocks.promptQueue.count == 1 && !FileManager.default.fileExists(atPath: second.path))
        // Its command ended (the stand-in's): the next waits for the hooks again.
        check("the rest paused once the agent's run ends", await eventually(8) { blocks.promptQueue.paused })
        app.receiveAgentHook(tag: tag, event: .turnEnded(nil))
        try? await Task.sleep(for: .seconds(2.5))
        check("paused: nothing goes", !FileManager.default.fileExists(atPath: second.path))
        blocks.promptQueue.paused = false
        app.drainPromptQueues()
        check("resumed, the second goes", await eventually(8) { FileManager.default.fileExists(atPath: second.path) })
        check("and the header's label is gone", await eventually(5) { !Self.accessibilityPress("pane.promptQueue", in: content, press: false) })
        // Its file is there before its command has ended, and that end
        // pauses whatever is queued by then.
        check("the second's run ended too", await eventually(8) { app.agentHook(ofPane: pane) == nil })
        await scheduledPromptChecks(pane: pane, content: content)
    }

    /// #61: a queued prompt with a time is held until then, said in the
    /// header and kept by the session, then sent by the queue's own rules;
    /// a daily one stays for the next day.
    func scheduledPromptChecks(pane: TerminalView, content: NSView) async {
        let blocks = app.blocks(of: pane)
        let tag = pane.processTag
        let third = out("queued-scheduled")
        check("a prompt queued to schedule", app.queuePrompt("echo three > \(third.path)", in: pane))
        guard let id = blocks.promptQueue.items.first?.id else { return check("its item", false) }
        let at = Date().addingTimeInterval(10)
        app.schedulePrompt(id, in: pane, at: at, daily: true)
        app.receiveAgentHook(tag: tag, event: .turnStarted)
        app.receiveAgentHook(tag: tag, event: .turnEnded(nil))
        check(
            "its time not come: held, and said", blocks.promptQueueHold == .scheduled(at), "\(String(describing: blocks.promptQueueHold))")
        check(
            "the header says when the next one goes",
            await eventually(4) { Self.accessibilityElementTexts(content).contains { $0.contains("1 queued, next") } })
        check(
            "the session keeps it", app.sessionState.tabs.contains { $0.paneQueues?.contains { $0?.items.first?.id == id } == true })
        check("sent once its time came", await eventually(20) { FileManager.default.fileExists(atPath: third.path) })
        // By when its file was written: on a slow Mac the checks above may
        // themselves last until its time.
        let written = (try? FileManager.default.attributesOfItem(atPath: third.path))?[.modificationDate] as? Date
        check("nothing sent before its time", written.map { $0 >= at } == true, "\(String(describing: written)), its time \(at)")
        check(
            "daily: kept, a day on",
            blocks.promptQueue.items.first?.schedule.map { $0.notBefore > at.addingTimeInterval(23 * 3600) } == true,
            "\(blocks.promptQueue.items)")
        blocks.promptQueue.clear()
        app.drainPromptQueues()
        app.saveSession()
    }
    /// ERA-U7: Ask Agent's Send types and presses Return only when the
    /// target's own hooks say its turn is over; mid-turn it is queued for
    /// then; with no hooks it is typed only. "Stay here" leaves you where
    /// you are. A shell stands in for the agent, its hooks told to the window.
    func askAgentSendChecks() async {
        app.newTab(in: scratch)
        guard let target = app.store.selected, let window = app.window else { return check("an Ask Agent target", false) }
        let pane = target.terminal
        check("its shell is up", await eventually(15) { pane.shellReported })
        app.newTab(in: scratch)
        guard let here = app.store.selected else { return check("a tab to stay in", false) }
        check("its shell is up too", await eventually(15) { here.terminal.shellReported })
        let tag = pane.processTag
        let ended = Date().addingTimeInterval(-5)
        app.receiveAgentHook(tag: tag, event: .turnStarted, now: ended.addingTimeInterval(-1))
        app.receiveAgentHook(tag: tag, event: .turnEnded(nil), now: ended)

        // The sheet offers Send for a target whose hooks speak, Type It a key away.
        app.presentAskAgent(text: "ask-send-check", command: nil, folder: nil, targets: [target])
        check("the sheet opens", await eventually(3) { window.attachedSheet != nil })
        check("Send is offered where the hooks speak", app.askAgent.chosenSends)
        Self.accessibilityTree(true)
        func button(_ id: String) -> Bool {
            guard let root = window.attachedSheet?.contentView else { return false }
            return Self.accessibilityPress(id, in: root, press: false)
        }
        check("Send ↩, and Type It a keystroke away", await eventually(5) { button("askAgent.send") && button("askAgent.typeIt") })
        Self.accessibilityTree(false)
        (window.attachedSheet?.contentViewController as? NSHostingController<AskAgentView>)?.rootView.cancel()
        check("Cancel puts it away", await eventually(5) { window.attachedSheet == nil })

        let sent = out("ask-sent")
        let outcome = app.send(AgentText(scrubbing: "echo sent > \(sent.path)"), toAgent: target, staying: true)
        check("idle by its hooks: sent", outcome == .sent, "\(outcome)")
        check("Return pressed: it ran", await eventually(8) { FileManager.default.fileExists(atPath: sent.path) })
        check("staying here: the tab you were in is still in front", app.store.selected === here)
        check("and it says what was done", app.blocks(of: here.terminal).notice?.text.hasPrefix("Sent to") == true)
        check("its run ended: its hooks forgotten", await eventually(8) { self.app.agentHook(ofPane: pane) == nil })

        let queued = out("ask-queued")
        app.receiveAgentHook(tag: tag, event: .turnStarted)
        let midTurn = app.send(AgentText(scrubbing: "echo queued > \(queued.path)"), toAgent: target, staying: true)
        check("mid-turn: queued for its end, never typed into it", midTurn == .queued(.working), "\(midTurn)")
        check("nothing typed yet", app.blocks(of: pane).promptQueue.count == 1 && !FileManager.default.fileExists(atPath: queued.path))
        app.receiveAgentHook(tag: tag, event: .turnEnded(nil))
        check("sent once the turn ended", await eventually(8) { FileManager.default.fileExists(atPath: queued.path) })
        check("its hooks forgotten again", await eventually(8) { self.app.agentHook(ofPane: pane) == nil })

        let typed = out("ask-typed")
        let silent = app.send(AgentText(scrubbing: "echo typed > \(typed.path)"), toAgent: target, staying: false)
        check("no hooks: typed only, Return yours", silent == .typedOnly, "\(silent)")
        check("not staying: its tab is in front", app.store.selected === target)
        try? await Task.sleep(for: .seconds(1))
        check("and nothing ran", !FileManager.default.fileExists(atPath: typed.path))
        pane.pressControlC()
    }
}
#endif
