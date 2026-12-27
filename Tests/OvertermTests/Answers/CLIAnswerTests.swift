import XCTest

@testable import OvertermCLIKit

/// The `overterm` command's runs (`OvertermCLI.run`) against a bridge of the
/// test's own that answers what it is given, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): what it printed on each stream,
/// its exit status, and every message it sent the bridge.
final class CLIAnswerTests: XCTestCase {
    /// Answers in order; past them, the bridge doesn't answer.
    final class Bridge: CLITransport, @unchecked Sendable {
        let answers: [(status: Int, body: String)]
        private let lock = NSLock()
        private var sent: [Data] = []

        init(_ answers: [(status: Int, body: String)]) { self.answers = answers }

        func post(_ body: Data, to bridge: CLIBridge) async throws -> (status: Int, body: Data) {
            let index = lock.withLock {
                sent.append(body)
                return sent.count - 1
            }
            guard index < answers.count else { throw URLError(.cannotConnectToHost) }
            return (answers[index].status, Data(answers[index].body.utf8))
        }

        var messages: [Any] { lock.withLock { sent.map { (try? JSONSerialization.jsonObject(with: $0)) ?? NSNull() } } }
    }

    static let token = "pane-token-made-up"
    static let pane = ["OVERTERM_MCP_URL": "http://127.0.0.1:58123/mcp/tab-7", "OVERTERM_MCP_TOKEN": token]

    static let tools = #"""
        {"jsonrpc":"2.0","id":1,"result":{"tools":[
        {"name":"notes_search","description":"Search the vault's notes. Words anywhere in a note.\nMore lines.","annotations":{"readOnlyHint":true,"openWorldHint":false},
         "inputSchema":{"type":"object","properties":{"query":{"type":"string","description":"What to look for"},"limit":{"type":"integer"},"tags":{"type":"array","items":{"type":"string"}},"exact":{"type":"boolean"},"ratio":{"type":"number"},"filter":{"type":"object"},"kind":{"type":"string","enum":["note","drawing"]}},"required":["query"]}},
        {"name":"browser_navigate","description":"Open a page in this tab's browser, a very long description that goes on and on past a hundred characters to be cut short somewhere here.","annotations":{"readOnlyHint":false,"destructiveHint":false},
         "inputSchema":{"type":"object","properties":{"url":{"type":["string","null"]}},"required":["url"]}},
        {"name":"browser_snapshot","inputSchema":{"type":"object","properties":{}}},
        {"name":"docker_rm","description":"Remove a container.","annotations":{"destructiveHint":true},"inputSchema":{"type":"object","properties":{"id":{"type":"string"},"ids":{"type":"array","items":{"type":"integer"}}}}}
        ]}}
        """#

    static func text(_ text: String, error: Bool = false) -> String {
        let escaped = String(decoding: try! JSONSerialization.data(withJSONObject: [text]), as: UTF8.self).dropFirst().dropLast()
        return #"{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"# + escaped + #"}],"isError":\#(error)}}"#
    }

    struct Scenario {
        let words: [String]
        var environment: [String: String] = pane
        var stdin = ""
        var answers: [(status: Int, body: String)] = []
    }

    static let scenarios: [Scenario] = [
        Scenario(words: []), Scenario(words: ["--help"]), Scenario(words: ["help", "call"]), Scenario(words: ["frobnicate"]),
        Scenario(words: ["tools", "x"]), Scenario(words: ["call"]), Scenario(words: ["call", "t", "nokey"]), Scenario(words: ["call", "t", "--force"]),
        Scenario(words: ["browser", "open"]), Scenario(words: ["note", "delete", "x"]), Scenario(words: ["notes", "read", "a", "b"]),
        Scenario(words: ["tools"], answers: [(200, tools)]), Scenario(words: ["tools", "--json"], answers: [(200, tools)]),
        Scenario(words: ["tools"], answers: [(200, #"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#)]),
        Scenario(words: ["help", "notes_search"], answers: [(200, tools)]), Scenario(words: ["help", "browser_snapshot"], answers: [(200, tools)]),
        Scenario(words: ["call", "docker_rm", "--help"], answers: [(200, tools)]), Scenario(words: ["help", "nothing_here"], answers: [(200, tools)]),
        Scenario(words: ["call", "notes_search", "query:=\"plan\""], answers: [(200, text("Plan.md\nDeploy.md"))]),
        Scenario(words: ["call", "notes_search", "query=deploy plan", "limit=3", "exact=yes", "tags=a, b,c", "ratio=0.5", "kind=note"], answers: [(200, tools), (200, text("found"))]),
        Scenario(words: ["call", "notes_search", "query=x", "limit=three"], answers: [(200, tools)]),
        Scenario(words: ["call", "notes_search", "query=x", "exact=maybe"], answers: [(200, tools)]),
        Scenario(words: ["call", "notes_search", "query=x", "filter={\"a\":1}", "tags=[\"x\",\"y\"]"], answers: [(200, tools), (200, text("ok"))]),
        Scenario(words: ["call", "docker_rm", "ids=1,2,x"], answers: [(200, tools)]),
        Scenario(words: ["call", "notes_search", "--json", #"{"query":"a","limit":2}"#, "limit:=5"], answers: [(200, text("one"))]),
        Scenario(words: ["call", "notes_search", "--json", "-"], stdin: #"{"query":"from stdin"}"#, answers: [(200, text("read"))]),
        Scenario(words: ["call", "notes_search", "--json", "[1]"], answers: [(200, text("never"))]),
        Scenario(words: ["call", "notes_search", "--json=not json"]), Scenario(words: ["call", "t", "x:=nope"]),
        Scenario(words: ["call", "notes_search", "query:=\"q\"", "--json"], answers: [(200, text("answer"))]),
        Scenario(words: ["call", "browser_navigate", "url:=\"localhost:3000\""], answers: [(200, text("refused: the host isn't allowed", error: true))]),
        Scenario(words: ["call", "browser_navigate", "url:=\"x\"", "--json"], answers: [(200, text("no", error: true))]),
        Scenario(words: ["browser", "open", "localhost:3000"], answers: [(200, tools), (200, text("opened"))]),
        Scenario(
            words: ["browser", "snapshot"],
            answers: [(200, #"{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"image","data":"aGVsbG8=","mimeType":"image/png"},{"type":"resource","uri":"x"}]}}"#)]),
        Scenario(words: ["note", "search", "deploy", "plan"], answers: [(200, tools), (200, #"{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"hits":2}}}"#)]),
        Scenario(words: ["call", "t", "a:=1"], answers: [(200, #"{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"Unknown tool t."}}"#)]),
        Scenario(words: ["call", "t", "a:=1"], answers: [(200, #"{"jsonrpc":"2.0","id":1,"error":{"code":-32000}}"#)]),
        Scenario(words: ["tools"], answers: [(401, "")]), Scenario(words: ["tools"], answers: [(404, "")]), Scenario(words: ["tools"], answers: [(500, "x")]),
        Scenario(words: ["tools"], answers: [(200, "not json")]), Scenario(words: ["tools"]),
        Scenario(words: ["call", "t", "a:=1"], answers: [(200, text("your token is \(token), keep it"))]),
        Scenario(words: ["tools"], environment: [:]), Scenario(words: ["tools"], environment: ["OVERTERM_MCP_URL": "http://127.0.0.1:1/mcp/x"]),
        Scenario(words: ["tools"], environment: ["OVERTERM_MCP_URL": "https://127.0.0.1:1/mcp/x", "OVERTERM_MCP_TOKEN": "t"]),
        Scenario(words: ["tools"], environment: ["OVERTERM_MCP_URL": "http://evil.example/mcp/x", "OVERTERM_MCP_TOKEN": "t"]),
        Scenario(words: ["tools"], environment: ["OVERTERM_MCP_URL": "http://localhost:9/other", "OVERTERM_MCP_TOKEN": "t"]),
        Scenario(words: ["tools"], environment: ["OVERTERM_MCP_URL": "http://[::1]:9/mcp/x", "OVERTERM_MCP_TOKEN": "t"], answers: [(200, tools)]),
    ]

    func testTheCommandsRuns() async {
        var cases: [SharedAnswers.Case] = []
        for scenario in Self.scenarios {
            let bridge = Bridge(scenario.answers)
            let stdin = Data(scenario.stdin.utf8)
            let outcome = await OvertermCLI.run(scenario.words, environment: scenario.environment, transport: bridge, standardInput: { stdin })
            cases.append(
                SharedAnswers.Case(
                    [
                        "words": scenario.words, "environment": scenario.environment, "stdin": scenario.stdin,
                        "answers": scenario.answers.map { ["status": $0.status, "body": $0.body] as [String: Any] },
                    ],
                    ["out": outcome.out, "err": outcome.err, "code": Int(outcome.code), "sent": bridge.messages]))
        }
        SharedAnswers.check("cli", "runs", cases)
    }
}
