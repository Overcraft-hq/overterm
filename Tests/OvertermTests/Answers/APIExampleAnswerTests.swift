import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// A request's saved response examples (`BruExample`): read from a file,
/// written, added — for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class APIExampleAnswerTests: XCTestCase {
    static let files: [String] = [
        BruExampleTests.request,
        "get {\n  url: x\n}\n\nexample {\n  name: Posted\n\n  request: {\n    url: {{baseUrl}}/users\n    method: post\n    mode: json\n\n    headers: {\n      ~X-Off: 1\n      \"a:b\": \"c\"\n    }\n\n    body:json: {\n      {\n        \"name\": \"Ada\"\n      }\n    }\n  }\n\n  response: {\n    headers: {\n    }\n\n    status: {\n      code:  201 \n    }\n  }\n}\n",
        "get {\r\n  url: x\r\n}\r\n\r\nexample {\r\n  name: Windows\r\n  request: {\r\n    url: y\r\n  }\r\n  response: {\r\n    status: {\r\n      code: abc\r\n      text: Odd\r\n    }\r\n    body: {\r\n      type: text\r\n      content: '''\r\n        line one\r\n          line two\r\n      '''\r\n    }\r\n  }\r\n}\r\n",
        "example {\n  name: Unclosed\n  request: {\n    url: z\n    params:query: {\n      a: 1\n",
        "example {\n  just words\n  name: Odd keys\n  response: {\n    body: {\n      type: binary\n      content: '''\n        AAEC\n'''\n    }\n  }\n}\n",
        "example {\n}\n\nexample {\n  name: Second\n}\n",
        "get {\n  url: x\n}\n",
    ]

    nonisolated(unsafe) static let built: [[String: Any]] = [
        [
            "name": "Created", "description": "Made one", "url": "{{baseUrl}}/users", "method": "post", "mode": "json",
            "queryParams": [["a", "1", true], ["b", "two\nlines", false]], "pathParams": [["id", "7", true]],
            "requestHeaders": [["Content-Type", "application/json", true], ["X Space", "v", true], ["q\"k", "v", true]],
            "requestBody": ["body:json", "{\n  \"name\": \"Ada\"\n}"], "status": 201, "statusText": "Created",
            "responseHeaders": [["Location", "/users/7", true]], "bodyType": "json", "body": "{\"id\": 7}",
        ],
        ["name": "Teapot", "url": "{{baseUrl}}/users/:id", "status": 418, "statusText": "I'm a teapot", "bodyType": "text", "body": "short"],
        ["name": "Two\nlines", "description": "first\nsecond"],
        ["name": "Bare"],
        ["name": "Empty body", "requestBody": ["body:text", ""], "statusText": "only text"],
        ["name": "Body only", "body": "line\n  indented"],
    ]

    static func pairs(_ value: Any?) -> [BruPair] {
        (value as? [[Any]] ?? []).map { BruPair(key: $0[0] as! String, value: $0[1] as! String, enabled: $0[2] as! Bool) }
    }

    static func example(_ input: [String: Any]) -> BruExample {
        let body = input["requestBody"] as? [String]
        return BruExample(
            name: input["name"] as! String, description: input["description"] as? String ?? "", url: input["url"] as? String ?? "",
            method: input["method"] as? String ?? "get", mode: input["mode"] as? String, queryParams: pairs(input["queryParams"]),
            pathParams: pairs(input["pathParams"]), requestHeaders: pairs(input["requestHeaders"]),
            requestBody: body.map { BruExample.RequestBody(block: $0[0], text: $0[1]) }, status: input["status"] as? Int,
            statusText: input["statusText"] as? String, responseHeaders: pairs(input["responseHeaders"]), bodyType: input["bodyType"] as? String,
            body: input["body"] as? String)
    }

    static func model(_ example: BruExample) -> [String: Any] {
        func pairs(_ pairs: [BruPair]) -> [[Any]] { pairs.map { [$0.key, $0.value, $0.enabled] } }
        return [
            "name": example.name, "description": example.description, "url": example.url, "method": example.method, "mode": example.mode ?? NSNull(),
            "queryParams": pairs(example.queryParams), "pathParams": pairs(example.pathParams), "requestHeaders": pairs(example.requestHeaders),
            "requestBody": example.requestBody.map { [$0.block, $0.text] } ?? NSNull(), "status": example.status ?? NSNull(),
            "statusText": example.statusText ?? NSNull(), "responseHeaders": pairs(example.responseHeaders), "bodyType": example.bodyType ?? NSNull(),
            "body": example.body ?? NSNull(),
        ]
    }

    func testExamplesRead() {
        SharedAnswers.check(
            "api", "example-read", Self.files.map { SharedAnswers.Case(["text": $0], BruFile(parsing: $0).examples.map(Self.model)) })
    }

    func testExamplesWrittenAndAdded() {
        var cases = Self.built.map { input -> SharedAnswers.Case in
            let example = Self.example(input)
            var file = BruFile(parsing: Self.files[0])
            file.addExample(example)
            var empty = BruFile(parsing: Self.files.last!)
            empty.addExample(example)
            return SharedAnswers.Case(
                ["example": input],
                [
                    "text": example.text, "readBack": Self.model(BruExample(parsing: example.text)), "added": file.text, "addedToBare": empty.text,
                ])
        }
        for key in ["plain", "a:b", "q\"k", "with space", "{brace}", ""] {
            cases.append(SharedAnswers.Case(["quoteKey": key], BruExample.quoteKey(key)))
        }
        SharedAnswers.check("api", "example-write", cases)
    }
}
