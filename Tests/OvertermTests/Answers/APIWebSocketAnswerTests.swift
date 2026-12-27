import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// A WebSocket request as it is opened (`WebSocketPlan.make`): its address,
/// headers and messages filled in — for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class APIWebSocketAnswerTests: XCTestCase {
    static let files: [String] = [
        "meta {\n  name: Chat\n  type: ws\n}\n\nws {\n  url: ws://{{host}}/chat?room={{room}}\n  auth: bearer\n}\n\nheaders {\n  Sec-WebSocket-Protocol: chat, superchat\n  X-Client: {{who}}\n}\n\nauth:bearer {\n  token: {{token}}\n}\n\nbody:ws {\n  name: hello\n  type: text\n  content: '''\n    {\"from\": \"{{who}}\"}\n  '''\n}\n\nbody:ws {\n  name: bye\n  type: json\n  selected: true\n  content: '''\n    bye\n  '''\n}\n\nsettings {\n  keepAliveInterval: 15000\n}\n",
        "ws {\n  url: https://secure.test/socket\n  body: json\n}\n\nheaders {\n  Content-Type: application/json\n}\n",
        "ws {\n  url: http://plain.test/s\n}\n",
        "ws {\n  url: secure.test/no-scheme\n}\n",
        "ws {\n  url: wss://x.test/a b\n}\n",
        "ws {\n  url: ftp://x.test/file\n}\n",
        "ws {\n  url:    \n}\n",
        "ws {\n  url: {{missing}}\n}\n",
    ]

    static func context() -> APIRequestPlan.Context {
        var context = APIRequestPlan.Context()
        var variables = APIVariables()
        variables.environment = ["host": "chat.test:8080", "room": "main room", "who": "Ada", "token": "t0k"]
        context.variables = variables
        return context
    }

    func testWebSocketsAsTheyAreOpened() {
        SharedAnswers.check(
            "api", "websocket-plan",
            Self.files.map { text in
                do {
                    let plan = try WebSocketPlan.make(BruFile(parsing: text), context: Self.context())
                    return SharedAnswers.Case(
                        ["text": text],
                        [
                            "url": plan.url.absoluteString, "headers": plan.headers.map { [$0.name, $0.value] },
                            "messages": plan.messages.map { [$0.name, $0.type, $0.content, $0.selected] as [Any] },
                            "keepAlive": plan.keepAlive ?? NSNull(),
                        ])
                } catch {
                    return SharedAnswers.Case(["text": text], ["error": error.localizedDescription])
                }
            })
    }
}
