import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// A mock server's routes and answers (`APIMock`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). A request file's route is made
/// here as `APIMock.routes(in:)` makes it for each file it walks.
final class APIMockAnswerTests: XCTestCase {
    static let files: [(String, String, String)] = [
        (BruExampleTests.request, "Get user", "users/Get user.bru"),
        (
            "meta {\n  name: Create user\n}\n\npost {\n  url: https://api.test/v1/users/\n}"
                + "\n\nexample {\n  name: Created\n  description: '''\n    mock-match: body, headers\n    mock-delay: 250ms\n  '''\n\n  request: {\n    url: x\n    method: post\n\n    headers: {\n      X-Tenant: acme\n      ~X-Off: 1\n    }\n\n    body:json: {\n      {\"name\": \"Ada\", \"age\": 30}\n    }\n  }\n\n  response: {\n    headers: {\n      Location: /users/7\n      ~X-Hidden: 1\n    }\n\n    status: {\n      code: 201\n    }\n\n    body: {\n      type: json\n      content: '''\n        {\"id\": 7}\n      '''\n    }\n  }\n}"
                + "\n\nexample {\n  name: Any tenant\n  description: mock-match: headers\n\n  request: {\n    url: x\n    method: post\n\n    headers: {\n      X-Tenant: {{tenant}}\n    }\n  }\n\n  response: {\n    headers: {\n    }\n\n    status: {\n      code: 202\n    }\n  }\n}"
                + "\n\nexample {\n  name: Bad\n  description: mock-delay: 99999\n\n  request: {\n    url: x\n    method: post\n  }\n\n  response: {\n    headers: {\n      content-type: text/plain\n    }\n\n    status: {\n      code: 400\n    }\n\n    body: {\n      type: text\n      content: '''\n        bad\n      '''\n    }\n  }\n}\n",
            "Create user", "users/Create user.bru"
        ),
        (
            "meta {\n  name: \n}\n\nget {\n  url: {{host}}:{{port}}/files/{id}/raw?x=1\n}\n\nexample {\n  name: \n  response: {\n    body: {\n      type: binary\n      content: '''\n        AAEC/w==\n      '''\n    }\n  }\n}\n",
            "Raw file", "files/Raw file.bru"
        ),
        ("meta {\n  name: Nothing saved\n}\n\ndelete {\n  url: {{baseUrl}}/users/:id\n}\n", "Nothing saved", "users/Nothing saved.bru"),
        (
            "meta {\n  name: Me\n}\n\nget {\n  url: {{baseUrl}}/users/me\n}\n\nexample {\n  name: Me\n  response: {\n    status: {\n      code: 200\n    }\n    body: {\n      type: xml\n      content: '''\n        <me/>\n      '''\n    }\n  }\n}\n",
            "Me", "users/Me.bru"
        ),
        ("grpc {\n  url: grpc://x\n}\n", "Stream", "Stream.bru"),
        ("ws {\n  url: ws://x\n}\n", "Socket", "Socket.bru"),
        ("meta {\n  name: Folder\n}\n", "folder", "folder.bru"),
    ]

    static func route(_ text: String, name: String, relative: String) -> APIMock.Route? {
        let file = BruFile(parsing: text)
        guard file.isRequest, !file.isGRPC, !file.isWebSocket else { return nil }
        return APIMock.Route(
            method: file.method, path: APIMock.path(of: file.url), name: file.name.isEmpty ? name : file.name, file: relative,
            examples: file.examples.map(APIMock.Example.init))
    }

    static let openAPI = #"""
        {"openapi": "3.0.0", "servers": [{"url": "https://api.test/v2/"}],
         "components": {"responses": {"Gone": {"description": "gone", "content": {"text/plain": {"example": "gone"}}}},
                        "schemas": {"Pet": {"type": "object", "properties": {"name": {"type": "string"}}}}},
         "paths": {
           "/pets/{petId}": {"get": {"summary": "Get pet", "responses": {
               "200": {"content": {"application/json": {"examples": {"rex": {"value": {"name": "Rex"}}, "ann": {"$ref": "#/components/examples/missing"}}}}},
               "404": {"content": {"application/json": {"example": null}}},
               "410": {"$ref": "#/components/responses/Gone"},
               "4XX": {"content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/Pet"}}, "text/html": {}}},
               "default": {"description": "oops"}}}},
           "/pets": {"post": {"operationId": "addPet", "responses": {"201": {"content": {"text/plain": {"example": "made"}, "application/xml": {"example": "<x/>"}}}}}},
           "/old": {"get": {"responses": {"200": {"examples": {"text/csv": "a,b", "application/json": {"a": 1}}}, "500": {"schema": {"type": "integer"}}, "x": {}}}}}}
        """#

    static let swagger = #"{"swagger": "2.0", "basePath": "/", "paths": {"/a": {"put": {"responses": {"204": {}}}}}}"#

    static var routes: [APIMock.Route] {
        files.compactMap { route($0.0, name: $0.1, relative: $0.2) } + APIMock.routes(openAPI: APIImport.parseDocument(Data(openAPI.utf8))!)
    }

    static func hex(_ data: Data) -> String { data.map { String(format: "%02x", $0) }.joined() }

    static func example(_ example: APIMock.Example) -> [String: Any] {
        func pairs(_ pairs: [BruPair]) -> [[Any]] { pairs.map { [$0.key, $0.value, $0.enabled] } }
        return [
            "name": example.name, "status": example.status, "headers": example.headers.map { [$0.name, $0.value] }, "body": hex(example.body),
            "source": example.source.rawValue,
            "hints": [example.hints.matchQuery, example.hints.matchHeaders, example.hints.matchBody, example.hints.delay] as [Any],
            "query": pairs(example.query), "requestHeaders": pairs(example.requestHeaders), "requestBody": example.requestBody ?? NSNull(),
        ]
    }

    static func route(_ route: APIMock.Route) -> [String: Any] {
        [
            "method": route.method, "path": route.path, "name": route.name, "file": route.file ?? NSNull(), "title": route.title,
            "segments": route.segments.map { segment -> Any in
                switch segment {
                case .literal(let text): text
                case .wildcard: ["wildcard": true]
                }
            },
            "examples": route.examples.map(example),
        ]
    }

    func testRoutes() {
        var cases = Self.files.map { file in
            SharedAnswers.Case(
                ["text": file.0, "name": file.1, "relative": file.2], Self.route(file.0, name: file.1, relative: file.2).map(Self.route) ?? NSNull())
        }
        for document in [Self.openAPI, Self.swagger, #"{"openapi": "3.0.0"}"#] {
            cases.append(SharedAnswers.Case(["openAPI": document], APIMock.routes(openAPI: APIImport.parseDocument(Data(document.utf8))!).map(Self.route)))
        }
        SharedAnswers.check("api", "mock-routes", cases)
    }

    static let requests: [(String, String, [[String]], String)] = [
        ("GET", "/users/7?full=1", [], ""), ("GET", "/users/7?full=0", [], ""), ("GET", "/users/7", [["X-Mock-Example", "missing"]], ""),
        ("GET", "/users/7", [["Prefer", "example=Found"]], ""), ("GET", "/users/7", [["Prefer", "example=Found, code=404"]], ""),
        ("GET", "/users/7", [["Prefer", "code=404; example=\"Missing\""]], ""), ("GET", "/users/7", [["X-Mock-Status", " 404 "]], ""),
        ("GET", "/users/7", [["X-Mock-Status", "418"]], ""), ("GET", "/users/7", [["X-Mock-Example", "Nope"]], ""), ("HEAD", "/users/7", [], ""),
        ("GET", "/users/me", [], ""), ("get", "/users/me/", [], ""), ("POST", "/v1/users", [["X-Tenant", "acme"]], #"{"age": 30, "name": "Ada"}"#),
        ("POST", "/v1/users", [["x-tenant", "acme"]], #"{"age": 30.0, "name": "Ada"}"#), ("POST", "/v1/users", [["X-Tenant", "other"]], ""),
        ("POST", "/v1/users", [], "  plain  "), ("POST", "/v1/users", [["X-Mock-Status", "400"]], ""), ("DELETE", "/users/9", [], ""),
        ("GET", "/files/abc/raw", [], ""), ("GET", "/files/a%20b/raw", [], ""), ("GET", "/v2/pets/1", [], ""), ("GET", "/v2/pets/1", [["X-Mock-Status", "500"]], ""),
        ("GET", "/v2/pets/1", [["X-Mock-Status", "410"]], ""), ("POST", "/v2/pets", [], ""), ("GET", "/v2/old", [], ""), ("GET", "/user/7", [], ""),
        ("PATCH", "/users/7", [], ""), ("GET", "/", [], ""), ("GET", "/users/7?full=1&full=2&x", [], ""), ("GET", "/users/7?a=%zz", [], ""),
        ("GET", "/users/7?a=b c", [], ""), ("GET", "/users//7", [], ""), ("GET", "/users/%37", [], ""),
    ]

    func testAnswers() {
        let routes = Self.routes
        var cases = Self.requests.map { method, target, headers, body -> SharedAnswers.Case in
            let request = APIMock.Request(method: method, target: target, headers: headers.map { ($0[0], $0[1]) }, body: Data(body.utf8))
            let answer = APIMock.answer(request, routes: routes)
            return SharedAnswers.Case(
                ["method": method, "target": target, "headers": headers, "body": body],
                [
                    "status": answer.status, "headers": answer.headers.map { [$0.name, $0.value] }, "body": String(decoding: answer.body, as: UTF8.self),
                    "delay": answer.delay, "route": answer.route ?? NSNull(), "example": answer.example ?? NSNull(), "reason": answer.reason,
                    "query": request.query.map { [$0.name, $0.value] }, "path": request.path,
                ])
        }
        for url in ["{{baseUrl}}/users/:id?x=1", "https://h.test", "https://h.test/a/b/", "{{host}}:{{port}}/v1", "{{a}}{{b}}/c//", "users", "", "  /x#f  ", "{{x}}"] {
            cases.append(SharedAnswers.Case(["pathOf": url], APIMock.path(of: url)))
        }
        for description in ["mock-match: query", "MOCK-MATCH: header,body\nmock-delay: 40000", "mock-delay: 15 ms", "mock-delay: -3", "x mock-match: query", "mock-match:queryheaders"] {
            let hints = APIMock.Hints(description: description)
            cases.append(SharedAnswers.Case(["hints": description], [hints.matchQuery, hints.matchHeaders, hints.matchBody, hints.delay] as [Any]))
        }
        for type in ["json", "XML", "html", "text", "binary", "other"] {
            cases.append(SharedAnswers.Case(["contentType": type], APIMock.contentType(bodyType: type) ?? NSNull()))
        }
        for (a, b) in [("", "abc"), ("kitten", "sitting"), ("/users/7", "/users/:id"), ("é", "e")] {
            cases.append(SharedAnswers.Case(["distance": [a, b]], APIMock.editDistance(Array(a), Array(b))))
        }
        SharedAnswers.check("api", "mock-answer", cases)
    }
}
