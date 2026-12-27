import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermSimulator

/// The bridge's answers for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): every tool an agent is offered, as `tools/list`
/// hands it out, which of them and which instructions each setting gives, who
/// a request may reach, what the protocol answers, and the words of a
/// question. Nothing listens and no feature is reached.
@MainActor
final class BridgeAnswerTests: XCTestCase {
    /// Every switch `AgentToolsSummary` reads, off.
    private static let switches = AgentToolsSummary.keys.subtracting(["kubernetes.agentWrites"]).sorted()

    private var before: [String: SettingValue] = [:]

    /// The run's own settings: some lists are read from the shared ones.
    private var settings: Settings { .shared }

    override func setUp() async throws {
        _ = BrowserMCP.features
        for key in Self.switches + ["notes.agentDrawings", "kubernetes.agentWrites"] { before[key] = settings.value(key) }
        give([])
    }

    override func tearDown() async throws {
        for (key, value) in before { settings.set(key, value) }
    }

    /// Those switches on and every other one off.
    private func give(_ on: Set<String>) {
        for key in Self.switches + ["notes.agentDrawings"] { settings.set(key, .bool(on.contains(key))) }
        settings.set("kubernetes.agentWrites", .list(on.contains("kubernetes.agentWrites") ? ["dev"] : []))
    }

    // MARK: The tools

    /// Every tool any switch or the simulator's state can offer, whole.
    func testEveryTool() {
        give(Set(Self.switches + ["notes.agentDrawings", "kubernetes.agentWrites"]))
        var seen: Set<String> = []
        let tools = (BrowserMCP.offered(in: settings) + SimulatorMCP.inputTools + KubeMCP.writeTools).filter { seen.insert($0["name"] as? String ?? "").inserted }
        XCTAssertGreaterThan(tools.count, 90, "every group's: \(tools.count)")
        SharedAnswers.check(
            "bridge", "tools",
            tools.map { SharedAnswers.Case(["tool": $0["name"] ?? ""], MCPToolAnnotations.annotated($0)) })
    }

    /// What each switch gives by itself, what all of them do, and none: the
    /// names in their order, and the server's instructions.
    func testWhatEachSwitchGives() {
        var sets: [[String]] = [[], Self.switches]
        sets += Self.switches.map { [$0] }
        sets += [["notes.agentAccess", "notes.agentDrawings"], ["browser.agentControl", "docker.agentAccess", "docker.agentWrites"]]
        sets += Self.switches.filter { $0.hasSuffix(".agentWrites") }.map { [$0.replacingOccurrences(of: ".agentWrites", with: ".agentAccess"), $0] }
        SharedAnswers.check(
            "bridge", "offered",
            sets.map { on in
                give(Set(on))
                return SharedAnswers.Case(
                    ["on": on],
                    [
                        "tools": BrowserMCP.offered(in: settings).map { $0["name"] as? String ?? "" }, "instructions": BrowserMCP.instructions(in: settings),
                        "serves": BrowserBridge.wanted(in: settings),
                    ] as [String: Any])
            })
    }

    /// Another group's name for an argument, read as the tool's own.
    func testArgumentAliases() {
        let cases: [([String: Any], [String])] = [
            ([:], []),
            (["grep": "error"], ["contains"]),
            (["filter": "error"], ["contains", "limit"]),
            (["grep": "a", "filter": "b"], ["contains"]),
            (["contains": "own", "grep": "other"], ["contains"]),
            (["grep": "a"], ["grep", "filter"]),
            (["grep": "a"], ["name"]),
            (["tail": 20], ["limit"]),
            (["limit": 5, "tail": 20], ["limit"]),
            (["limit": 5], ["tail"]),
            (["max_bytes": 100], ["max_chars"]),
            (["max_chars": 1, "max_bytes": 2], ["max_body_chars"]),
            (["statement": "select 1"], ["sql", "connection"]),
            (["statement": NSNull()], ["sql"]),
            (["name": "x", "Grep": "y"], ["contains", "name"]),
        ]
        SharedAnswers.check(
            "bridge", "aliases",
            cases.map { SharedAnswers.Case(["arguments": $0.0, "properties": $0.1], MCPArgumentAliases.normalized($0.0, properties: Set($0.1))) })
    }

    // MARK: Who a request may reach

    /// A request's path and key, on a server with two panes: whose tools it
    /// reaches, whose hook it is, or the status it is refused with. `own` and
    /// `other` stand for the panes' keys.
    func testWhoARequestMayReach() {
        let tokens = PaneTokens()
        let own = tokens.token(for: "pane-a"), other = tokens.token(for: "pane-b")
        let headers: [String] = [
            "", "Bearer own", "Bearer other", "bearer own", "Bearer  own", "Bearer own ", "Bearer", "Bearer ", "Basic own", "own", "Bearer ownown", "Bearer 0",
        ]
        let paths = [
            "/mcp/pane-a", "/hook/pane-a", "/mcp/pane-b", "/mcp/pane-c", "/mcp/", "/mcp", "/", "", "/mcp/pane-a/", "//mcp//pane-a", "/mcp/pane-a/x", "/mcp/pane-a?x=1", "/mcp?/pane-a",
            "/MCP/pane-a", "/mcp/pane%2Da", "/tools/pane-a", "mcp/pane-a",
        ]
        let asked = paths.map { ($0, "Bearer own") } + headers.map { ("/mcp/pane-a", $0) } + [("/hook/pane-a", ""), ("/hook/pane-a", "Bearer other"), ("/nowhere", "")]
        var seen: Set<String> = []
        SharedAnswers.check(
            "bridge", "route",
            asked.filter { seen.insert("\($0.0) \($0.1)").inserted }.map { path, header in
                let sent = header.replacingOccurrences(of: "own", with: own).replacingOccurrences(of: "other", with: other)
                let request = HTTPRequest(method: "POST", path: path, headers: header.isEmpty ? [:] : ["authorization": sent], body: Data())
                let answer: [String: Any] =
                    switch BridgeServer.route(request, tokens: tokens) {
                    case .pane(let pane): ["tools": pane]
                    case .hook(let pane): ["hook": pane]
                    case .refused(let status): ["refused": status]
                    }
                return SharedAnswers.Case(["path": path, "authorization": header], answer)
            })
    }

    /// A pane's address, its hook's, and the file Claude Code is started with.
    func testAPanesAddresses() {
        SharedAnswers.check(
            "bridge", "addresses",
            [
                SharedAnswers.Case(["ask": "tools", "port": 4711, "pane": "pane-a"], BrowserBridge.url(port: 4711, tag: "pane-a")),
                SharedAnswers.Case(["ask": "hook", "port": 4711, "pane": "pane-a"], BrowserBridge.hookURL(port: 4711, tag: "pane-a")),
                SharedAnswers.Case(["ask": "file", "port": 4711, "pane": "pane-a"], BrowserBridge.config(port: 4711, tag: "pane-a")),
                SharedAnswers.Case(["ask": "variables"], [BrowserBridge.configVariable, BrowserBridge.tokenVariable, BrowserBridge.urlVariable, AgentHooks.urlVariable]),
            ])
    }

    // MARK: The protocol

    /// A tool of the test's own, that answers as its arguments ask.
    private static func install() {
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { $0.hasPrefix("echo_") }, enabled: { _ in true }, unavailable: "Echo is off.",
                tools: {
                    [
                        [
                            "name": "echo_say", "description": "Says it.",
                            "inputSchema": ["type": "object", "properties": ["text": ["type": "string"], "contains": ["type": "string"]], "required": ["text"]] as [String: Any],
                            "annotations": MCPToolAnnotations.Hints.reads.annotations,
                        ]
                    ]
                }, instructions: { _ in "" },
                call: { name, arguments, _ in
                    guard name == "echo_say" else { throw BrowserMCP.ToolError(message: "Unknown tool: \(name)") }
                    guard let text = arguments["text"] as? String else { throw BrowserMCP.ToolError(message: "echo_say needs “text”.") }
                    if text == "refuse" { throw BrowserMCP.ToolError.result(message: "The user declined.") }
                    return BrowserMCP.textResult(text + (arguments["contains"] as? String ?? ""))
                }))
    }

    /// Each message as JSON text, and the whole answer; null for none.
    func testWhatTheProtocolAnswers() async throws {
        let saved = BrowserMCP.featuresStorage
        Self.install()
        defer { BrowserMCP.featuresStorage = saved }
        let messages = [
            #"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            #"{"jsonrpc":"2.0","id":"a","method":"ping","params":{"_meta":{}}}"#,
            #"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            #"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            #"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#,
            #"{"jsonrpc":"2.0","id":3}"#,
            #"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#,
            #"{"jsonrpc":"2.0","id":5,"method":"tools/call"}"#,
            #"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"arguments":{}}}"#,
            #"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"no_such_tool","arguments":{}}}"#,
            #"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"echo_say","arguments":{"text":"hello"}}}"#,
            #"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"echo_say","arguments":{"text":"a","grep":"b"}}}"#,
            #"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"echo_say","arguments":{}}}"#,
            #"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"echo_say","arguments":{"text":"refuse"}}}"#,
            #"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"echo_say","arguments":{"text":"password=made-up-pw at https://u:made-up-pw@h.example/x"}}}"#,
            #"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"docker_logs","arguments":{}}}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for text in messages {
            let message = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
            let answer = await BrowserMCP.handle(message, browser: { nil }, settings: settings)
            cases.append(SharedAnswers.Case(["message": text], answer ?? NSNull()))
        }
        SharedAnswers.check("bridge", "protocol", cases)
    }

    /// What `initialize` says of the server, whatever version is asked for;
    /// Overterm's own version left out.
    func testWhatTheServerSaysItIs() async throws {
        var cases: [SharedAnswers.Case] = []
        for asked in ["2025-06-18", "2025-11-25"] {
            let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": asked]], browser: { nil }, settings: settings)
            var result = try XCTUnwrap(answer?["result"] as? [String: Any])
            var info = try XCTUnwrap(result["serverInfo"] as? [String: Any])
            info["version"] = nil
            result["serverInfo"] = info
            cases.append(SharedAnswers.Case(["protocolVersion": asked], result))
        }
        SharedAnswers.check("bridge", "initialize", cases)
        SharedAnswers.check(
            "bridge", "event", [SharedAnswers.Case(["message": BridgeServer.listChanged], String(decoding: BridgeServer.event(BridgeServer.listChanged), as: UTF8.self))])
    }

    // MARK: Asking

    /// Who asks, as every question says it.
    func testWhoAsks() {
        let cases: [(String?, String?, String?, Bool)] = [
            ("api", nil, "Claude", false), ("api", "api", "Claude", false), ("api", "web", "Codex", false), ("api", "web", nil, false), ("api", nil, "Claude", true),
            (nil, nil, nil, false), (nil, "web", "Claude", true), ("", "", "Claude", false), ("a\nb\tc", "d\r\ne", "Claude", false),
            ("safe\u{202E}evil\u{200B}", "x        y", "Claude", false), ("“quoted”", "two  spaces", "Gemini CLI", false),
        ]
        SharedAnswers.check(
            "bridge", "asker",
            cases.map { tab, checkout, agent, command in
                SharedAnswers.Case(
                    ["tab": tab ?? NSNull(), "checkout": checkout ?? NSNull(), "agent": agent ?? NSNull(), "command": command] as [String: Any],
                    MCPAsker.line(tab: tab, checkout: checkout, agent: agent, viaCLI: command))
            })
    }

    /// The question of a tool that asks before each call, but for what it does.
    func testAnActingToolsQuestion() {
        let places: [String?] = [nil, "http://localhost:3000/"]
        var cases: [SharedAnswers.Case] = []
        for tool in AgentToolGate.tools {
            for place in places where place == nil || tool == "browser_click" {
                let question = AgentToolGate.question(tool: tool, arguments: [:], place: place, detail: "what it does")
                cases.append(
                    SharedAnswers.Case(
                        ["tool": tool, "doing": AgentToolGate.doing(tool), "place": place ?? NSNull(), "what": "what it does"] as [String: Any],
                        ["title": question.title, "detail": question.detail, "button": question.button, "cancel": question.cancel, "choices": question.choices] as [String: Any]))
            }
        }
        SharedAnswers.check("bridge", "acting-question", cases)
    }

    /// What an agent reads when it gets no yes.
    func testNoYes() {
        SharedAnswers.check(
            "bridge", "no-yes",
            [
                SharedAnswers.Case(["ended": "unanswered"], MCPApprovals.timedOutMessage),
                SharedAnswers.Case(["ended": "closed"], MCPApprovals.closedMessage),
                SharedAnswers.Case(["ended": "denied", "tool": "browser_click"], AgentToolGate.declined("browser_click")),
            ])
    }
}
