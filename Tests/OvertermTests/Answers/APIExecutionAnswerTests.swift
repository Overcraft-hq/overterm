import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// The request as pre-request scripts see it, and what they changed written
/// into the run's copy of the request (`APIExecution.rawRequest`,
/// `APIExecution.apply`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class APIExecutionAnswerTests: XCTestCase {
    static let collection = "headers {\n  X-Collection: c\n  X-Shared: collection\n  ~X-Off: off\n}\n"
    static let folder = "headers {\n  x-shared: folder\n}\n"

    static let files: [String] = [
        "post {\n  url: {{baseUrl}}/users\n  body: json\n}\n\nheaders {\n  Content-Type: application/json\n  X-SHARED: request\n}\n\nbody:json {\n  {\"name\": \"{{who}}\"}\n}\n",
        "put {\n  url: http://x/form\n  body: formUrlEncoded\n}\n\nbody:form-urlencoded {\n  b: 2\n  a: 1\n  ~off: 3\n}\n",
        "post {\n  url: http://x/up\n  body: multipartForm\n}\n\nbody:multipart-form {\n  file: @file(a.png)\n}\n",
        "get {\n  url: http://x/plain\n  body: none\n}\n",
        "patch {\n  url: http://x/t\n  body: text\n}\n\nbody:text {\n  hello\n}\n",
    ]

    static func request(_ request: APIScriptRequest) -> [String: Any] {
        [
            "url": request.url, "method": request.method, "headers": request.headers, "body": request.body ?? NSNull(),
            "timeout": request.timeout ?? NSNull(), "bodyCleared": request.bodyCleared,
        ]
    }

    func testTheRequestScriptsSee() {
        SharedAnswers.check(
            "api", "execution-raw",
            Self.files.map { text in
                let outer = [BruFile(parsing: Self.collection), BruFile(parsing: Self.folder)]
                return SharedAnswers.Case(["text": text], Self.request(APIExecution.rawRequest(BruFile(parsing: text), outer: outer)))
            })
    }

    /// Each change a script may make, over each file.
    static let changes: [(String, @Sendable (inout APIScriptRequest) -> Void)] = [
        ("nothing", { _ in }), ("url", { $0.url = "http://changed/x" }), ("method", { $0.method = "DELETE" }),
        ("header added", { $0.headers["X-New"] = "n" }), ("header changed", { $0.headers["X-Collection"] = "changed" }),
        ("header removed", { $0.headers["X-Collection"] = nil }), ("header renamed case", { $0.headers["x-collection"] = $0.headers.removeValue(forKey: "X-Collection") }),
        ("body json", { $0.body = #"{"b":2,"a":1}"# }), ("body same json re-indented", { $0.body = $0.body.map { $0.replacingOccurrences(of: " ", with: "") } }),
        ("body text", { $0.body = "a=9&c=x%20y" }),
        (
            "body cleared",
            {
                $0.body = nil; $0.bodyCleared = true
            }
        ), ("timeout", { $0.timeout = 2500 }),
        ("timeout zero", { $0.timeout = 0 }), ("body object for a form", { $0.body = #"{"z":"last","a":{"n":1},"m":2}"# }),
    ]

    func testWhatAScriptChanged() {
        var cases: [SharedAnswers.Case] = []
        for text in Self.files {
            let outer = [BruFile(parsing: Self.collection), BruFile(parsing: Self.folder)]
            let original = APIExecution.rawRequest(BruFile(parsing: text), outer: outer)
            for (name, change) in Self.changes {
                var request = original
                change(&request)
                var file = BruFile(parsing: text)
                var options = APIClient.Options()
                let removed = APIExecution.apply(request, over: original, to: &file, options: &options)
                cases.append(
                    SharedAnswers.Case(
                        ["text": text, "change": name, "request": Self.request(request)],
                        ["file": file.text, "removed": removed.sorted(), "timeout": options.timeout]))
            }
        }
        SharedAnswers.check("api", "execution-apply", cases)
    }
}
