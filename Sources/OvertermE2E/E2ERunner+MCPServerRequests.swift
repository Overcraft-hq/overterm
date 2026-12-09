#if E2E
import AppKit

/// API-G14, in the `apiMCP` scenario: what the stdio server asks of the
/// inspector — an elicitation answered through its form, a sampling
/// request answered with a reply written by hand, its log and progress
/// shown, no root offered unless one is added — and an OAuth-protected
/// server signed in to, its authorization server the scenario's own (the
/// browser step a fetch of an endpoint that approves without a page).
extension E2ERunner {
    func mcpServerRequestChecks(_ inspector: MCPInspector) async {
        guard let tool = inspector.tools.first(where: { $0.name == "echo" }) else { return check("the echo tool", false) }
        check("no root is offered unless one is added", inspector.roots.isEmpty)

        // Elicitation: the form, checked, then accepted.
        inspector.pick(tool: tool)
        inspector.toolArguments = #"{"text": "elicit"}"#
        inspector.call()
        check(
            "an elicitation shows in From Server, waiting",
            await eventually(5) { inspector.tab == .server && inspector.waitingCount == 1 && inspector.request?.method == "elicitation/create" },
            "\(inspector.tab) \(inspector.serverRequests.map(\.method))")
        check("…with its params", inspector.request?.params["message"] == "Who is asking?")
        check(
            "its schema is a form, defaults filled in",
            inspector.elicitationForm?.fields.map(\.name) == ["name", "age", "team"] && inspector.elicitationValues["team"] == "dev",
            "\(String(describing: inspector.elicitationForm?.fields.map(\.name))) \(inspector.elicitationValues)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(0.4)
            app.captureWindow(to: (png as NSString).appendingPathComponent("mcp-elicitation.png"))
        }
        let sentBefore = inspector.log.filter { $0.direction == .sent }.count
        inspector.answerElicitation("accept")
        check("Accept checks the form first", inspector.elicitationProblems == ["“Name” is required."], "\(inspector.elicitationProblems)")
        check("…sending nothing", inspector.log.filter { $0.direction == .sent }.count == sentBefore)
        inspector.elicitationValues["name"] = "Ada"
        inspector.elicitationValues["age"] = 36
        inspector.answerElicitation("accept")
        check(
            "the answer reaches the server",
            await eventually(5) { inspector.outcome.map { MCPContent.parts($0.value) == [.text("echo: elicit accept Ada 36")] } == true },
            "\(String(describing: inspector.outcome)) \(inspector.error ?? "")")
        check("…and the request says it was answered", inspector.serverRequests.last?.status == .answered(["action": "accept", "content": ["age": 36, "name": "Ada", "team": "dev"]]))

        // Sampling: a reply written by hand.
        inspector.tab = .tools
        inspector.pick(tool: tool)
        inspector.toolArguments = #"{"text": "sample"}"#
        inspector.call()
        check(
            "a sampling request shows, waiting",
            await eventually(5) { inspector.waitingCount == 1 && inspector.request?.method == "sampling/createMessage" },
            "\(inspector.serverRequests.map(\.method))")
        check("its model starts from the server's hint", inspector.samplingModel == "claude", inspector.samplingModel)
        inspector.samplingModel = "by-hand"
        inspector.samplingText = "Hello from a person"
        inspector.sendSampling()
        check(
            "the hand-written reply reaches the server",
            await eventually(5) {
                inspector.outcome.map { MCPContent.parts($0.value) == [.text("echo: sample Hello from a person by by-hand as assistant")] } == true
            },
            "\(String(describing: inspector.outcome)) \(inspector.error ?? "")")
        check("nothing waits any more", inspector.waitingCount == 0)

        // Its log and progress.
        inspector.tab = .tools
        inspector.pick(tool: tool)
        inspector.toolArguments = #"{"text": "log"}"#
        inspector.call()
        check(
            "a log message and progress show in the timeline",
            await eventually(5) { inspector.serverNotices.map(\.summary) == ["[warning] fake: disk nearly full", "progress 1 of 2 — half way"] },
            "\(inspector.serverNotices.map(\.summary))")
        check("logging offered, its level can be set", inspector.logsOffered)
    }

    /// An HTTP server that answers 401 until signed in with OAuth.
    func mcpOAuthChecks(_ inspector: MCPInspector) async {
        let protected = E2EMCPServer()
        protected.oauth = true
        do { try protected.start() } catch { return check("the protected server starts", false, "\(error)") }
        defer { protected.stop() }
        let config = MCPServerConfig(name: "protected", source: .overterm, transport: .http(url: protected.url, headers: [:]))
        try? inspector.add(config)
        guard let server = inspector.servers.first(where: { $0.id == config.id }) else { return check("the protected server is listed", false) }
        app.inspectMCP(server)
        check(
            "a 401 asks for a sign-in",
            await eventually(5) {
                if case .signIn = inspector.state { return true }
                return false
            }, "\(inspector.state)")
        inspector.signIn(server)
        check(
            "signed in, it connects",
            await eventually(10) { inspector.state == .connected && inspector.tools.map(\.name) == ["add"] },
            "\(inspector.state) \(inspector.log.suffix(4).map(\.text))")
        let seen = protected.seen
        check("registered itself", seen.registrations.count == 1)
        check(
            "PKCE S256 and the resource asked for",
            seen.authorizations.first?["code_challenge_method"] == "S256" && seen.authorizations.first?["resource"] == protected.url)
        check("its sign-in is said in the header", inspector.authSummary[server.id]?.hasPrefix("Signed in with OAuth") == true)
        let token = inspector.oauth.tokens(server: server.id)?.accessToken ?? "missing"
        check("the token is not in the log", !inspector.log.contains { $0.text.contains(token) })
        let file = AppEnvironment.supportDirectory.appendingPathComponent("API/MCPServers.json")
        check("…nor in Overterm's file", !((try? String(contentsOf: file, encoding: .utf8)) ?? "").contains(token))
        inspector.signOut(server)
        check("Sign Out forgets it", inspector.oauth.tokens(server: server.id) == nil)
        try? inspector.remove(server)
    }
}
#endif
