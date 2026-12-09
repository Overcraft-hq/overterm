import Foundation
import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-G14: what an MCP server asks of its client — sampling, elicitation,
/// roots, a ping — shown and answered by hand, against the tests' own stdio
/// server (E2EMCPServer); log messages and progress told; only what is
/// answered advertised.
final class MCPServerRequestsTests: XCTestCase {
    private final class Events: @unchecked Sendable {
        private let lock = NSLock()
        private var list: [MCPClient.Event] = []
        private var lines: [(MCPClient.Direction, String)] = []
        func add(_ event: MCPClient.Event) { lock.withLock { list.append(event) } }
        func traffic(_ direction: MCPClient.Direction, _ text: String) { lock.withLock { lines.append((direction, text)) } }
        var all: [MCPClient.Event] { lock.withLock { list } }
        var sent: [String] { lock.withLock { lines.filter { $0.0 == .sent }.map(\.1) } }

        /// The first request asked of the client with `method`.
        func request(_ method: String) -> (id: JSONValue, params: JSONValue, answered: JSONValue?)? {
            for event in all {
                if case .request(let id, let asked, let params, let answered) = event, asked == method { return (id, params, answered) }
            }
            return nil
        }
    }

    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("mcp-asks-\(UUID().uuidString)")
    }

    override func tearDown() { try? FileManager.default.removeItem(at: folder) }

    private func client(_ answers: MCPClient.Answers, timeout: TimeInterval = 300, events: Events) async throws -> MCPClient {
        let script = E2EMCPServer.writeScript(in: folder)
        let config = MCPServerConfig(name: "fake", source: .overterm, transport: .stdio(command: "/bin/sh", args: [script.path], env: [:]))
        let client = MCPClient(
            config, environment: ProcessInfo.processInfo.environment, answers: answers, incomingTimeout: timeout, onTraffic: { events.traffic($0, $1) },
            onEvent: { events.add($0) })
        try await client.connect()
        return client
    }

    private func waitFor(_ what: String, _ condition: () -> Bool) async throws {
        for _ in 0..<150 where !condition() { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(condition(), what)
    }

    /// The tool's text, called with `word`, while `answer` answers what it asks.
    private func call(_ client: MCPClient, _ word: String) -> Task<String, Error> {
        Task {
            let result = try await client.callTool("echo", arguments: ["text": .string(word)])
            guard case .text(let text)? = MCPContent.parts(result).first else { return "" }
            return text
        }
    }

    // MARK: Capabilities

    func testOnlyWhatIsAnsweredIsAdvertised() async throws {
        XCTAssertEqual(MCPClient.capabilities([]), [:])
        XCTAssertEqual(
            MCPClient.capabilities([.roots, .sampling, .elicitation]),
            ["roots": ["listChanged": true], "sampling": [:], "elicitation": ["form": [:]]], "sampling without tools or context; elicitation's form mode only")
        XCTAssertEqual(MCPClient.capabilities([.sampling]), ["sampling": [:]])

        let events = Events()
        let client = try await client([.roots, .sampling, .elicitation], events: events)
        let initialize = try XCTUnwrap(events.sent.first { $0.contains("\"initialize\"") })
        let sent = try JSONDecoder().decode(JSONValue.self, from: Data(initialize.utf8))
        XCTAssertEqual(sent["params"]["capabilities"], MCPClient.capabilities([.roots, .sampling, .elicitation]))
        XCTAssertEqual(sent["params"]["protocolVersion"], "2025-11-25")
        await client.close()
    }

    // MARK: Elicitation

    func testAnElicitationIsShownAndAccepted() async throws {
        let events = Events()
        let client = try await client([.elicitation], events: events)
        let tool = call(client, "elicit")
        try await waitFor("the server's elicitation is told") { events.request("elicitation/create") != nil }
        let asked = try XCTUnwrap(events.request("elicitation/create"))
        XCTAssertNil(asked.answered, "it waits for the person")
        XCTAssertEqual(asked.params["message"], "Who is asking?")
        let waiting = await client.waiting
        XCTAssertEqual(waiting, [asked.id])

        let form = MCPElicitationForm.make(asked.params)
        XCTAssertEqual(form.fields.map(\.name), ["name", "age", "team"], "required first")
        var values = form.initialValues
        XCTAssertEqual(values, ["team": "dev"], "defaults filled in")
        values["name"] = MCPElicitationForm.value("A", for: form.fields[0])
        values["age"] = MCPElicitationForm.value("-1", for: form.fields[1])
        XCTAssertEqual(form.problems(values), ["“Name” needs at least 2 characters.", "“age” must be at least 0."])
        values["name"] = "Ada"
        values["age"] = MCPElicitationForm.value("36", for: form.fields[1])
        XCTAssertEqual(form.problems(values), [])
        let answered = await client.answer(asked.id, result: MCPElicitationForm.result("accept", content: form.content(values)))
        XCTAssertTrue(answered)
        let text = try await tool.value
        XCTAssertEqual(text, "echo: elicit accept Ada 36")
        let again = await client.answer(asked.id, result: [:])
        XCTAssertFalse(again, "answered once")
        await client.close()
    }

    func testAnElicitationDeclinedAndCancelled() async throws {
        let events = Events()
        let client = try await client([.elicitation], events: events)
        let declined = call(client, "elicit")
        try await waitFor("asked") { events.request("elicitation/create") != nil }
        let first = try XCTUnwrap(events.request("elicitation/create"))
        await client.answer(first.id, result: MCPElicitationForm.result("decline"))
        let said = try await declined.value
        XCTAssertTrue(said.hasPrefix("echo: elicit decline"), said)
        let line = try XCTUnwrap(events.sent.last { $0.contains("\"decline\"") })
        XCTAssertFalse(line.contains("content"), "a decline carries no content")
        await client.close()
    }

    func testAnElicitationNobodyAnswersTimesOutAsCancel() async throws {
        let events = Events()
        let client = try await client([.elicitation], timeout: 0.3, events: events)
        let text = try await call(client, "elicit").value
        XCTAssertTrue(text.hasPrefix("echo: elicit cancel"), text)
        XCTAssertTrue(
            events.all.contains {
                if case .ended(_, let reason) = $0 { return reason.hasPrefix("Timed out") }
                return false
            })
        await client.close()
    }

    func testARequestTheServerCancelsStopsWaiting() async throws {
        let events = Events()
        let client = try await client([.elicitation], events: events)
        let text = try await call(client, "elicit-cancel").value
        XCTAssertEqual(text, "echo: cancelled")
        try await waitFor("the end told") {
            events.all.contains {
                if case .ended(_, let reason) = $0 { return reason == "Cancelled by the server: no longer needed" }
                return false
            }
        }
        let waiting = await client.waiting
        XCTAssertEqual(waiting, [])
        await client.close()
    }

    func testURLModeAndUnofferedRequestsAreRefused() async throws {
        let events = Events()
        let client = try await client([.elicitation], events: events)
        let url = try await call(client, "elicit-url").value
        XCTAssertEqual(url, "echo: elicit-url -32602", "form mode only is offered")
        let sample = try await call(client, "sample").value
        XCTAssertEqual(sample, "echo: sample refused -32601", "sampling isn't offered here")
        XCTAssertEqual(events.request("sampling/createMessage")?.answered?["error"]["code"], -32601, "shown, as refused")
        await client.close()
    }

    // MARK: Sampling

    func testASamplingReplyIsWrittenByHand() async throws {
        let events = Events()
        let client = try await client([.sampling], events: events)
        let tool = call(client, "sample")
        try await waitFor("asked") { events.request("sampling/createMessage") != nil }
        let asked = try XCTUnwrap(events.request("sampling/createMessage"))
        let read = MCPSamplingRequest.make(asked.params)
        XCTAssertEqual(read.messages, [MCPSamplingRequest.Message(role: "user", text: "Say hello")])
        XCTAssertEqual(read.systemPrompt, "Be brief.")
        XCTAssertEqual(read.maxTokens, 50)
        XCTAssertEqual(read.suggestedModel, "claude")
        await client.answer(asked.id, result: MCPSamplingRequest.result(model: "by-hand-1", role: "assistant", text: "Hi there"))
        let text = try await tool.value
        XCTAssertEqual(text, "echo: sample Hi there by by-hand-1 as assistant")
        let reply = try XCTUnwrap(events.sent.last { $0.contains("by-hand-1") })
        XCTAssertTrue(reply.contains("\"stopReason\":\"endTurn\""), reply)
        await client.close()
    }

    func testASamplingRequestDeclined() async throws {
        let events = Events()
        let client = try await client([.sampling], events: events)
        let tool = call(client, "sample")
        try await waitFor("asked") { events.request("sampling/createMessage") != nil }
        let asked = try XCTUnwrap(events.request("sampling/createMessage"))
        await client.refuse(asked.id, code: MCPSamplingRequest.rejectedCode, message: "declined")
        let text = try await tool.value
        XCTAssertEqual(text, "echo: sample refused -1", "the spec's user-rejected code")
        await client.close()
    }

    // MARK: Roots, ping, notifications

    func testRootsAreThePersonsListEmptyByDefault() async throws {
        let events = Events()
        let client = try await client([.roots], events: events)
        let none = try await call(client, "roots").value
        XCTAssertEqual(none, "echo: roots ", "no root unless one is added — never the home folder")
        XCTAssertEqual(events.request("roots/list")?.answered, ["roots": []])
        await client.setRoots([MCPClient.Root(uri: "file:///tmp/project", name: "project")])
        XCTAssertTrue(events.sent.contains { $0.contains("notifications/roots/list_changed") }, "the server told")
        let one = try await call(client, "roots").value
        XCTAssertEqual(one, "echo: roots file:///tmp/project")
        await client.close()
    }

    func testLogMessagesAndProgressAreTold() async throws {
        let events = Events()
        let client = try await client([], events: events)
        _ = try await call(client, "log").value
        let call = try XCTUnwrap(events.sent.last { $0.contains("tools/call") })
        let token = try JSONDecoder().decode(JSONValue.self, from: Data(call.utf8))["params"]["_meta"]["progressToken"]
        XCTAssertNotEqual(token, .null, "a call carries a progress token")
        try await waitFor("both told") { events.all.count >= 2 }
        let notices = events.all.compactMap { event -> MCPInspector.ServerNotice? in
            guard case .notification(let method, let params) = event else { return nil }
            return MCPInspector.ServerNotice(method: method, params: params)
        }
        XCTAssertEqual(notices.map(\.summary), ["[warning] fake: disk nearly full", "progress 1 of 2 — half way"])
        XCTAssertEqual(notices.last?.params["progressToken"], token)
        await client.close()
    }

    // MARK: The form, pure

    func testElicitationSchemasBecomeFields() {
        let form = MCPElicitationForm.make([
            "message": "Pick",
            "requestedSchema": [
                "type": "object", "required": ["colour"],
                "properties": [
                    "colour": ["type": "string", "oneOf": [["const": "#f00", "title": "Red"], ["const": "#0f0", "title": "Green"]]],
                    "size": ["type": "string", "enum": ["s", "m"], "enumNames": ["Small", "Medium"]],
                    "tags": ["type": "array", "items": ["type": "string", "enum": ["a", "b", "c"]], "maxItems": 2],
                    "email": ["type": "string", "format": "email"],
                    "ratio": ["type": "number", "maximum": 1],
                    "ok": ["type": "boolean", "default": true],
                    "nested": ["type": "object"],
                ],
            ],
        ])
        XCTAssertEqual(form.fields.map(\.name), ["colour", "email", "ok", "ratio", "size", "tags"])
        XCTAssertEqual(form.unsupported, ["nested"])
        XCTAssertEqual(form.fields[0].kind, .choice([.init(value: "#f00", title: "Red"), .init(value: "#0f0", title: "Green")]))
        XCTAssertEqual(form.fields[4].kind, .choice([.init(value: "s", title: "Small"), .init(value: "m", title: "Medium")]))
        XCTAssertEqual(form.initialValues, ["ok": true])
        let bad: [String: JSONValue] = ["colour": "#00f", "email": "nope", "ratio": .double(1.5), "tags": ["a", "b", "c"]]
        XCTAssertEqual(
            form.problems(bad),
            [
                "“colour” must be one of the choices.", "“email” must be an email address.", "“ratio” must be at most 1.", "“tags” takes at most 2.",
            ])
        XCTAssertEqual(form.problems([:]), ["“colour” is required."])
        XCTAssertEqual(form.content(["colour": "#f00", "email": "", "ok": false]), ["colour": "#f00", "ok": false], "empty fields left out")
        XCTAssertEqual(MCPElicitationForm.value("2.5", for: form.fields[3]), .double(2.5))
        XCTAssertEqual(MCPElicitationForm.result("cancel"), ["action": "cancel"])
    }
}
