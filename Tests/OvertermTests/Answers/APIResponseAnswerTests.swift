import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// What a response is shown as (`APIResponse`), an event stream read
/// (`APIEventParser`), and the client's TLS trust (`APIClient.Options`,
/// `TrustLedger`), for the Rust side (`SharedAnswers`, docs/rust-answers.md).
/// `formatSize` follows the Mac's locale and isn't recorded.
final class APIResponseAnswerTests: XCTestCase {
    static let bodies: [String] = [
        #"{"b":1,"a":[1,2,{"c":null}],"e":{},"f":[],"s":"x\"y{,}:"}"#, "[ ]", "  {\n\"k\" :\t\"v\" }  ", "\"just a string\"", "42", "not json {", "",
        "{\"unicode\":\"é→\\u00e9\"}", "<html>hi</html>", "{\"a\":1}{\"b\":2}", "[1,\n\n2]",
    ]

    static let streams: [String] = [
        "event: greeting\ndata: hello\ndata: world\nid: 1\n\ndata: second\n\n", "data:no space\r\ndata:  two spaces\r\n\r\n", ": comment\n\nevent: empty\n\n",
        "data: last without a blank line", "data\nid\nevent\n\n", "event:\ndata: x\n\ndata: y\rdata: z\r\r", "retry: 1000\nfoo: bar\ndata: ok\n\n", "",
        "data: a\n\n\n\ndata: b\n\n",
    ]

    func testResponsesShown() {
        var cases: [SharedAnswers.Case] = Self.bodies.map { body in
            let formatted = APIResponse.format(Data(body.utf8))
            return SharedAnswers.Case(["body": body], [formatted.shown, formatted.raw, formatted.isJSON] as [Any])
        }
        for code in [100, 200, 201, 204, 301, 404, 418, 422, 500, 505] {
            let response = APIResponse(status: code, headers: [], body: Data(), duration: 0)
            cases.append(SharedAnswers.Case(["status": code], response.statusText))
        }
        for milliseconds in [0.0, 0.4, 0.5, 1.5, 999.4, 999.5, 1000, 1234.5, 61_000, 12.5, 13.5] {
            cases.append(SharedAnswers.Case(["duration": milliseconds], APIResponse.formatDuration(milliseconds)))
        }
        let headers = [APIResponse.Header(name: "Content-Type", value: "Application/JSON"), APIResponse.Header(name: "content-type", value: "second")]
        let response = APIResponse(status: 200, headers: headers, body: Data(), duration: 0)
        cases.append(SharedAnswers.Case(["header": "CONTENT-TYPE"], [response.header("CONTENT-TYPE").map { $0 as Any } ?? NSNull(), response.contentType]))
        SharedAnswers.check("api", "response", cases)
    }

    func testEventStreamsRead() {
        var cases: [SharedAnswers.Case] = Self.streams.map { text in
            SharedAnswers.Case(
                ["stream": text],
                APIEventParser.events(in: text).map {
                    ["id": $0.id, "name": $0.name ?? NSNull(), "data": $0.data, "eventID": $0.eventID ?? NSNull(), "at": $0.at] as [String: Any]
                })
        }
        for type in ["text/event-stream", "Text/Event-Stream; charset=utf-8", "application/json", ""] {
            cases.append(SharedAnswers.Case(["isEventStream": type], APIEventParser.isEventStream(type)))
        }
        SharedAnswers.check("api", "event-stream", cases)
    }

    func testTrust() {
        let steps: [(Bool, [String])] = [(true, []), (true, ["a.test"]), (true, ["a.test", "b.test"]), (true, ["b.test"]), (false, []), (true, ["b.test"]), (true, [])]
        var ledger = APIClient.TrustLedger()
        var cases = steps.enumerated().map { step, request -> SharedAnswers.Case in
            let options = APIClient.Options(verifyTLS: request.0, unverifiedHosts: Set(request.1))
            return SharedAnswers.Case(["step": step, "verifyTLS": request.0, "hosts": request.1], ["revokes": ledger.revokes(options)])
        }
        let options = APIClient.Options(verifyTLS: true, unverifiedHosts: ["a.test"])
        for host in ["a.test", "A.TEST", "b.test"] {
            cases.append(SharedAnswers.Case(["trusts": host], [options.trusts(host), APIClient.Options(verifyTLS: false).trusts(host)]))
        }
        SharedAnswers.check("api", "trust", cases)
    }
}
