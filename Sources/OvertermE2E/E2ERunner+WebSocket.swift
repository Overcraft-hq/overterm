#if E2E
import AppKit

/// A WebSocket request against the scenario's own server: New WebSocket
/// Request opens as one, Connect sends its headers and auth, a message goes
/// and its echo comes back into the transcript, the server's close is said,
/// and closing the tab closes the socket — the file Bruno's throughout.
extension E2ERunner {
    package func apiWebSocketScenario() async {
        let server = FakeWebSocketServer()
        do { try server.start() } catch { return check("the WebSocket server starts", false, "\(error)") }
        defer { server.stop() }
        let checkout = out("ws-chat")
        let root = checkout.appendingPathComponent("bruno", isDirectory: true)
        try? FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try? #"{"version":"1","name":"Chat API","type":"collection"}"#.write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try? "vars {\n  wsBase: \(server.url)\n  who: ada\n}\n".write(to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        let api = app.apiWorkspace
        api.setRoot(checkout)
        app.showAPIClient(nil)
        check("the collection is read", await eventually(3) { api.collection?.name == "Chat API" })
        api.environmentName = "Local"

        guard let draft = try? api.newDraft(in: root, kind: .websocket) else { return check("a WebSocket draft", false) }
        app.openInEditor(draft)
        guard let editor = app.editor else { return check("the editor", false) }
        check(
            "New WebSocket Request opens as a request",
            await eventually(3) { editor.active?.url == draft && editor.active?.request?.file.isWebSocket == true })
        guard let model = editor.active?.request else { return }
        model.setURL("{{wsBase}}/chat")
        model.update { file in
            file.headers = [BruPair(key: "X-Who", value: "{{who}}")]
            file.webSocketMessages = [.init(name: "message 1", type: "json", content: #"{"hello": "{{who}}"}"#, selected: true)]
        }
        let session = api.webSocket(for: model.url)
        model.send()
        check("⌘↩ connects", await eventually(5) { session.isOpen }, "\(session.state) \(session.transcript.map(\.text))")
        check("the handshake carries the request's headers, variables filled", server.handshakes.last?["x-who"] == "ada", "\(server.handshakes)")
        model.send()
        check("⌘↩ again sends the message shown", await eventually(5) { session.receivedCount == 1 }, "\(session.transcript.map(\.text))")
        check("the server got it filled in", server.messages == [#"{"hello": "ada"}"#], "\(server.messages)")
        check("its echo is in the transcript, indented", session.transcript.last { $0.kind == .received }?.shown == "{\n  \"hello\": \"ada\"\n}")
        await pause(0.5)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            app.captureWindow(to: (png as NSString).appendingPathComponent("websocket.png"))
        }
        check(
            "the file is Bruno's",
            model.file.text.contains("ws {\n  url: {{wsBase}}/chat\n  body: ws\n  auth: inherit\n}")
                && model.file.text.contains("body:ws {\n  name: message 1\n  type: json\n  selected: true\n  content: '''"), model.file.text)

        // The server closes: said.
        session.send("close")
        check("the server's close is said", await eventually(5) { session.state == .closed("Closed · 4000 bye") }, "\(session.state)")

        // Again, then its tab closes: the socket with it.
        model.send()
        check("it connects again", await eventually(5) { session.isOpen })
        guard let index = editor.buffers.firstIndex(where: { $0.url == draft }) else { return check("its tab", false) }
        editor.removeBuffer(at: index)
        check("closing its tab closes the socket", !session.isActive && api.webSockets[APIWorkspace.key(draft)] == nil, "\(session.state)")
    }
}
#endif
