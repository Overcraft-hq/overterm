import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// What the API client's agent tools tell an agent, as far as it is pure
/// (`APIMCP`'s masking and its gRPC report, a history entry compared), for
/// the Rust side (`SharedAnswers`, docs/rust-answers.md). The tools' own
/// definitions are `bridge/tools`.
@MainActor
final class APIAgentToolsAnswerTests: XCTestCase {
    func testSecretsTakenOut() {
        let secrets = ["s3cret-value", "abc", "a b&c=d/é", "tok\"en\\x", "ünïcode!", "x/y", "s3cret"]
        let texts = [
            "", "nothing here", "s3cret-value and s3cret", "abc stays", "a%20b%26c%3Dd%2F%C3%A9 and a+b%26c%3Dd%2F%C3%A9 and a b&c=d/é",
            #"{"t": "tok\"en\\x"}"#, "u\u{308}nïcode! ünïcode!", "x\\/y and x/y", "s3cret-values",
        ]
        SharedAnswers.check(
            "api", "agent-redact", texts.map { SharedAnswers.Case(["text": $0, "secrets": secrets], APIMCP.redact($0, secrets)) })
    }

    func testHeadersAndURLsMasked() {
        var cases: [SharedAnswers.Case] = []
        for (name, value) in [
            ("Authorization", "Bearer abc.def"), ("X-Api-Key", "k"), ("Cookie", "a=1"), ("set-cookie", "s=2; Path=/"), ("Proxy-Authorization", "Basic x"),
            ("Content-Type", "application/json"), ("X-Token", ""), ("x-request-id", "42"),
        ] {
            cases.append(SharedAnswers.Case(["piece": "header", "name": name, "value": value], APIMCP.maskedHeader(name, value)))
        }
        for address in [
            "http://x.test/p", "https://user:pw@x.test/p?a=1", "http://x.test/?api_key=k&page=2&token=&sig=s&Signature=t#frag?token=z",
            "http://x.test/?access%5Ftoken=v&q", "http://x.test/?password=a%20b&x=y&=z", "http://x.test/#a?b=c",
        ] {
            cases.append(SharedAnswers.Case(["piece": "url", "url": address], URL(string: address).map { APIMCP.maskedURL($0) as Any } ?? NSNull()))
        }
        SharedAnswers.check("api", "agent-masking", cases)
    }

    static let grpcResults: [[String: Any]] = [
        ["method": "", "address": "grpc://localhost:50051"],
        [
            "method": "/shop.Shop/Get", "kind": "unary", "address": "grpcs://user:pw@api.test/v1", "status": 0, "duration": 0.0123,
            "headers": ["content-type: application/grpc", "authorization: Bearer abc", "x-odd"], "trailers": ["grpc-status: 0", "set-cookie: a=1"],
            "sent": [["id": 42, "tags": ["a", "b"], "nested": ["z": true, "a": NSNull()]]], "received": [["name": "Ada/Lovelace", "n": 1.5]],
        ],
        ["method": "/shop.Shop/List", "kind": "server streaming", "address": "localhost:1", "error": "No answer in 30 s (DEADLINE_EXCEEDED)."],
        [
            "method": "/shop.Shop/Find", "address": "x", "status": 5, "statusMessage": "no such item", "duration": 2.5, "received": [] as [Any],
            "limit": 10,
        ],
        ["method": "/a/B", "address": "x", "status": 20, "duration": 0.0, "received": ["a long string that is cut", 2], "limit": 10],
    ]

    func testGRPCReports() throws {
        var cases: [SharedAnswers.Case] = []
        for input in Self.grpcResults {
            var result = GRPCResult()
            result.method = input["method"] as? String ?? ""
            result.kind = input["kind"] as? String ?? ""
            result.status = input["status"] as? Int
            result.statusMessage = input["statusMessage"] as? String ?? ""
            result.duration = input["duration"] as? Double ?? 0
            result.error = input["error"] as? String
            result.headers = input["headers"] as? [String] ?? []
            result.trailers = input["trailers"] as? [String] ?? []
            result.sent = (input["sent"] as? [Any] ?? []).map(JSONValue.init(foundation:))
            result.received = (input["received"] as? [Any] ?? []).map(JSONValue.init(foundation:))
            let report = APIMCP.grpcReport(result, address: input["address"] as? String ?? "", limit: input["limit"] as? Int ?? 20_000)
            cases.append(SharedAnswers.Case(input, report))
        }
        SharedAnswers.check("api", "agent-grpc-report", cases)
    }

    func testHistoryCompared() {
        let responses: [[String: Any]] = [
            ["status": 200, "headers": [["Content-Type", "application/json"], ["X-A", "1"]], "body": #"{"b": 1, "a": [1, 2]}"#],
            ["status": 404, "headers": [] as [Any], "body": "not found"],
            ["error": "The request timed out."],
            [:],
            ["status": 299, "headers": [["x", "y"]], "body": ""],
        ]
        SharedAnswers.check(
            "api", "history-comparable",
            responses.map { input in
                var result = APIExecution.Result(error: input["error"] as? String)
                if let status = input["status"] as? Int {
                    let headers = (input["headers"] as? [[String]] ?? []).map { APIResponse.Header(name: $0[0], value: $0[1]) }
                    result.response = APIResponse(status: status, headers: headers, body: Data((input["body"] as? String ?? "").utf8), duration: 12)
                }
                let entry = APIHistoryEntry(result, sent: Date(timeIntervalSince1970: 0))
                return SharedAnswers.Case(input, ["comparable": entry.comparable, "cut": entry.cut, "statusText": entry.statusText])
            })
    }
}
