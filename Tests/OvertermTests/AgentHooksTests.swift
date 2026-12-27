import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// ERA-G2 (Overcraft-hq/issue-tracker#72, #28): Claude Code's own hooks as
/// data. The payloads below are Claude Code 2.1.322's own, captured in the
/// spike (docs/design/agent-hooks/spike.md), paths shortened.
@MainActor
final class AgentHooksTests: XCTestCase {
    private let base = #""session_id":"6fecd6ab","transcript_path":"/tmp/t.jsonl","cwd":"/tmp/work","permission_mode":"default""#

    private func payload(_ rest: String) -> Data { Data("{\(base),\(rest)}".utf8) }

    func testReadsClaudeCodesEvents() {
        XCTAssertEqual(AgentHooks.parse(payload(#""hook_event_name":"UserPromptSubmit","prompt":"do it""#)), .turnStarted)
        XCTAssertEqual(
            AgentHooks.parse(
                payload(#""hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"npm test","description":"run"},"tool_use_id":"toolu_1""#)),
            .toolStarting(.init(name: "Bash", detail: "npm test")))
        XCTAssertEqual(
            AgentHooks.parse(
                payload(
                    #""hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"rm -rf ./nothing-here","description":"remove"},"permission_suggestions":[]"#
                )),
            .asks(.init(name: "Bash", detail: "rm -rf ./nothing-here")))
        XCTAssertEqual(
            AgentHooks.parse(payload(#""hook_event_name":"Notification","message":"Claude needs your permission","notification_type":"permission_prompt""#)),
            .waits(asking: true, message: "Claude needs your permission"))
        XCTAssertEqual(
            AgentHooks.parse(payload(#""hook_event_name":"Notification","message":"Claude is waiting for your input","notification_type":"idle_prompt""#)),
            .waits(asking: false, message: "Claude is waiting for your input"))
        XCTAssertEqual(
            AgentHooks.parse(payload(#""hook_event_name":"Stop","stop_hook_active":false,"last_assistant_message":"\n\nAll tests pass.\nDetails…""#)),
            .turnEnded("All tests pass."))
    }

    /// Stage 2 of the sandbox: a Bash result the sandbox refused, as Claude
    /// Code 2.1.322's `PostToolUse` posts it (Spike H6's lab).
    func testABashResultTheSandboxRefusedIsRead() {
        let refused = payload(
            #""hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"cat \"$HOME/.ssh/id_test\"; echo \"exit=$?\""},"tool_response":{"stdout":"cat: /lab/home/.ssh/id_test: Operation not permitted\nexit=1","stderr":"","interrupted":false,"isImage":false},"tool_use_id":"toolu_0""#
        )
        XCTAssertEqual(
            AgentHooks.parse(refused),
            .refused(.init(name: "Bash", detail: #"cat "$HOME/.ssh/id_test"; echo "exit=$?""#), line: "cat: /lab/home/.ssh/id_test: Operation not permitted"))
        let fine = payload(
            #""hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"ls"},"tool_response":{"stdout":"a\nb","stderr":""}"#)
        XCTAssertNil(AgentHooks.parse(fine), "a command that went through says nothing")
        let edit = payload(
            #""hook_event_name":"PostToolUse","tool_name":"Edit","tool_input":{"file_path":"/w/a"},"tool_response":{"stdout":"Operation not permitted"}"#)
        XCTAssertNil(AgentHooks.parse(edit), "only Bash runs in the sandbox")
        XCTAssertEqual(AgentHooks.refusalLine(in: "x\n(eval):1: operation not permitted: ps\n"), "(eval):1: operation not permitted: ps")
        XCTAssertEqual(AgentHooks.refusalLine(in: "out\n<sandbox_violations>\nfile-read-data /x\n"), "The sandbox reported a violation")
        XCTAssertNil(AgentHooks.refusalLine(in: "Permission denied"))
        let secret = AgentHooks.refusalLine(in: "curl --token sekret: Operation not permitted") ?? ""
        XCTAssertFalse(secret.contains("sekret"), secret)
        // Its phase goes on as it was.
        let working = AgentHookPane(phase: .asking, since: Date(timeIntervalSince1970: 1))
        XCTAssertEqual(AgentHookPane.after(working, .refused(.init(name: "Bash"), line: "x")), working)
    }

    func testIgnoresWhatItDoesntUse() {
        XCTAssertNil(AgentHooks.parse(payload(#""hook_event_name":"SessionStart","source":"startup""#)))
        XCTAssertNil(AgentHooks.parse(payload(#""hook_event_name":"Notification","message":"x","notification_type":"auth_success""#)))
        XCTAssertNil(AgentHooks.parse(Data("not json".utf8)))
        XCTAssertNil(AgentHooks.parse(Data("{}".utf8)))
    }

    func testAToolsDetailIsMaskedAndOnlyWhatItActsOn() {
        let curl = AgentHooks.detail(tool: "Bash", input: ["command": "curl -u admin:hunter2 https://api.example.com --token sekret"])
        XCTAssertFalse(curl?.contains("hunter2") ?? true, curl ?? "")
        XCTAssertFalse(curl?.contains("sekret") ?? true, curl ?? "")
        let url = AgentHooks.detail(tool: "Bash", input: ["command": "psql postgres://me:pw123@db/app"])
        XCTAssertFalse(url?.contains("pw123") ?? true, url ?? "")
        XCTAssertEqual(AgentHooks.detail(tool: "Edit", input: ["file_path": "/w/App.swift", "old_string": "secret text", "new_string": "x"]), "/w/App.swift")
        XCTAssertNil(AgentHooks.detail(tool: "Task", input: ["prompt": "a long prompt"]), "a prompt isn't what a tool acts on")
        let long = AgentHooks.detail(tool: "Bash", input: ["command": String(repeating: "a", count: 500)])
        XCTAssertEqual(long?.count, AgentHooks.limit)
    }

    /// #104 rule 1: the file the launch names holds no token — the hook
    /// reads the pane's from its environment — and every hook is async and
    /// ends 0 (exit 2 from PreToolUse would block the tool).
    func testTheSettingsFileHoldsNoTokenAndNeverBlocks() throws {
        let text = AgentHooks.claudeSettings()
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
        let hooks = try XCTUnwrap(object["hooks"] as? [String: [[String: Any]]])
        XCTAssertEqual(Set(hooks.keys), Set(AgentHooks.claudeEvents))
        for (_, entries) in hooks {
            let hook = try XCTUnwrap((entries.first?["hooks"] as? [[String: Any]])?.first)
            XCTAssertEqual(hook["async"] as? Bool, true)
            XCTAssertEqual(hook["command"] as? String, AgentHooks.command)
        }
        XCTAssertTrue(AgentHooks.command.contains("$OVERTERM_MCP_TOKEN"))
        XCTAssertTrue(AgentHooks.command.hasSuffix("exit 0"))
        XCTAssertFalse(AgentHooks.command.contains("Bearer $"), "the token is never an argument of curl's")
        let token = BrowserBridge.shared.token(forPane: "pane-settings")
        XCTAssertFalse(text.contains(token))
        BrowserBridge.shared.tokens.revoke("pane-settings")
    }

    func testClaudeGetsTheFileForItsLaunchOnly() {
        var facts = AgentLaunch.Facts(serving: false)
        facts.claudeHooks = "/Support/agents/claude-hooks.json"
        XCTAssertTrue(AgentLaunch.make(.claude, facts).line("claude").contains("--settings '/Support/agents/claude-hooks.json'"))
        XCTAssertFalse(AgentLaunch.make(.codex, facts).line("codex").contains("--settings"), "Claude Code's alone")
        XCTAssertFalse(AgentLaunch.make(.claude, .init()).line("claude").contains("--settings"))
    }

    /// A person's own `--settings` stays the only one of the launch: ours,
    /// after it, would win, and theirs be lost without a word.
    func testAPersonsOwnSettingsFileKeepsOursOut() {
        for own in ["--settings ~/mine.json", "--settings=~/mine.json", "--model opus --settings '{\"env\":{}}'", "\"--settings\" x"] {
            for isTasks in [false, true] {
                var facts = AgentLaunch.Facts(arguments: isTasks ? "--model opus" : own, serving: true)
                if isTasks { facts.taskArguments = own }
                let plain = AgentLaunch.make(.claude, facts)
                facts.claudeHooks = "/S/claude-hooks.json"
                facts.claudeSandboxSettings = "/S/claude-sandbox-abc.json"
                XCTAssertEqual(AgentLaunch.make(.claude, facts), plain, own)
                XCTAssertTrue(plain.arguments.contains("--mcp-config"), "its tools stay")
            }
            // The sandbox is in ours: asked for, it is said that there is none.
            XCTAssertEqual(AgentSandbox.launch(for: .claude, isolation: .sandbox, profile: .init(), arguments: own), .conflicting("--settings"))
            let said = AgentSandbox.said(.conflicting("--settings"), agent: .claude)
            XCTAssertEqual(said?.text, "no sandbox · --settings")
            XCTAssertTrue(said?.help.contains("your own settings file") == true, said?.help ?? "")
        }
        for others in ["", "--model opus", "--setting-sources user", "--mcp-config --settingsx", "-- --settings x"] {
            XCTAssertFalse(AgentLaunch.bringsOwnSettings(others), others)
            var facts = AgentLaunch.Facts(arguments: others)
            facts.claudeHooks = "/S/claude-hooks.json"
            XCTAssertTrue(AgentLaunch.make(.claude, facts).line("claude").contains("--settings '/S/claude-hooks.json'"), others)
        }
        // Settings ▸ Agents' row still says that Claude Code takes a sandbox, and why not now.
        let row = AgentCapabilities.make(.claude, facts: .init(arguments: "--settings x"), terraform: nil)
        XCTAssertTrue(row.sandbox)
        XCTAssertTrue(row.sandboxHow.hasPrefix("Not with these arguments — Claude Code's arguments name your own settings file"), row.sandboxHow)
    }

    func testAHookReachesItsOwnPaneOnly() {
        let tokens = PaneTokens()
        let a = tokens.token(for: "pane-a")
        func request(_ path: String, _ bearer: String) -> HTTPRequest {
            HTTPRequest(method: "POST", path: path, headers: ["authorization": "Bearer \(bearer)"], body: Data())
        }
        XCTAssertEqual(BridgeServer.route(request("/hook/pane-a", a), tokens: tokens), .hook("pane-a"))
        XCTAssertEqual(BridgeServer.route(request("/hook/pane-b", a), tokens: tokens), .refused(status: 401))
        XCTAssertEqual(BridgeServer.route(request("/hooks/pane-a", a), tokens: tokens), .refused(status: 404))
    }

    /// The hook's own line, run by a shell as Claude Code runs it, against
    /// a bridge server on 127.0.0.1: the event arrives, the token from the
    /// environment, and a wrong token tells nothing.
    func testTheHookLineReachesTheBridge() throws {
        let tokens = PaneTokens()
        let token = tokens.token(for: "pane-h")
        let heard = expectation(description: "hook heard")
        var events: [String: AgentHooks.Event] = [:]
        let server = BridgeServer(tokens: tokens) { _, _ in nil }
        server.hook = { tag, event in
            events[tag] = event
            heard.fulfill()
        }
        let ready = expectation(description: "listening")
        nonisolated(unsafe) var port: UInt16 = 0
        server.start { found in
            port = found
            ready.fulfill()
        }
        wait(for: [ready], timeout: 5)
        defer { server.stop() }
        let body = #"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"make deploy"}}"#

        func run(token: String) throws -> Int32 {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/bin/sh")
            process.arguments = ["-c", AgentHooks.command]
            process.environment = [
                "PATH": "/usr/bin:/bin", AgentHooks.urlVariable: BrowserBridge.hookURL(port: port, tag: "pane-h"), AgentHooks.tokenVariable: token,
            ]
            let input = Pipe()
            process.standardInput = input
            try process.run()
            input.fileHandleForWriting.write(Data(body.utf8))
            try input.fileHandleForWriting.close()
            process.waitUntilExit()
            return process.terminationStatus
        }
        XCTAssertEqual(try run(token: "wrong"), 0, "a refused hook still ends 0")
        XCTAssertEqual(try run(token: token), 0)
        wait(for: [heard], timeout: 5)
        XCTAssertEqual(events["pane-h"], .asks(.init(name: "Bash", detail: "make deploy")))
        XCTAssertEqual(events.count, 1, "the wrong token's never arrived")
    }

    func testAPanesPhaseFollowsItsHooks() {
        let t0 = Date(timeIntervalSince1970: 1000)
        let bash = AgentHooks.Tool(name: "Bash", detail: "rm -rf build")
        var state = AgentHookPane.after(nil, .turnStarted, now: t0)
        XCTAssertEqual(state.phase, .working)
        state = AgentHookPane.after(state, .asks(bash), now: t0 + 5)
        XCTAssertEqual(state.phase, .asking)
        // The dialog's notice after it keeps the tool its request named.
        state = AgentHookPane.after(state, .waits(asking: true, message: "Claude needs your permission"), now: t0 + 6)
        XCTAssertEqual(state.tool, bash)
        XCTAssertEqual(state.since, t0 + 5)
        XCTAssertEqual(state.askText(agent: "Claude Code"), "Claude Code asks to run Bash: rm -rf build")
        state = AgentHookPane.after(state, .toolStarting(bash), now: t0 + 9)
        XCTAssertEqual(state.phase, .working, "allowed: it runs")
        state = AgentHookPane.after(state, .turnEnded("Done."), now: t0 + 20)
        XCTAssertEqual(state.phase, .idle)
        XCTAssertEqual(state.message, "Done.")
    }

    func testTheHooksMarkComesAndGoes() {
        var activity = TabActivity()
        XCTAssertTrue(activity.hookAsked("Claude Code asks to run Bash: make deploy", visible: false))
        XCTAssertEqual(activity.mark, .waiting)
        XCTAssertTrue(activity.fromHook)
        XCTAssertTrue(activity.hookAnswered())
        XCTAssertEqual(activity.mark, .none)

        // Over the terminal's own notification: better words, told once.
        var notified = TabActivity()
        notified.handle(.notification(title: "Claude Code", body: "Claude needs your permission"), visible: false)
        XCTAssertFalse(notified.hookAsked("Claude Code asks to run Bash: ls", visible: false))
        XCTAssertEqual(notified.note, "Claude Code asks to run Bash: ls")

        // A tab in front of you isn't marked.
        var seen = TabActivity()
        XCTAssertFalse(seen.hookAsked("x", visible: true))
        XCTAssertEqual(seen.mark, .none)

        // A Terraform ask's mark is never the hook's to take.
        var terraform = TabActivity()
        terraform.terraformAsked("terraform apply", visible: false)
        XCTAssertFalse(terraform.hookAsked("Claude Code asks to run Bash: terraform apply", visible: false))
        XCTAssertFalse(terraform.hookAnswered())
        XCTAssertEqual(terraform.note, "terraform apply")
    }

    func testTheInboxCardSaysTheToolAsData() throws {
        let tab = Tab(terminal: TerminalView(), agent: .claude)
        tab.activity.hookAsked("Claude Code asks to run Bash: make deploy", visible: false)
        let hook = AgentHookPane(phase: .asking, tool: .init(name: "Bash", detail: "make deploy"), since: Date())
        let inbox = InboxModel()
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in nil }, hook: { _ in hook })
        let entry = try XCTUnwrap(inbox.entries.first)
        XCTAssertEqual(entry.hookTool?.text, "Bash: make deploy")
        XCTAssertTrue(InboxModel.goesOnItsOwn(tab.activity))

        let working = AgentHookPane(phase: .working, tool: .init(name: "Bash", detail: "make deploy"), since: Date())
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in nil }, hook: { _ in working })
        XCTAssertNil(inbox.entries.first?.hookTool, "only while it asks")
    }
}
