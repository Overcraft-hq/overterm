import XCTest

@testable import OvertermAPI
@testable import OvertermCore
@testable import Overterm

/// WebSocket requests: Bruno's `ws` file read and written back byte for
/// byte, the plan made as an HTTP request's, and a socket opened against a
/// WebSocket server of the test's own on 127.0.0.1 — nothing leaves the Mac.
@MainActor
final class WebSocketTests: XCTestCase {
    /// As Bruno's writer lays a WebSocket request out (jsonToBru).
    static let bruno = """
        meta {
          name: Chat
          type: ws
          seq: 3
        }

        ws {
          url: {{wsBase}}/chat?room=1
          body: ws
          auth: bearer
        }

        params:query {
          room: 1
        }

        headers {
          X-Client: {{client}}
          ~X-Off: no
        }

        auth:bearer {
          token: {{token}}
        }

        body:ws {
          name: hello
          type: json
          selected: true
          content: '''
            {
              "say": "{{greeting}}"
            }
          '''
        }

        body:ws {
          name: plain
          type: text
          content: '''
            ping
          '''
        }

        settings {
          encodeUrl: true
          timeout: 0
          keepAliveInterval: 0
        }

        """

    // MARK: The file

    func testBrunosWebSocketFileReadAndWrittenBackIsTheSameBytes() {
        let file = BruFile(parsing: Self.bruno)
        XCTAssertEqual(file.text, Self.bruno)
        XCTAssertTrue(file.isWebSocket)
        XCTAssertTrue(file.isRequest)
        XCTAssertFalse(file.isGRPC)
        XCTAssertEqual(file.url, "{{wsBase}}/chat?room=1")
        XCTAssertEqual(file.authMode, .bearer)
        XCTAssertEqual(file.bodyMode, .none, "body: ws is no HTTP body")
        XCTAssertEqual(file.headers.map(\.key), ["X-Client", "X-Off"])
        XCTAssertEqual(file.webSocketMessages.map(\.name), ["hello", "plain"])
        XCTAssertEqual(file.webSocketMessages.map(\.type), ["json", "text"])
        XCTAssertEqual(file.webSocketMessages.map(\.selected), [true, false])
        XCTAssertEqual(file.webSocketMessages[0].content, "{\n  \"say\": \"{{greeting}}\"\n}")
        XCTAssertEqual(file.webSocketMessages[1].content, "ping")
        XCTAssertNil(file.keepAliveInterval)
    }

    func testAMessageEditedRewritesItsBlockAloneAsBrunoWritesIt() {
        var file = BruFile(parsing: Self.bruno)
        var messages = file.webSocketMessages
        messages[1].content = "pong"
        messages[1].selected = true
        messages[0].selected = false
        file.webSocketMessages = messages
        let expected = Self.bruno
            .replacingOccurrences(of: "  type: json\n  selected: true\n", with: "  type: json\n")
            .replacingOccurrences(of: "  type: text\n  content: '''\n    ping\n", with: "  type: text\n  selected: true\n  content: '''\n    pong\n")
        XCTAssertEqual(file.text, expected)
        // Its URL and auth live in the ws block.
        file.url = "ws://example.test/x"
        file.authMode = .none
        XCTAssertTrue(file.text.contains("ws {\n  url: ws://example.test/x\n  body: ws\n  auth: none\n}\n"), file.text)
        XCTAssertFalse(file.has("get"), "no method block is made for it")
    }

    func testANewWebSocketRequestIsBrunos() {
        let file = BruFile.newWebSocketRequest(name: "Echo", url: "ws://localhost:1", seq: 2)
        XCTAssertEqual(
            file.text,
            """
            meta {
              name: Echo
              type: ws
              seq: 2
            }

            ws {
              url: ws://localhost:1
              body: ws
              auth: inherit
            }

            body:ws {
              name: message 1
              type: json
              selected: true
              content: '''
                {}
              '''
            }

            settings {
              encodeUrl: true
              timeout: 0
            }

            """)
        XCTAssertEqual(BruFile(parsing: file.text).text, file.text)
        XCTAssertEqual(BruFile.RequestKind(rawValue: "ws"), .websocket)
    }

    // MARK: The plan

    func testThePlanFillsTheURLHeadersAuthAndMessagesAsAnHTTPRequests() throws {
        var context = APIRequestPlan.Context()
        context.collectionFile = BruFile(parsing: "headers {\n  X-Collection: yes\n}\n")
        context.variables.environment = ["wsBase": "http://127.0.0.1:9", "client": "overterm", "token": "s3cret-token", "greeting": "hi"]
        let plan = try WebSocketPlan.make(BruFile(parsing: Self.bruno), context: context)
        XCTAssertEqual(plan.url.absoluteString, "ws://127.0.0.1:9/chat?room=1", "http upgraded to ws")
        XCTAssertEqual(plan.header("Authorization"), "Bearer s3cret-token")
        XCTAssertEqual(plan.header("X-Client"), "overterm")
        XCTAssertEqual(plan.header("X-Collection"), "yes")
        XCTAssertNil(plan.header("X-Off"), "a switched-off header isn't sent")
        XCTAssertEqual(plan.messages[0].content, "{\n  \"say\": \"hi\"\n}")

        var secure = BruFile(parsing: Self.bruno)
        secure.url = "wss://example.test/s"
        XCTAssertEqual(try WebSocketPlan.make(secure, context: context).url.scheme, "wss")
        secure.url = "https://example.test/s"
        XCTAssertEqual(try WebSocketPlan.make(secure, context: context).url.scheme, "wss")
        secure.url = "ftp://example.test/s"
        XCTAssertThrowsError(try WebSocketPlan.make(secure, context: context))
        secure.url = ""
        XCTAssertThrowsError(try WebSocketPlan.make(secure, context: context))
    }

    func testTheTranscriptShowsJSONIndented() {
        let entry = APIWebSocketEntry(id: 0, kind: .received, text: #"{"a":1}"#, at: 0)
        XCTAssertEqual(entry.shown, "{\n  \"a\": 1\n}")
        XCTAssertEqual(APIWebSocketEntry(id: 0, kind: .received, text: "{not json", at: 0).shown, "{not json")
        XCTAssertEqual(APIWebSocketEntry(id: 0, kind: .received, text: "", bytes: 2048, at: 0).shown, "Binary, \(APIResponse.formatSize(2048))")
    }

    // MARK: A socket, against the test's own server

    private var dir: URL!
    private var server: FakeWebSocketServer!
    private var workspace: APIWorkspace!
    private var request: URL!

    private func open(_ text: String? = nil, environment: String = "Local") throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-ws-\(UUID().uuidString)", isDirectory: true)
        server = FakeWebSocketServer()
        try server.start()
        func write(_ path: String, _ text: String) throws {
            let url = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        try write("api/bruno.json", #"{"version":"1","name":"Chat","type":"collection"}"#)
        try write(
            "api/environments/\(environment).bru",
            "vars {\n  wsBase: \(server.url)\n  client: overterm\n  greeting: hi\n}\nvars:secret [\n  token\n]\n")
        try write("api/Chat.bru", text ?? Self.bruno)
        request = dir.appendingPathComponent("api/Chat.bru")
        let secrets = MemorySecretStore()
        workspace = APIWorkspace(secrets: secrets, scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.marks = APIEnvironmentMarks(url: dir.appendingPathComponent("support/api-environments.json"))
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.environmentName = environment
        let collection = try XCTUnwrap(workspace.collection)
        secrets.set("s3cret-token", collection: collection.root, environment: environment, name: "token")
    }

    override func tearDown() async throws {
        if let request { workspace?.closeWebSocket(request) }
        server?.stop()
        if let dir { try? FileManager.default.removeItem(at: dir) }
    }

    private func eventually(_ seconds: Double = 5, _ condition: () -> Bool) async -> Bool {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if condition() { return true }
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        return condition()
    }

    private var file: BruFile { BruFile(parsing: (try? String(contentsOf: request, encoding: .utf8)) ?? "") }

    func testConnectSendsTheHeadersAndAuthThenMessagesGoBothWays() async throws {
        try open()
        let session = workspace.webSocket(for: request)
        workspace.connectWebSocket(file, at: request)
        let opened = await eventually { session.state == .open }
        XCTAssertTrue(opened, "\(session.state) \(session.transcript.map(\.text))")
        let handshake = try XCTUnwrap(server.handshakes.last)
        XCTAssertEqual(handshake["authorization"], "Bearer s3cret-token", "\(handshake)")
        XCTAssertEqual(handshake["x-client"], "overterm")
        XCTAssertNil(handshake["x-off"])

        workspace.sendWebSocketMessage(file, index: 0, at: request)
        let echoed = await eventually { session.transcript.contains { $0.kind == .received } }
        XCTAssertTrue(echoed, "\(session.transcript.map(\.text))")
        XCTAssertEqual(server.messages, ["{\n  \"say\": \"hi\"\n}"], "the variables filled in as it is sent")
        XCTAssertEqual(session.transcript.filter { $0.kind == .sent }.map(\.text), server.messages)
        XCTAssertEqual(session.transcript.first { $0.kind == .received }?.text, server.messages.first)
        XCTAssertEqual(session.sentCount, 1)
        XCTAssertEqual(session.receivedCount, 1)
        XCTAssertTrue(session.transcript.map(\.at) == session.transcript.map(\.at).sorted(), "timed in order")

        // The server closes: its code and reason said.
        session.send("close")
        let closed = await eventually { if case .closed = session.state { return true } else { return false } }
        XCTAssertTrue(closed)
        XCTAssertEqual(session.state, .closed("Closed · 4000 bye"))
    }

    func testDisconnectAndClosingTheTabCloseTheSocket() async throws {
        try open()
        let session = workspace.webSocket(for: request)
        workspace.connectWebSocket(file, at: request)
        let opened = await eventually { session.isOpen }
        XCTAssertTrue(opened)
        workspace.disconnectWebSocket(request)
        XCTAssertEqual(session.state, .closed("Disconnected"))
        XCTAssertEqual(session.transcript.last?.text, "Disconnected")
        // Again, then its tab closes: gone with it.
        workspace.connectWebSocket(file, at: request)
        let again = await eventually { session.isOpen }
        XCTAssertTrue(again)
        XCTAssertEqual(session.transcript.first?.text.hasPrefix("Connecting to ws://127.0.0.1:"), true, "a new connection, a new transcript")
        workspace.closeWebSocket(request)
        XCTAssertFalse(session.isActive)
        XCTAssertNil(workspace.webSockets[APIWorkspace.key(request)])
        XCTAssertFalse(workspace.webSocket(for: request) === session)
    }

    func testTheTranscriptIsBoundedAndSaysSo() async throws {
        try open()
        let session = workspace.webSocket(for: request)
        workspace.connectWebSocket(file, at: request)
        let opened = await eventually { session.isOpen }
        XCTAssertTrue(opened)
        session.send("burst 1200")
        let all = await eventually(10) { session.receivedCount == 1200 }
        XCTAssertTrue(all, "\(session.receivedCount)")
        XCTAssertEqual(session.transcript.count, APIWebSocketSession.limit)
        XCTAssertEqual(session.dropped, 1200 + 3 - APIWebSocketSession.limit, "connecting, connected, the burst sent, then 1200")
        XCTAssertEqual(session.transcript.last?.text, "burst 1200")
        XCTAssertTrue(WebSocketRequestView.droppedNote(session.dropped).contains("keeps the last 1000"))
    }

    func testAServerThatIsntThereIsSaid() async throws {
        try open()
        server.stop()
        let session = workspace.webSocket(for: request)
        workspace.connectWebSocket(file, at: request)
        let failed = await eventually { if case .closed = session.state { return true } else { return false } }
        XCTAssertTrue(failed)
        XCTAssertEqual(session.transcript.last?.kind, .error)
    }

    func testConnectingToProductionIsAskedFirst() async throws {
        try open(environment: "Prod")
        // Its name alone asks nothing (`APIProductionTests`); the person's mark does.
        workspace.marks = APIEnvironmentMarks(url: dir.appendingPathComponent("support/api-environments.json"))
        let collection = try XCTUnwrap(workspace.collection(containing: request))
        workspace.setProduction(true, environment: "Prod", in: collection)
        var asked: [WriteConfirmation] = []
        var actions = APIActions(
            open: { _ in }, prompt: { _, _, _ in }, report: { _ in }, run: { _, _ in }, editSecrets: { _, _ in }, rename: { item, _ in item.url },
            trash: { _ in })
        actions.confirm = { question, answer in
            asked.append(question)
            answer("nope")
        }
        workspace.actions = actions
        let session = workspace.webSocket(for: request)
        workspace.connectWebSocket(file, at: request)
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked.first?.typedName, "Prod")
        XCTAssertEqual(session.state, .idle, "not typed: not connected")
        XCTAssertTrue(server.handshakes.isEmpty)
    }

    func testTheTreeMarksItWS() async throws {
        try open()
        XCTAssertEqual(BrunoCollection.load(dir.appendingPathComponent("api"))?.requests.first { $0.name == "Chat" }?.method, "WS")
    }

    func testAgentsAreToldASocketIsOpenedInItsTab() async throws {
        try open()
        do {
            _ = try await APIMCP.call("api_send", ["request": "Chat.bru"], api: workspace)
            XCTFail("a WebSocket request isn't sent by api_send")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("WebSocket request"), error.message)
        }
        XCTAssertTrue(server.handshakes.isEmpty, "nothing was opened")
    }
}
