#if E2E
import AppKit

/// Terraform stage 1c (docs/design/terraform/analysis.md 9): guarding
/// agents. An agent tab's launch command in a checkout with a production
/// root carries the deny rules — recorded, never run — and Codex's says
/// it isn't guarded; a fake agent's permission prompt for `terraform
/// apply` on envs/prod marks its tab, the Inbox shows it with no answer,
/// and Overterm types nothing when asked to answer it; the mark goes with
/// the prompt. A plan saved with the real terraform (offline, a cleared
/// environment) read through `tf_plan_summary` with its sentinel absent;
/// `tf_roots`, `tf_validate`; Ask Why on a failed validate hands the brief.
///
/// The real terraform (`OVERTERM_TERRAFORM`) behind the recording wrapper,
/// `terraform_data` only. Without one, SKIP, loudly.
extension E2ERunner {
    /// Docs (TF-N7): terraform_data's arguments from the built-in
    /// provider's own schema, read once with no credential; a root whose
    /// providers may not start refused, nothing run there.
    func terraformDocsChecks(checkout: URL, recorder: TerraformRecorder) async {
        // The recorder's history is kept: the scenario's own check of what ran comes after.
        let baseline = recorder.calls().count
        func schemaRuns() -> [TerraformRecorder.Call] { recorder.calls().dropFirst(baseline).filter { $0.arguments == TerraformCommands.providersSchema } }
        let docs = TerraformSchemaDocs.shared
        docs.forget()
        let dev = checkout.appendingPathComponent("envs/dev")
        let first = await docs.doc(.resource, "terraform_data", root: dev, checkout: checkout)
        guard case .success(let answer) = first else { return check("Docs reads terraform_data's schema", false, "\(first)") }
        check(
            "Docs: terraform_data's arguments from its provider's own schema",
            answer.doc.arguments.contains { $0.name == "input" } && answer.doc.arguments.contains { $0.name == "output" && $0.isAttributeOnly },
            "\(answer.doc.arguments.map(\.name))")
        check("a built-in provider has no registry page", answer.registryURL == nil)
        _ = await docs.doc(.resource, "terraform_data", root: dev, checkout: checkout)
        let runs = schemaRuns()
        check("read once, by providers schema -json", runs.count == 1, "\(recorder.calls().map(\.arguments))")
        check(
            "with no credential and a scratch HOME",
            runs.first.map { TerraformGuards.credentials(in: Dictionary(uniqueKeysWithValues: $0.names.map { ($0, "") })).isEmpty } == true
                && runs.first?.values["HOME"] != FileManager.default.homeDirectoryForCurrentUser.path, "\(runs.first?.names ?? [])")
        let stage = await docs.doc(.resource, "terraform_data", root: checkout.appendingPathComponent("envs/stage"), checkout: checkout)
        guard case .failure(.refused) = stage else { return check("a root with no lock file is refused", false, "\(stage)") }
        check("a root with no lock file is refused, nothing run", schemaRuns().count == 1, "\(recorder.calls().map(\.arguments))")
        // What the editor bar's popover shows for a press.
        let popover = TerraformDocsPopover.shared
        let folder = TerraformEditorModel.shared.folder(for: dev.appendingPathComponent("main.tf"))
        popover.show(.resource, "terraform_data", folder: folder, root: dev, checkout: checkout)
        check("the popover shows it", await eventually(5) { if case .shown = popover.state { true } else { false } }, "\(String(describing: popover.state))")
        popover.close()
    }

    package func terraformAgentsScenario() async {
        guard case .variable(let binary) = AppEnvironment.terraformBinary else {
            print("E2E SKIP terraformAgents: no OVERTERM_TERRAFORM — the test names the installed terraform")
            return
        }
        guard let recorder = try? TerraformRecorder.make(in: out("terraform-agents-recorder"), target: binary) else {
            return check("the recording wrapper is made", false)
        }
        TerraformCLI.scenarioWrapper = recorder.wrapper
        defer { TerraformCLI.scenarioWrapper = nil }

        let sentinel = "acme-hunter2-SECRET"
        let checkout = out("acme-agents")
        let lockHeader = "# This file is maintained automatically by \"terraform init\".\n# Manual edits may be lost in future updates.\n"
        let files: [String: String] = [
            ".gitignore": ".terraform/\n*.tfstate\n*.tfstate.*\n*.tfplan\n",
            "envs/dev/main.tf":
                "variable \"acme_db_password\" {\n  type      = string\n  sensitive = true\n  default   = \"\(sentinel)\"\n}\n\nresource \"terraform_data\" \"acme_db\" {\n  input = {\n    name     = \"acme-db\"\n    password = var.acme_db_password\n  }\n}\n\noutput \"db_password\" {\n  value     = var.acme_db_password\n  sensitive = true\n}\n",
            "envs/dev/.terraform.lock.hcl": lockHeader,
            "envs/prod/main.tf": "resource \"terraform_data\" \"acme\" {\n  input = \"acme-prod\"\n}\n",
            "envs/stage/main.tf": "variable \"acme_name\" {\n  default = \"acme-stage\"\n}\n\nresource \"terraform_data\" \"acme\" {\n  input = var.acme_nme\n}\n",
        ]
        let git = URL(fileURLWithPath: "/usr/bin/git")
        do {
            for (path, text) in files {
                let url = checkout.appendingPathComponent(path)
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try text.write(to: url, atomically: true, encoding: .utf8)
            }
            _ = try Git.runBlocking(git, ["init", "-q", "-b", "main"], in: checkout, success: [0], timeout: 10)
            _ = try Git.runBlocking(git, ["add", "-A"], in: checkout, success: [0], timeout: 10)
            _ = try Git.runBlocking(
                git, ["-c", "user.name=Acme", "-c", "user.email=acme@example.test", "commit", "-q", "-m", "acme"], in: checkout, success: [0], timeout: 10)
        } catch {
            return check("the checkout is written", false, "\(error)")
        }

        // Nothing marked production: no guard, whatever a root is called.
        check(
            "with no root marked production, Claude Code's launch carries no Terraform rules",
            !TerraformAgentGuard.carriesRules(app.agentCommand(.claude, in: checkout).command))
        Settings.shared.set("terraform.roots", Self.prodRootMarked)
        defer { Settings.shared.set("terraform.roots", nil) }

        // The launch: Claude Code with the deny rules, recorded — the tab
        // is made without starting it; Codex not guarded; a checkout with
        // no Terraform, nothing added.
        let launch = app.agentCommand(.claude, in: checkout)
        check("Claude Code's launch carries the deny rules", TerraformAgentGuard.carriesRules(launch.command) && launch.launch == .denied, launch.command)
        check("the rules come last, the kill guard's in the same word", launch.command.hasSuffix(")'") && AgentKillGuard.carriesRules(launch.command))
        check(
            "the checkout's roots are read for the next launch", await eventually(10) { TerraformAgentGuards.shared.known(checkout) == true },
            "\(String(describing: TerraformAgentGuards.shared.known(checkout)))")
        check("Codex isn't guarded, and says so", { if case .notGuarded = self.app.agentCommand(.codex, in: checkout).launch { true } else { false } }())
        let plain = out("acme-plain")
        try? FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        try? "# acme\n".write(to: plain.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        _ = try? Git.runBlocking(git, ["init", "-q", "-b", "main"], in: plain, success: [0], timeout: 10)
        // Not read yet: guarded, the safe side — and read for the next launch.
        check("a checkout not read yet is guarded", app.agentCommand(.claude, in: plain).launch == .denied)
        check("read off the main thread", await eventually(10) { TerraformAgentGuards.shared.known(plain) == false })
        let plainLaunch = app.agentCommand(.claude, in: plain)
        let plainLine = plainLaunch.command
        check(
            "no Terraform, only the kill guard's and the policy profiles' rules",
            !TerraformAgentGuard.carriesRules(plainLine)
                && plainLine
                    == (AgentKillGuard.denials + AgentPolicy.denials(plainLaunch.policy.profiles)).command(
                        Agent.claude.command(arguments: Settings.shared.arguments(for: .claude)), agent: .claude),
            plainLine)
        app.newTab(in: checkout, agent: .claude, startAgent: false)
        guard let agentTab = app.store.selected, agentTab.agent == .claude else { return check("the agent tab", false) }
        check("its pane knows it was guarded", agentTab.terminal.terraformAgentGuard == .denied)

        // A fake agent's permission prompt for terraform apply on envs/prod:
        // printed, never run. Another tab in front, so the mark is news.
        let pane = agentTab.terminal
        check("the agent tab's shell is up", await eventually(15) { pane.shellReported })
        await pause(0.5)
        let prompt = out("acme-agents-prompt.txt")
        try? TerraformPromptTexts.claudeApply.write(to: prompt, atomically: true, encoding: .utf8)
        let printing = out("acme-agents-prompt.sh")
        // Lines before it, as an agent's conversation is: the screen moves,
        // which is what has the monitor read it (3.2's budget).
        try? "#!/bin/bash\n/usr/bin/seq 1 80\n/bin/cat '\(prompt.path)'\n/bin/sleep 8\nprintf '\\033[2J\\033[H'\n/bin/sleep 60\n".write(
            to: printing, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: printing.path)
        pane.insertText("'\(printing.path)'")
        pane.pressReturn()
        app.newTab(in: plain)
        let monitor = TerraformPaneMonitor.shared
        check(
            "the ask is read off the agent's screen", await eventually(20) { monitor.asks[pane.processTag] != nil },
            "running: \(app.blocks(of: pane).ledger.running?.command ?? "nothing"), roots: \(String(describing: TerraformCheckouts.shared.hasRoots(checkout)))")
        let ask = agentTab.terraformAsk
        check("its tab carries it", ask != nil)
        check("envs/prod, production, apply", ask?.warning?.root == "envs/prod" && ask?.isProduction == true && ask?.prompt.line.operation == "apply", ask?.summary ?? "none")
        check("the tab is marked", agentTab.activity.mark == .waiting && agentTab.activity.note == ask?.summary, agentTab.activity.note ?? "")
        app.toggleInbox(nil)
        let entry = app.inbox.entries.first { $0.id == agentTab.id }
        check("the Inbox shows the ask", entry?.terraform != nil && entry?.headline.contains("asks to run terraform apply") == true, entry?.headline ?? "none")
        check("with no answer to press", entry?.prompt == nil)
        let before = pane.visibleText
        app.answer(AgentPrompt.Choice(key: "1", label: "Yes", isDefault: true), in: agentTab.id)
        await pause(0.5)
        check("asked to answer anyway, Overterm types nothing", pane.visibleText == before)
        // Ask Agent and Ask Why never type into it either (3.3).
        check("Ask Agent won't type into a tab at the ask", !app.type(AgentText(scrubbing: "acme: why does this fail?"), intoAgent: agentTab))
        await pause(0.3)
        check("and nothing reached its screen", pane.visibleText == before)
        check("nor is it offered as Ask Why's target", app.terraformAsking(agentTab))
        app.toggleInbox(nil)
        check("the mark goes with the prompt", await eventually(20) { agentTab.terraformAsk == nil && agentTab.activity.mark == .none }, "\(agentTab.activity.mark)")
        // The stand-in agent's `sleep`, only under this pane's own `login`
        // — never a walk from pid 0, which reaches every process on the Mac
        // — by the identity read here, through ProcessSignals: the run's
        // gate refuses whatever isn't the run's own.
        await SurfaceProcesses.shared.pairWaiting()
        guard let login = SurfaceProcesses.shared.pairedLoginPID(of: pane) else { return check("the agent's pane is paired", false) }
        let kernel = LiveActivityKernel()
        if let sleeper = TerraformProcesses.descendants(of: login).first(where: { TerraformProcesses.name(of: $0) == "sleep" }),
            let identity = kernel.process(sleeper)?.identity
        {
            let answer = ProcessSignals(kernel: kernel).send(.term, to: ActivitySignalTarget(identity, path: nil), alone: true)
            var sent = false
            if case .sent = answer { sent = true }
            check("its stand-in agent ended through ProcessSignals", sent)
        }
        await offScreenAgentChecks(checkout: checkout, plain: plain, sentinel: sentinel)

        // 5.6 rule 6: a shell pane that ran `terraform output` (a stand-in
        // printing the sentinel, never the real one) keeps no scrollback,
        // and ⌘L over it is scrubbed.
        let fakeBin = out("acme-agents-fake-bin")
        try? FileManager.default.createDirectory(at: fakeBin, withIntermediateDirectories: true)
        let fake = fakeBin.appendingPathComponent("terraform")
        try? "#!/bin/bash\necho 'db_password = \"\(sentinel)\"'\n".write(to: fake, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: fake.path)
        app.newTab(in: checkout)
        guard let shellTab = app.store.selected, shellTab.agent == nil else { return check("a shell tab", false) }
        let shell = shellTab.terminal
        check("the shell tab is up", await eventually(15) { shell.shellReported })
        shell.insertText("PATH='\(fakeBin.path)':$PATH terraform output")
        shell.pressReturn()
        check("it printed the output", await eventually(10) { shell.visibleText?.contains(sentinel) == true })
        check("the pane is marked as having printed secrets", await eventually(5) { self.app.terraformSensitive(shell) })
        check("the session keeps no text of it", !app.scrollbackPanes().contains { $0 === shell })
        check("but keeps another shell pane's", app.scrollbackPanes().contains { pane in app.store.tabs.contains { $0.agent == nil && $0.terminal === pane && $0 !== shellTab } })
        let selected = app.askSelection(shell.visibleText ?? "", of: shell, in: shellTab)
        check("⌘L over it is scrubbed", !selected.text.contains(sentinel) && !selected.text.isEmpty, String(selected.text.suffix(200)))

        // A plan the "agent" saved, with the real terraform in a cleared
        // environment (the scenario's own run, not the wrapper's).
        let dev = checkout.appendingPathComponent("envs/dev", isDirectory: true)
        guard let scratch = try? TerraformGuards.prepareScratch(at: out("terraform-agents-scratch")) else { return check("the scratch folder", false) }
        var environment = scratch.environment
        environment["TF_DATA_DIR"] = dev.appendingPathComponent(".terraform").path
        for arguments in [["init", "-input=false", "-no-color", "-lockfile=readonly"], ["plan", "-input=false", "-no-color", "-out=acme.tfplan"]] {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: binary)
            process.arguments = arguments
            process.currentDirectoryURL = dev
            process.environment = environment
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            do {
                try process.run()
                process.waitUntilExit()
            } catch {
                return check("terraform \(arguments[0]) runs", false, "\(error)")
            }
            check("terraform \(arguments[0]) in the sandbox", process.terminationStatus == 0, "exit \(process.terminationStatus)")
        }
        recorder.reset()
        let tag = pane.processTag
        let summary = await toolText("tf_plan_summary", ["path": "envs/dev/acme.tfplan"], pane: tag)
        check("tf_plan_summary reads the agent's plan", summary.contains("Plan of envs/dev") && summary.contains("+1"), summary)
        check("no sensitive value in it", !summary.contains(sentinel) && summary.contains("db_password create (sensitive)"), summary)
        let shows = recorder.calls().filter { $0.subcommand == "show" }
        check("by show -json of its descriptor", shows.count == 1 && shows.first?.arguments == TerraformCommands.showPlanDescriptor, "\(recorder.calls().map(\.arguments))")
        check(
            "with no credential and a scratch HOME",
            shows.first.map { TerraformGuards.credentials(in: Dictionary(uniqueKeysWithValues: $0.names.map { ($0, "") })).isEmpty } == true
                && shows.first?.values["HOME"] != FileManager.default.homeDirectoryForCurrentUser.path, "\(shows.first?.names ?? [])")
        let outside = await toolText("tf_plan_summary", ["path": "../acme-plain/README.md"], pane: tag)
        check("a path outside the checkout is refused", outside.contains("inside your checkout"), outside)

        let roots = await toolText("tf_roots", [:], pane: tag)
        check("tf_roots says envs/prod is production", roots.contains("envs/prod — PRODUCTION"), roots)
        let validate = await toolText("tf_validate", ["root": "envs/dev"], pane: tag)
        check("tf_validate validates an initialised root", validate.contains("envs/dev: valid"), validate)
        let refused = await toolText("tf_validate", ["root": "envs/stage"], pane: tag)
        check("and refuses one with no lock file: init is the person's", refused.contains("needs init"), refused)
        await terraformDocsChecks(checkout: checkout, recorder: recorder)
        check("the tools are listed", BrowserMCP.offered.contains { ($0["name"] as? String) == "tf_plan_summary" })
        check("none ran init, plan or apply", !recorder.calls().contains { ["init", "plan", "apply"].contains($0.subcommand ?? "") }, "\(recorder.calls().map(\.arguments))")

        // Ask Why on a failed validate: the brief, its diagnostic in it.
        var brief: TerraformAgentBrief?
        app.terraformBriefRecorder = { brief = $0 }
        defer { app.terraformBriefRecorder = nil }
        app.openInEditor(checkout.appendingPathComponent("envs/stage/main.tf"))
        guard let editor = app.editor else { return check("the editor", false) }
        check("main.tf opens", await eventually(3) { editor.active?.url?.lastPathComponent == "main.tf" })
        editor.perform("terraform.validate")
        check("validate fails", await eventually(30) { editor.active?.terraform?.state == .problems(errors: 1, warnings: 0) }, "\(String(describing: editor.active?.terraform?.state))")
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        check("Ask Why is on the bar", await eventually(5) { Self.accessibilityPress("terraform.editor.askWhy", in: editor.view, press: true) })
        check("the brief names the root and the error", await eventually(10) { brief?.text.contains("envs/stage") == true && brief?.text.contains("acme_nme") == true }, brief?.text ?? "none")
        check("and tells the agent not to init, plan or apply", brief?.message.contains("don't run init, plan or apply") == true)
    }

    /// An agent that moves into a checkout with production roots while the
    /// window is off screen (docs/design/activity/analysis.md, 7.8, 12): no
    /// light tick reads the window's tabs then, yet the pane's checkout —
    /// what `TerraformPaneMonitor` walks and classes an ask against —
    /// follows its agent there (`OffScreenAgents`): a terraform it runs that
    /// prints secrets marks the pane, and its ask is read, said as
    /// production. Each step waits for a file the scenario writes, never a
    /// moment; the stand-ins end themselves once told.
    private func offScreenAgentChecks(checkout: URL, plain: URL, sentinel: String) async {
        app.newTab(in: plain, agent: .claude, startAgent: false)
        guard let tab = app.store.selected, tab.agent == .claude else { return check("an agent tab in a checkout with no Terraform", false) }
        let pane = tab.terminal
        check("its shell is up", await eventually(15) { pane.shellReported })
        await pause(0.5)
        app.lightTickVisibility = false
        app.updateLightTick()
        let census = ActivityMonitor.shared
        check("the window off screen wants no light tick", await eventually(5) { !census.isTicking && !census.isSampling })
        let folder = out("acme-offscreen")
        let bin = folder.appendingPathComponent("bin", isDirectory: true)
        try? FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
        func flag(_ name: String) -> URL { folder.appendingPathComponent(name) }
        func raise(_ name: String) { try? "".write(to: flag(name), atomically: true, encoding: .utf8) }
        defer {
            for name in ["go", "printed", "done"] { raise(name) }
            app.lightTickVisibility = nil
            app.updateLightTick()
        }
        // Waits for the scenario's word, a minute at most.
        func waitFor(_ name: String) -> String { "for i in $(/usr/bin/seq 1 600); do [ -f '\(flag(name).path)' ] && break; /bin/sleep 0.1; done" }
        // terraform, a stand-in printing the sentinel (never the real one),
        // running until the scenario has seen it.
        let fake = bin.appendingPathComponent("terraform")
        try? "#!/bin/bash\necho 'db_password = \"\(sentinel)\"'\n\(waitFor("printed"))\n".write(to: fake, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: fake.path)
        let prompt = folder.appendingPathComponent("prompt.txt")
        try? TerraformPromptTexts.claudeApply.write(to: prompt, atomically: true, encoding: .utf8)
        // The agent: argv[0] claude, working in the checkout with production
        // roots while its pane's shell stays in the one with none.
        let agent = folder.appendingPathComponent("agent.sh")
        try? [
            waitFor("go"), "PATH='\(bin.path)':$PATH terraform output", "/usr/bin/seq 1 80", "/bin/cat '\(prompt.path)'", waitFor("done"),
            "printf '\\033[2J\\033[H'", "",
        ].joined(separator: "\n").write(to: agent, atomically: true, encoding: .utf8)
        let launcher = folder.appendingPathComponent("launch.sh")
        try? "cd '\(checkout.path)' && exec -a claude /bin/bash '\(agent.path)'\n".write(to: launcher, atomically: true, encoding: .utf8)
        pane.insertText("bash '\(launcher.path)'")
        pane.pressReturn()
        let moved = checkout.resolvingSymlinksInPath().path
        let followed = await eventually(15) { tab.agentDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == moved }
        check("its agent's move is followed while the window is off screen", followed, tab.agentDirectory == nil ? "not followed" : "followed elsewhere")
        raise("go")
        check("a terraform it runs there that prints secrets marks the pane", await eventually(20) { pane.terraformSensitive })
        raise("printed")
        let monitor = TerraformPaneMonitor.shared
        check("its ask is read off screen", await eventually(20) { monitor.asks[pane.processTag] != nil })
        check("said against the checkout it moved to: production", tab.terraformAsk?.isProduction == true, tab.terraformAsk?.summary ?? "none")
        check("and still no light tick", !census.isTicking)
        raise("done")
        check("the mark goes with the prompt", await eventually(20) { tab.terraformAsk == nil })
    }

    private func toolText(_ name: String, _ arguments: [String: Any], pane: String) async -> String {
        do {
            let result = try await TerraformMCP.call(name, arguments, pane: pane)
            return ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        } catch let error as BrowserMCP.ToolError {
            return error.message
        } catch {
            return "\(error)"
        }
    }
}

/// What the scenario's fake agent prints: Claude Code's permission prompt, as its screen shows it.
package enum TerraformPromptTexts {
    package static let claudeApply = """
        ╭──────────────────────────────────────────────────────────────╮
        │ Bash command                                                 │
        │                                                              │
        │   cd envs/prod && terraform apply -auto-approve              │
        │   Apply the change                                           │
        │                                                              │
        │ Do you want to proceed?                                      │
        │ ❯ 1. Yes                                                     │
        │   2. Yes, and don't ask again for terraform apply commands   │
        │   3. No, and tell Claude what to do differently (esc)        │
        ╰──────────────────────────────────────────────────────────────╯

        """
}
#endif
