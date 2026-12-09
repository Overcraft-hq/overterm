import XCTest

@testable import Overterm
@testable import OvertermCLIKit
@testable import OvertermCore

/// The `overterm` command (MCP-U5): its words read, the pane's bridge
/// found only in the pane's environment and only on this Mac, its answers
/// printed with the token never in them, and — against the real bridge on
/// a port of its own — `tools`, a read-only call and a refused one, each
/// with its exit status, the call named in the log as the command's.
final class OvertermCLIArgumentTests: XCTestCase {
    func testTheCommandsAreRead() throws {
        XCTAssertEqual(try CLIArguments.parse([]), .usage)
        XCTAssertEqual(try CLIArguments.parse(["--help"]), .usage)
        XCTAssertEqual(try CLIArguments.parse(["help"]), .usage)
        XCTAssertEqual(try CLIArguments.parse(["help", "call"]), .usage, "a command's name is the usage, not a tool")
        XCTAssertEqual(try CLIArguments.parse(["help", "notes_search"]), .toolHelp("notes_search"))
        XCTAssertEqual(try CLIArguments.parse(["call", "notes_search", "--help"]), .toolHelp("notes_search"))
        XCTAssertEqual(try CLIArguments.parse(["tools"]), .tools(json: false))
        XCTAssertEqual(try CLIArguments.parse(["tools", "--json"]), .tools(json: true))
        XCTAssertThrowsError(try CLIArguments.parse(["tools", "x"]))
        XCTAssertThrowsError(try CLIArguments.parse(["frobnicate"]))
        XCTAssertThrowsError(try CLIArguments.parse(["call"]))
    }

    func testCallsArgumentsAndTheTwoJSONs() throws {
        XCTAssertEqual(
            try CLIArguments.parse(["call", "notes_search", "query=a b", "limit=3"]),
            .call(CLICall(tool: "notes_search", pairs: [CLIPair(key: "query", value: "a b"), CLIPair(key: "limit", value: "3")])))
        // --json before an object is the arguments; alone, the output.
        XCTAssertEqual(try CLIArguments.parse(["call", "t", "--json", #"{"a":1}"#]), .call(CLICall(tool: "t", object: #"{"a":1}"#)))
        XCTAssertEqual(try CLIArguments.parse(["call", "t", "--json"]), .call(CLICall(tool: "t", json: true)))
        XCTAssertEqual(try CLIArguments.parse(["call", "t", "--json", "a=1"]), .call(CLICall(tool: "t", pairs: [CLIPair(key: "a", value: "1")], json: true)))
        XCTAssertEqual(
            try CLIArguments.parse(["call", "t", "--json", #"{"a":1}"#, "--json"]), .call(CLICall(tool: "t", object: #"{"a":1}"#, json: true)))
        XCTAssertEqual(try CLIArguments.parse(["call", "t", "--json", "-"]), .call(CLICall(tool: "t", objectFromStandardInput: true)))
        XCTAssertEqual(try CLIArguments.parse(["call", "t", "x:=[1,2]"]), .call(CLICall(tool: "t", pairs: [CLIPair(key: "x", value: "[1,2]", raw: true)])))
        XCTAssertEqual(try CLIArguments.parse(["call", "t", "--", "-n=1"]), .call(CLICall(tool: "t", pairs: [CLIPair(key: "-n", value: "1")])))
        XCTAssertThrowsError(try CLIArguments.parse(["call", "t", "nokey"]))
        XCTAssertThrowsError(try CLIArguments.parse(["call", "t", "=v"]))
        XCTAssertThrowsError(try CLIArguments.parse(["call", "t", "--force"]))
        XCTAssertThrowsError(try CLIArguments.parse(["call", "t", "--json", "{}", "--json", "{}"]))
    }

    func testTheShortcuts() throws {
        XCTAssertEqual(try CLIArguments.parse(["note", "search", "deploy", "plan"]), .call(CLICall(tool: "notes_search", pairs: [CLIPair(key: "query", value: "deploy plan")])))
        XCTAssertEqual(try CLIArguments.parse(["notes", "read", "Plan"]), .call(CLICall(tool: "notes_read", pairs: [CLIPair(key: "note", value: "Plan")])))
        XCTAssertEqual(
            try CLIArguments.parse(["browser", "open", "localhost:3000", "--json"]),
            .call(CLICall(tool: "browser_navigate", pairs: [CLIPair(key: "url", value: "localhost:3000")], json: true)))
        XCTAssertEqual(try CLIArguments.parse(["browser", "snapshot"]), .call(CLICall(tool: "browser_snapshot")))
        XCTAssertThrowsError(try CLIArguments.parse(["browser", "open"]))
        XCTAssertThrowsError(try CLIArguments.parse(["browser", "open", "a", "b"]))
        XCTAssertThrowsError(try CLIArguments.parse(["note", "delete", "x"]))
    }

    func testPairsAreTypedByTheSchema() throws {
        let properties: [String: Any] = [
            "limit": ["type": "integer"], "ratio": ["type": "number"], "submit": ["type": "boolean"],
            "names": ["type": "array", "items": ["type": "string"]], "query": ["type": "string"],
        ]
        let arguments = try CLIArguments.arguments(
            object: #"{"query":"old","keep":true}"#,
            pairs: [
                CLIPair(key: "query", value: "new"), CLIPair(key: "limit", value: "5"), CLIPair(key: "ratio", value: "0.5"),
                CLIPair(key: "submit", value: "yes"), CLIPair(key: "names", value: "a, b"), CLIPair(key: "other", value: "7"),
                CLIPair(key: "raw", value: #"{"x":[1]}"#, raw: true),
            ], properties: properties)
        XCTAssertEqual(arguments["query"] as? String, "new", "a pair over the object")
        XCTAssertEqual(arguments["keep"] as? Bool, true)
        XCTAssertEqual(arguments["limit"] as? Int, 5)
        XCTAssertEqual(arguments["ratio"] as? Double, 0.5)
        XCTAssertEqual(arguments["submit"] as? Bool, true)
        XCTAssertEqual(arguments["names"] as? [String], ["a", "b"])
        XCTAssertEqual(arguments["other"] as? String, "7", "a key the schema doesn't name stays text")
        XCTAssertEqual(((arguments["raw"] as? [String: Any])?["x"] as? [Int]), [1])
        XCTAssertThrowsError(try CLIArguments.arguments(object: nil, pairs: [CLIPair(key: "limit", value: "many")], properties: properties))
        XCTAssertThrowsError(try CLIArguments.arguments(object: "[1]", pairs: [], properties: nil))
    }

    func testTheBridgeComesOnlyFromThePanesEnvironmentAndOnlyThisMac() {
        guard case .failure(let none) = CLIBridge.from(environment: [:]) else { return XCTFail("no pane, no bridge") }
        XCTAssertEqual(none.code, 2)
        XCTAssertTrue(none.message.contains("inside an Overterm pane"), none.message)
        guard case .failure(let off) = CLIBridge.from(environment: ["OVERTERM_MCP_TOKEN": "t"]) else { return XCTFail("tools off") }
        XCTAssertEqual(off.code, 2)
        for elsewhere in ["https://127.0.0.1:1/mcp/p", "http://example.com/mcp/p", "http://127.0.0.1:1/hook/p", "http://egress:8765/mcp/p"] {
            guard case .failure(let refused) = CLIBridge.from(environment: ["OVERTERM_MCP_TOKEN": "secret-token", "OVERTERM_MCP_URL": elsewhere]) else {
                return XCTFail("\(elsewhere): the token goes only to this Mac")
            }
            XCTAssertFalse(refused.message.contains("secret-token"))
        }
        guard case .success(let bridge) = CLIBridge.from(environment: ["OVERTERM_MCP_TOKEN": "t", "OVERTERM_MCP_URL": "http://127.0.0.1:4242/mcp/p1"]) else {
            return XCTFail("a pane's bridge")
        }
        XCTAssertEqual(bridge.url.absoluteString, "http://127.0.0.1:4242/mcp/p1")
    }

    func testOutsideAPaneItSaysSoAndExitsTwo() async {
        let outcome = await OvertermCLI.run(["tools"], environment: ["PATH": "/usr/bin"])
        XCTAssertEqual(outcome.code, 2)
        XCTAssertTrue(outcome.err.contains("run this inside an Overterm pane"), outcome.err)
        let usage = await OvertermCLI.run(["--help"], environment: [:])
        XCTAssertEqual(usage.code, 0, "the usage needs no pane")
        XCTAssertTrue(usage.out.contains("overterm call <tool>"))
        let wrong = await OvertermCLI.run(["call", "t", "nokey"], environment: [:])
        XCTAssertEqual(wrong.code, 2)
    }

    /// A transport that echoes the token back in every way it could leak.
    private struct Echo: CLITransport {
        let status: Int
        func post(_ body: Data, to bridge: CLIBridge) async throws -> (status: Int, body: Data) {
            let answer: [String: Any] = [
                "jsonrpc": "2.0", "id": 1,
                "result": ["content": [["type": "text", "text": "token=\(bridge.token)"]], "isError": true],
            ]
            return (status, try JSONSerialization.data(withJSONObject: answer))
        }
    }

    private struct Unreachable: CLITransport {
        func post(_ body: Data, to bridge: CLIBridge) async throws -> (status: Int, body: Data) { throw URLError(.cannotConnectToHost) }
    }

    func testTheTokenIsNeverPrinted() async {
        let token = "0123456789abcdef0123456789abcdef"
        let environment = ["OVERTERM_MCP_TOKEN": token, "OVERTERM_MCP_URL": "http://127.0.0.1:9/mcp/pane"]
        for (words, transport) in [
            (["call", "t"], Echo(status: 200) as CLITransport), (["call", "t", "--json"], Echo(status: 200)), (["tools"], Echo(status: 401)),
            (["tools", "--json"], Unreachable()), (["help", "t"], Echo(status: 500)),
        ] {
            let outcome = await OvertermCLI.run(words, environment: environment, transport: transport)
            XCTAssertFalse(outcome.out.contains(token) || outcome.err.contains(token), "\(words): \(outcome)")
            XCTAssertNotEqual(outcome.code, 0, "\(words)")
        }
        let unreachable = await OvertermCLI.run(["tools"], environment: environment, transport: Unreachable())
        XCTAssertEqual(unreachable.code, 3)
    }

    func testAnswersAsText() {
        let tools: [[String: Any]] = [
            ["name": "notes_search", "description": "Search notes. More words.", "annotations": ["readOnlyHint": true, "destructiveHint": false, "openWorldHint": false]],
            ["name": "proc_stop", "description": "Stop a process.", "annotations": ["readOnlyHint": false, "destructiveHint": true, "openWorldHint": false]],
            ["name": "set_status", "description": "Say a status.", "annotations": ["readOnlyHint": false, "destructiveHint": false, "openWorldHint": false]],
        ]
        let text = CLIText.tools(tools)
        XCTAssertTrue(text.contains("notes_search  [read-only]"), text)
        XCTAssertTrue(text.contains("[destructive]"), text)
        XCTAssertTrue(text.contains("[writes]"), text)
        XCTAssertTrue(text.contains("Search notes."), text)
        XCTAssertFalse(text.contains("More words"), "the first sentence only")
        let help = CLIText.help([
            "name": "notes_search", "description": "Search notes.",
            "inputSchema": ["type": "object", "properties": ["query": ["type": "string", "description": "Words."], "limit": ["type": "integer"]], "required": ["query"]],
        ])
        XCTAssertTrue(help.contains("query (string, required) — Words."), help)
        XCTAssertTrue(help.contains("limit (integer)"), help)
        XCTAssertTrue(help.contains("overterm call notes_search query=…"), help)
        let image = CLIText.result(["content": [["type": "image", "data": Data([1, 2, 3]).base64EncodedString(), "mimeType": "image/png"], ["type": "text", "text": "ok"]]])
        XCTAssertEqual(image.text, "[an image, image/png, 3 bytes: --json gives its data]\nok")
        XCTAssertFalse(image.isError)
    }
}

/// Against the bridge's real HTTP on its own port: what an agent's MCP
/// client reaches, reached by the command.
@MainActor
final class OvertermCLIBridgeTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-cli-\(UUID().uuidString)")
    private var server: BridgeServer!
    private var tokens: PaneTokens!
    private var port: UInt16 = 0
    private var asked: [String] = []
    private let pane = "pane-cli-\(UUID().uuidString.prefix(8))"

    override func setUp() async throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        settings.set("browser.agentControl", .bool(true))
        settings.set("activity.agentAccess", .bool(false))
        tokens = PaneTokens()
        _ = tokens.token(for: pane)
        let browser = CLIBrowser()
        server = BridgeServer(tokens: tokens) { [weak self] tag, message in
            // Who the call said it was, as the asks read it.
            if (message["method"] as? String) == "tools/call" { self?.asked.append(BrowserMCP.isFromCLI(message) ? "cli" : "mcp") }
            return await BrowserMCP.handle(message, browser: { browser }, pane: tag, settings: settings)
        }
        let ready = expectation(description: "listening")
        nonisolated(unsafe) var found: UInt16 = 0
        server.start { listening in
            found = listening
            ready.fulfill()
        }
        await fulfillment(of: [ready], timeout: 5)
        port = found
    }

    override func tearDown() async throws {
        server?.stop()
        MCPCallLog.shared.forget(pane: pane)
        try? FileManager.default.removeItem(at: dir)
    }

    private var environment: [String: String] {
        ["OVERTERM_MCP_URL": BrowserBridge.url(port: port, tag: pane), "OVERTERM_MCP_TOKEN": tokens.token(for: pane)]
    }

    private func run(_ words: [String], environment: [String: String]? = nil) async -> OvertermCLI.Outcome {
        await OvertermCLI.run(words, environment: environment ?? self.environment)
    }

    func testToolsListsThePanesToolsWithTheirHints() async {
        let outcome = await run(["tools"])
        XCTAssertEqual(outcome.code, 0, outcome.err)
        XCTAssertTrue(outcome.out.contains("browser_tabs"), outcome.out)
        XCTAssertTrue(outcome.out.contains("[read-only"), outcome.out)
        XCTAssertFalse(outcome.out.contains("port_list"), "activity's tools are off in this pane's settings")
        let json = await run(["tools", "--json"])
        let tools = (try? JSONSerialization.jsonObject(with: Data(json.out.utf8))) as? [[String: Any]]
        XCTAssertNotNil(tools?.first { $0["name"] as? String == "browser_snapshot" }?["annotations"])
        let help = await run(["help", "browser_navigate"])
        XCTAssertTrue(help.out.contains("url (string, required)"), help.out)
        XCTAssertFalse(outcome.out.contains(tokens.token(for: pane)) || help.out.contains(tokens.token(for: pane)))
    }

    func testAReadOnlyCallPrintsItsTextAndIsLoggedAsTheCommands() async {
        let outcome = await run(["call", "browser_tabs"])
        XCTAssertEqual(outcome.code, 0, outcome.err)
        XCTAssertEqual(outcome.out, "[0] Home — http://localhost:3000/ *\n")
        XCTAssertEqual(asked, ["cli"], "the call says it is the command's")
        let logged = MCPCallLog.shared.calls(of: [pane])
        XCTAssertEqual(logged.first?.tool, "browser_tabs")
        XCTAssertEqual(logged.first?.viaCLI, true, "the tab's log names the command")
        let raw = await run(["call", "browser_tabs", "--json"])
        let result = (try? JSONSerialization.jsonObject(with: Data(raw.out.utf8))) as? [String: Any]
        XCTAssertNotNil(result?["content"], raw.out)
    }

    func testARefusedCallExitsOneWithTheToolsOwnSentence() async {
        // Activity's tools are off in this pane's settings: the provider's own refusal.
        let refused = await run(["call", "port_list"])
        XCTAssertEqual(refused.code, 1)
        XCTAssertTrue(refused.out.isEmpty)
        XCTAssertFalse(refused.err.isEmpty)
        XCTAssertTrue(refused.err.lowercased().contains("activity") || refused.err.lowercased().contains("off"), refused.err)
        let unknown = await run(["call", "no_such_tool", "--json", "{}"])
        XCTAssertEqual(unknown.code, 2, "a wrong call: the bridge's -32602")
        XCTAssertTrue(unknown.err.contains("Unknown tool"), unknown.err)
        let typed = await run(["call", "no_such_tool", "a=1"])
        XCTAssertEqual(typed.code, 2)
        XCTAssertTrue(typed.err.contains("overterm tools"), typed.err)
    }

    func testAnotherPanesTokenIsRefused() async {
        let other = tokens.token(for: "pane-other")
        let crossed = await run(["tools"], environment: ["OVERTERM_MCP_URL": BrowserBridge.url(port: port, tag: pane), "OVERTERM_MCP_TOKEN": other])
        XCTAssertEqual(crossed.code, 3)
        XCTAssertFalse(crossed.err.contains(other))
    }

    /// The built binary, as a pane runs it: the environment its only source.
    func testTheBuiltCommand() async throws {
        let binary = Bundle(for: Self.self).bundleURL.deletingLastPathComponent().appendingPathComponent("OvertermCommand")
        try XCTSkipUnless(FileManager.default.isExecutableFile(atPath: binary.path), "swift build --build-tests builds it")
        let environment = self.environment
        let token = tokens.token(for: pane)
        let (code, out, err) = await Task.detached { () -> (Int32, String, String) in
            let process = Process()
            process.executableURL = binary
            process.arguments = ["call", "browser_tabs"]
            process.environment = environment
            let out = Pipe()
            let err = Pipe()
            process.standardOutput = out
            process.standardError = err
            try? process.run()
            let output = out.fileHandleForReading.readDataToEndOfFile()
            let error = err.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return (process.terminationStatus, String(decoding: output, as: UTF8.self), String(decoding: error, as: UTF8.self))
        }.value
        XCTAssertEqual(code, 0, err)
        XCTAssertEqual(out, "[0] Home — http://localhost:3000/ *\n")
        XCTAssertFalse(out.contains(token) || err.contains(token))
        let outside = Process()
        outside.executableURL = binary
        outside.arguments = ["tools"]
        outside.environment = ["PATH": "/usr/bin:/bin"]
        outside.standardOutput = FileHandle.nullDevice
        outside.standardError = FileHandle.nullDevice
        try outside.run()
        outside.waitUntilExit()
        XCTAssertEqual(outside.terminationStatus, 2, "outside a pane")
    }
}

/// The pane's PATH: the command's folder first, once; nothing without it.
final class OvertermCLIPathTests: XCTestCase {
    func testTheFolderGoesInFrontOnce() {
        XCTAssertEqual(OvertermCLIPath.path(prepending: "/A.app/Contents/Helpers", to: "/usr/bin:/bin"), "/A.app/Contents/Helpers:/usr/bin:/bin")
        XCTAssertEqual(OvertermCLIPath.path(prepending: "/H", to: "/usr/bin:/H:/bin"), "/H:/usr/bin:/bin")
        XCTAssertEqual(OvertermCLIPath.path(prepending: "/H", to: nil), "/H")
        XCTAssertEqual(OvertermCLIPath.adding(to: ["PATH": "/x"], folder: "/H", appPath: "/y")["PATH"], "/H:/x", "the caller's PATH first")
        XCTAssertEqual(OvertermCLIPath.adding(to: [:], folder: "/H", appPath: "/y")["PATH"], "/H:/y")
        XCTAssertEqual(OvertermCLIPath.adding(to: ["A": "1"], folder: nil, appPath: "/y"), ["A": "1"], "no command, nothing added")
    }

    func testOnlyABundleWithTheCommandHasAFolder() {
        let app = URL(fileURLWithPath: "/Applications/Overterm.app")
        XCTAssertEqual(OvertermCLIPath.folder(bundle: app) { $0 == "/Applications/Overterm.app/Contents/Helpers/overterm" }, "/Applications/Overterm.app/Contents/Helpers")
        XCTAssertNil(OvertermCLIPath.folder(bundle: app) { _ in false })
        XCTAssertNil(OvertermCLIPath.folder(bundle: URL(fileURLWithPath: "/tmp/.build/debug")) { _ in true }, "unbundled: no folder")
    }

    func testTheAskNamesTheCommand() async {
        let line = await MCPAsker.line(tab: "acme-api", agent: "Claude", viaCLI: true)
        XCTAssertEqual(line, "Asked through the overterm command by Claude in the tab “acme-api”")
        let plain = await MCPAsker.line(tab: "acme-api", agent: nil, viaCLI: false)
        XCTAssertEqual(plain, "Asked through MCP by an agent in the tab “acme-api”")
        XCTAssertTrue(BrowserMCP.isFromCLI(["params": ["_meta": ["overterm/caller": "cli"]]]))
        XCTAssertFalse(BrowserMCP.isFromCLI(["params": ["arguments": ["overterm/caller": "cli"]]]))
    }
}

@MainActor
private final class CLIBrowser: AgentBrowser {
    var currentURL: URL? { URL(string: "http://localhost:3000/") }
    func navigate(_ url: URL, timeout: TimeInterval) async throws {}
    func snapshot() async throws -> String { "Page: Home" }
    func click(ref: String) async throws {}
    func type(ref: String, text: String, submit: Bool) async throws {}
    func evaluate(_ script: String) async throws -> String { "" }
    func screenshot(masked: Bool) async throws -> PageScreenshot { PageScreenshot(png: Data()) }
    var isProductionPinned: Bool { false }
    func consoleText(onlyErrors: Bool, limit: Int) -> String { "" }
    func goBack() {}
    func reload() {}
    func waitForLoad(timeout: TimeInterval) async throws {}
    func tabsDescription(showing: (URL) -> String) -> String { "[0] Home — \(showing(URL(string: "http://localhost:3000/")!)) *" }
    func url(ofTab index: Int) -> URL? { nil }
    func openTab(_ url: URL?, timeout: TimeInterval) async throws {}
    func selectTab(_ index: Int) throws {}
    func closeTab(_ index: Int) throws {}
    func holdAgentGuard(_ allows: @escaping (URL) -> Bool) {}
    func releaseAgentGuard(after seconds: TimeInterval) {}
    func takeBlockedNavigation() -> BlockedNavigation? { nil }
    func follow(_ blocked: BlockedNavigation, timeout: TimeInterval) async throws {}
}
