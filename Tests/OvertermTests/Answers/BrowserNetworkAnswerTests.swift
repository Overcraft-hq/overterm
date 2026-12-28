import XCTest

@testable import Overterm

/// A page's network log as WebKit's events build it, and what an agent and
/// Copy as cURL read of it (`BrowserNetworkLog`, `BrowserNetworkFilter`,
/// `BrowserNetworkText`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserNetworkAnswerTests: XCTestCase {
    private func headers(_ value: Any?) -> [BrowserNetworkLog.Header] {
        (value as? [[String]] ?? []).map { BrowserNetworkLog.Header($0[0], $0[1]) }
    }

    /// A run of events, each a dictionary the Rust side reads the same way.
    private func event(_ it: [String: Any]) -> BrowserNetworkLog.Event {
        let at = Date(timeIntervalSince1970: it["at"] as! Double)
        let load = UInt64(it["load"] as! Int)
        switch it["event"] as! String {
        case "sent":
            let body = (it["body"] as? String).map { Data($0.utf8) }
            return .sent(
                loadID: load, url: URL(string: it["url"] as! String)!, method: it["method"] as? String ?? "GET",
                kind: BrowserNetworkLog.Kind(rawValue: it["kind"] as? String ?? "fetch")!, mainFrame: it["main"] as? Bool ?? false,
                headers: headers(it["headers"]), body: body, bodySize: it["size"] as? Int ?? body?.count ?? 0, fromCache: it["cache"] as? Bool ?? false,
                at: at)
        case "redirected":
            return .redirected(
                loadID: load, status: it["status"] as! Int, headers: headers(it["headers"]), to: URL(string: it["to"] as! String)!,
                method: it["method"] as? String ?? "GET", newHeaders: headers(it["new"]), at: at)
        case "responded":
            return .responded(
                loadID: load, status: it["status"] as? Int, headers: headers(it["headers"]), mimeType: it["mime"] as? String,
                fromCache: it["cache"] as? Bool ?? false, at: at)
        default:
            return .completed(
                loadID: load, error: it["error"] as? String, status: it["status"] as? Int, headers: headers(it["headers"]),
                mimeType: it["mime"] as? String, at: at)
        }
    }

    private static let runs: [[[String: Any]]] = [
        [],
        [
            ["event": "sent", "load": 1, "url": "http://localhost:3000/", "kind": "document", "main": true, "at": 1000.0],
            ["event": "responded", "load": 1, "status": 200, "mime": "text/html", "headers": [["Content-Type", "text/html"]], "at": 1000.05],
            ["event": "completed", "load": 1, "at": 1000.1],
            [
                "event": "sent", "load": 2, "url": "http://localhost:3000/api/login?token=abc123&page=2", "method": "post", "kind": "fetch",
                "headers": [["Authorization", "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl"], ["Content-Type", "application/json"]],
                "body": "{\"password\":\"hunter2\"}", "at": 1000.2,
            ],
            ["event": "responded", "load": 2, "status": 401, "headers": [["Set-Cookie", "sid=zzz"], ["X-Request-Id", "r1"]], "at": 1000.3],
            ["event": "completed", "load": 2, "at": 1001.75],
            ["event": "sent", "load": 3, "url": "https://cdn.test/a.js", "kind": "script", "cache": true, "at": 1000.4],
            ["event": "completed", "load": 3, "error": "The Internet connection appears to be offline.", "at": 1000.5],
            ["event": "sent", "load": 4, "url": "http://localhost:3000/old", "kind": "xhr", "body": "a=1", "at": 1000.6],
            ["event": "redirected", "load": 4, "status": 307, "to": "http://localhost:3000/new", "method": "POST", "new": [["X-Again", "1"]], "at": 1000.7],
            ["event": "sent", "load": 5, "url": "http://localhost:3000/stream", "kind": "fetch", "size": -1, "at": 1000.8],
            ["event": "completed", "load": 9, "at": 1000.9],
        ],
        [
            ["event": "sent", "load": 1, "url": "http://a.test/", "kind": "document", "main": true, "at": 10.0],
            ["event": "completed", "load": 1, "status": 500, "at": 10.5],
            ["event": "sent", "load": 2, "url": "http://b.test/", "kind": "document", "main": true, "at": 11.0],
            ["event": "sent", "load": 3, "url": "http://b.test/x", "kind": "image", "at": 11.1],
            ["event": "redirected", "load": 3, "status": 302, "to": "http://b.test/y", "at": 11.2],
            ["event": "responded", "load": 3, "status": 200, "cache": true, "at": 11.3],
        ],
    ]

    private func log(_ events: [[String: Any]], preserve: Bool) -> BrowserNetworkLog {
        var log = BrowserNetworkLog()
        for it in events { log.apply(event(it), preserve: preserve) }
        return log
    }

    private func said(_ request: BrowserNetworkLog.Request) -> [String: Any] {
        [
            "id": request.id, "load": Int(request.loadID), "url": request.url.absoluteString, "method": request.method, "kind": request.kind.rawValue,
            "status": request.status ?? NSNull(), "error": request.error ?? NSNull(), "cache": request.fromCache, "failed": request.isFailed,
            "finished": request.isFinished, "redirected": request.redirectedTo?.absoluteString ?? NSNull(), "size": request.bodySize,
            "body": request.body.map { String(decoding: $0, as: UTF8.self) } ?? NSNull(),
        ]
    }

    func testLogs() {
        var cases: [SharedAnswers.Case] = []
        for (index, run) in Self.runs.enumerated() {
            for preserve in [false, true] {
                let log = log(run, preserve: preserve)
                cases.append(
                    SharedAnswers.Case(
                        ["run": index, "preserve": preserve],
                        ["requests": log.requests.map(said), "failed": log.failedCount, "dropped": log.dropped]))
            }
        }
        SharedAnswers.check("browser", "network-log", cases)
    }

    func testAgentText() {
        let log = log(Self.runs[1], preserve: false)
        let shown: (URL) -> String = { $0.host == "localhost" ? $0.absoluteString : AgentHosts.shown($0) }
        var cases: [SharedAnswers.Case] = []
        let filters: [(String, Bool, Int)] = [("", false, 100), ("", true, 100), ("login", false, 100), ("nothing", false, 100), ("", false, 1)]
        for (text, failed, limit) in filters {
            cases.append(
                SharedAnswers.Case(
                    ["filter": text, "failedOnly": failed, "limit": limit],
                    BrowserNetworkText.agentList(
                        log, page: "http://localhost:3000/", filter: BrowserNetworkFilter(text: text, failedOnly: failed), limit: limit, shown: shown)))
        }
        cases.append(
            SharedAnswers.Case(
                ["empty": true],
                BrowserNetworkText.agentList(BrowserNetworkLog(), page: "about:blank", filter: BrowserNetworkFilter(), limit: 100, shown: shown)))
        for request in log.requests {
            cases.append(
                SharedAnswers.Case(
                    ["detail": request.id],
                    [
                        "detail": BrowserNetworkText.agentDetail(request, shown: shown),
                        "noBody": BrowserNetworkText.agentDetail(request, shown: shown, withBodyLine: false),
                        "curl": BrowserNetworkText.curl(request), "curlWith": BrowserNetworkText.curl(request, withCredentials: true),
                    ]))
        }
        SharedAnswers.check("browser", "network-text", cases)
    }

    func testMaskedURLs() {
        let given = [
            "http://localhost:3000/", "https://u:pa55@a.test/x?api_key=k1&q=shoes#access_token=t2&x=1", "https://a.test/?token",
            "https://a.test/p?%74oken=v&a=b&&c", "https://a.test/ghp_abcdefghijklmnopqrstuvwxyz0123456789", "not a url ?password=1",
        ]
        SharedAnswers.check("browser", "network-masked-url", given.map { SharedAnswers.Case($0, BrowserNetworkText.maskedURL($0)) })
    }

    func testHeaders() {
        let given: [(String, String)] = [
            ("Authorization", "Basic dXNlcjpwYXNz"), ("cookie", "a=b"), ("X-Api-Key", "k"), ("X-CSRF-Token", "t"), ("Accept", "text/html"),
            ("X-Note", "password=hunter2"), ("Content-Type", "application/json"), ("Proxy-Authorization", ""),
        ]
        SharedAnswers.check(
            "browser", "network-header",
            given.map { name, value in
                let shown = BrowserNetworkText.masked(BrowserNetworkLog.Header(name, value))
                return SharedAnswers.Case(["name": name, "value": value], ["value": shown.value, "credential": BrowserNetworkText.isCredentialHeader(name)])
            })
    }

    func testAgentBodies() {
        let given: [(String, String?)] = [
            (#"{"password":"hunter2","user":"ada","nested":{"api_key":{"a":1},"n":1.5,"m":2.0,"ok":true,"none":null},"list":["x/y",3]}"#, nil),
            ("a=1&token=xyz&b=2", nil), ("a=1&token=xyz", "application/x-www-form-urlencoded"), ("hello world", "text/plain"),
            ("password=hunter2 and more", nil), ("=a&b=c", nil), ("\"just a string\"", "application/json"), ("[1,2,{\"secret\":\"s\"}]", nil),
            ("see postgres://u:p4ss@db/x", nil), (String(repeating: "a", count: 16_400), nil),
        ]
        SharedAnswers.check(
            "browser", "network-agent-body",
            given.map { text, type in
                SharedAnswers.Case(["text": text, "type": type ?? NSNull()] as [String: Any], BrowserNetworkText.agentBody(text, contentType: type))
            })
    }

    func testAgentRequests() {
        let log = log(Self.runs[1], preserve: false)
        let shown: (URL) -> String = { $0.host == "localhost" ? $0.absoluteString : AgentHosts.shown($0) }
        var cases: [SharedAnswers.Case] = []
        for request in log.requests {
            cases.append(
                SharedAnswers.Case(
                    ["request": request.id],
                    [
                        "without": BrowserNetworkText.agentRequest(request, shown: shown, body: nil),
                        "with": BrowserNetworkText.agentRequest(request, shown: shown, body: "BODY"),
                        "key": BrowserBodyGate.key(of: request.url),
                    ]))
        }
        for production in [false, true] {
            let question = BrowserBodyGate.question(log.requests[1], host: "localhost:3000", page: "http://localhost:3000/", production: production)
            cases.append(
                SharedAnswers.Case(
                    ["question": production],
                    [
                        "title": question.title, "scope": question.scope ?? NSNull(), "detail": question.detail, "button": question.button,
                        "cancel": question.cancel, "production": question.production,
                    ]))
        }
        cases.append(SharedAnswers.Case(["declined": "localhost:3000"], BrowserBodyGate.declined("localhost:3000")))
        SharedAnswers.check("browser", "network-agent-request", cases)
    }
}
