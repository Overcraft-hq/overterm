import XCTest

@testable import OvertermAPI

/// The request view's URL and its query params kept in step
/// (`APIRequestModel.setURL`, `setQueryParams`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): the file's text after each edit.
@MainActor
final class APIRequestFormAnswerTests: XCTestCase {
    static let plain = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n  body: none\n  auth: none\n}\n"
    static let withParams =
        "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users?limit=5\n  body: none\n  auth: none\n}\n\nparams:query {\n  limit: 5\n  ~debug: true\n}\n\nparams:path {\n  id: 7\n}\n\ndocs {\n  # Users\n}\n"
    static let crlf = plain.replacingOccurrences(of: "\n", with: "\r\n")

    func testTheURLTyped() {
        let typed = [
            "{{baseUrl}}/users?limit=5", "{{baseUrl}}/users", "{{baseUrl}}/users/:id", "{{baseUrl}}/users/:id/posts/:post?x=1",
            "http://localhost:3000/a?b=1&c=2#top", "{{baseUrl}}/users?a&b=", "{{baseUrl}}/users?q=a%26b&r=%23", "{{baseUrl}}/users?=x",
            "http://h/:id/:id", "http://h/:a.b", "{{baseUrl}}/users?limit=10&limit=20", "", "?only=1",
        ]
        var cases: [SharedAnswers.Case] = []
        for (name, text) in [("plain", Self.plain), ("params", Self.withParams), ("crlf", Self.crlf)] {
            for url in typed {
                let model = APIRequestModel(url: URL(fileURLWithPath: "/c/users.bru"), text: text, workspace: nil)
                model.setURL(url)
                cases.append(SharedAnswers.Case(["file": name, "url": url], model.file.text))
            }
        }
        SharedAnswers.check("api", "page-set-url", cases)
    }

    func testTheParamsEdited() {
        let lists: [[[Any]]] = [
            [], [["limit", "10", true]], [["limit", "5", false], ["page", "2", true]], [["a&b", "c#d", true]], [["k=v", "x=y", true]],
            [["", "empty", true]], [["one", "", true], ["two", "", false], ["three", "3", true]], [["sp ace", "va lue", true]],
        ]
        var cases: [SharedAnswers.Case] = []
        for (name, text) in [("plain", Self.plain), ("params", Self.withParams), ("crlf", Self.crlf)] {
            for list in lists {
                let model = APIRequestModel(url: URL(fileURLWithPath: "/c/users.bru"), text: text, workspace: nil)
                let pairs = list.map { BruPair(key: $0[0] as! String, value: $0[1] as! String, enabled: $0[2] as! Bool) }
                model.setQueryParams(pairs)
                cases.append(SharedAnswers.Case(["file": name, "params": list], model.file.text))
            }
        }
        SharedAnswers.check("api", "page-set-params", cases)
    }
}
