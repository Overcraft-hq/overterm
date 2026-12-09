import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// Bruno's saved examples, read and written as Bruno writes them, and the
/// mock server a collection's examples make: its routes, which example it
/// chooses, its 404, where it listens and when it stops.
final class BruExampleTests: XCTestCase {
    /// A request with two examples, laid out as bruno-lang's
    /// `example/jsonToBru.js` writes them (blank lines two spaces in).
    static let request = """
        meta {
          name: Get user
          type: http
          seq: 1
        }

        get {
          url: {{baseUrl}}/users/:id?full=1
          body: none
          auth: none
        }

        params:query {
          full: 1
        }

        params:path {
          id: 7
        }

        docs {
          One user.
        }

        example {
          name: Found
          description: The usual one
          \("")
          request: {
            url: {{baseUrl}}/users/:id?full=1
            method: get
          \("")
            params:query: {
              full: 1
            }
          \("")
            params:path: {
              id: 7
            }
          }
          \("")
          response: {
            headers: {
              Content-Type: application/json
              "X-Trace Id": abc
            }
          \("")
            status: {
              code: 200
              text: OK
            }
          \("")
            body: {
              type: json
              content: '''
                {
                  "id": 7,
                  "name": "Ada"
                }
              '''
            }
          }
        }

        example {
          name: Missing
          description: '''
            No such user.
            mock-match: query
            mock-delay: 120ms
          '''
          \("")
          request: {
            url: {{baseUrl}}/users/:id?full=0
            method: get
          \("")
            params:query: {
              full: 0
            }
          }
          \("")
          response: {
            headers: {
              Content-Type: application/json
            }
          \("")
            status: {
              code: 404
              text: Not Found
            }
          \("")
            body: {
              type: json
              content: '''
                {"error": "not found"}
              '''
            }
          }
        }

        """

    func testExamplesAreReadAsBrunoWritesThem() throws {
        let file = BruFile(parsing: Self.request)
        XCTAssertEqual(file.text, Self.request, "read and written back, byte for byte")
        let examples = file.examples
        XCTAssertEqual(examples.map(\.name), ["Found", "Missing"])
        let found = examples[0]
        XCTAssertEqual(found.description, "The usual one")
        XCTAssertEqual(found.url, "{{baseUrl}}/users/:id?full=1")
        XCTAssertEqual(found.method, "get")
        XCTAssertEqual(found.queryParams, [BruPair(key: "full", value: "1")])
        XCTAssertEqual(found.pathParams, [BruPair(key: "id", value: "7")])
        XCTAssertEqual(found.status, 200)
        XCTAssertEqual(found.statusText, "OK")
        XCTAssertEqual(found.responseHeaders, [BruPair(key: "Content-Type", value: "application/json"), BruPair(key: "X-Trace Id", value: "abc")])
        XCTAssertEqual(found.bodyType, "json")
        XCTAssertEqual(found.body, "{\n  \"id\": 7,\n  \"name\": \"Ada\"\n}")
        let missing = examples[1]
        XCTAssertEqual(missing.description, "No such user.\nmock-match: query\nmock-delay: 120ms")
        XCTAssertEqual(missing.status, 404)
        XCTAssertEqual(missing.body, "{\"error\": \"not found\"}")
        // The request's own blocks are still read as before.
        XCTAssertEqual(file.url, "{{baseUrl}}/users/:id?full=1")
        XCTAssertEqual(file.docs, "One user.")
    }

    func testAnExampleWrittenReadsBackTheSame() {
        let example = BruExample(
            name: "Created", description: "Two lines\nmock-match: body", url: "{{baseUrl}}/users", method: "post", mode: "json",
            queryParams: [BruPair(key: "dry", value: "1", enabled: false)], requestHeaders: [BruPair(key: "X-Key", value: "{{key}}")],
            requestBody: BruExample.RequestBody(block: "body:json", text: "{\n  \"name\": \"Ada\"\n}"), status: 201, statusText: "Created",
            responseHeaders: [BruPair(key: "Content-Type", value: "application/json")], bodyType: "json", body: "{\n  \"id\": 8\n}")
        XCTAssertEqual(BruExample(parsing: example.text), example)
        // Inside a file, as Bruno's writer indents it.
        var file = BruFile.newRequest(name: "Create", method: "post", url: "{{baseUrl}}/users", seq: 1)
        file.addExample(example)
        XCTAssertEqual(BruFile(parsing: file.text).examples, [example])
        XCTAssertTrue(file.text.contains("\nexample {\n  name: Created\n"), file.text)
        XCTAssertTrue(file.text.contains("\n      content: '''\n        {\n          \"id\": 8\n        }\n      '''\n"), file.text)
    }

    /// Save as Example changes only that: the file's bytes before it are
    /// kept, and the block comes after the last example.
    func testAddingAnExampleWritesOnlyThatBlock() {
        var file = BruFile(parsing: Self.request)
        let added = BruExample(name: "Teapot", url: "{{baseUrl}}/users/:id", status: 418, statusText: "I'm a teapot", bodyType: "text", body: "short")
        file.addExample(added)
        XCTAssertTrue(file.text.hasPrefix(Self.request), "every byte before it kept")
        XCTAssertEqual(String(file.text.dropFirst(Self.request.count)), "\n" + added.block.written)
        XCTAssertEqual(BruFile(parsing: file.text).examples.map(\.name), ["Found", "Missing", "Teapot"])

        // A file with none: after docs, a blank line apart.
        let plain = "meta {\n  name: A\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/a\n  body: none\n  auth: none\n}\n\ndocs {\n  A.\n}\n"
        var first = BruFile(parsing: plain)
        first.addExample(added)
        XCTAssertEqual(first.text, plain + "\n" + added.block.written)
    }

    /// The request model's edit is the buffer's: one `onEdit` with the new
    /// text, nothing but the block added.
    @MainActor
    func testSaveAsExampleIsAnEditToTheBuffer() {
        let model = APIRequestModel(url: URL(fileURLWithPath: "/tmp/Get user.bru"), text: Self.request, workspace: nil)
        var edits: [String] = []
        model.onEdit = { edits.append($0) }
        let response = APIResponse(
            status: 200,
            headers: [
                .init(name: "Content-Type", value: "application/json"), .init(name: "Set-Cookie", value: "session=s3cret"), .init(name: "Date", value: "x"),
            ],
            body: Data(#"{"id":7}"#.utf8), duration: 3)
        let name = APIRequestModel.exampleName("200 OK", in: model.file)
        XCTAssertEqual(name, "200 OK")
        let example = APIRequestModel.example(named: name, file: model.file, response: response)
        XCTAssertEqual(example.url, "{{baseUrl}}/users/:id?full=1", "the request as written, its variables unresolved")
        XCTAssertEqual(example.responseHeaders.map(\.key), ["Content-Type"], "no cookie the server set, no Date")
        XCTAssertEqual(example.bodyType, "json")
        model.addExample(example)
        XCTAssertEqual(edits.count, 1)
        XCTAssertEqual(edits.first, Self.request + "\n" + example.block.written)
        XCTAssertEqual(APIRequestModel.exampleName("200 OK", in: model.file), "200 OK 2")
    }
}

final class APIMockTests: XCTestCase {
    private func route(_ method: String, _ url: String, _ examples: [APIMock.Example] = [APIMock.Example(name: "ok", status: 200)]) -> APIMock.Route {
        APIMock.Route(method: method, path: APIMock.path(of: url), name: "\(method) \(url)", examples: examples)
    }

    func testAPathIsTheURLWithoutItsServerAndQuery() {
        XCTAssertEqual(APIMock.path(of: "{{baseUrl}}/users/:id?full=1"), "/users/:id")
        XCTAssertEqual(APIMock.path(of: "https://api.example.com/v1/users/{{id}}/"), "/v1/users/{{id}}")
        XCTAssertEqual(APIMock.path(of: "{{host}}:{{port}}/orders#top"), "/orders")
        XCTAssertEqual(APIMock.path(of: "{{baseUrl}}"), "/")
        XCTAssertEqual(APIMock.path(of: "http://localhost:3000"), "/")
    }

    func testRoutesMatchByMethodAndPathParamsAsWildcards() {
        let routes = [
            route("GET", "{{baseUrl}}/users/:id"), route("GET", "{{baseUrl}}/users/me"), route("POST", "{{baseUrl}}/users"),
            route("GET", "{{baseUrl}}/orders/{{orderId}}/items/{id}"),
        ]
        XCTAssertEqual(APIMock.matching(routes, method: "get", path: "/users/7").map(\.path), ["/users/:id"])
        XCTAssertEqual(APIMock.matching(routes, method: "GET", path: "/users/me").map(\.path), ["/users/me", "/users/:id"], "the literal first")
        XCTAssertEqual(APIMock.matching(routes, method: "GET", path: "/orders/9/items/3").count, 1)
        XCTAssertTrue(APIMock.matching(routes, method: "DELETE", path: "/users/7").isEmpty, "the method too")
        XCTAssertTrue(APIMock.matching(routes, method: "GET", path: "/users/7/extra").isEmpty, "as many segments")
        XCTAssertEqual(APIMock.matching(routes, method: "POST", path: "/users/").count, 1, "a trailing slash aside")
        XCTAssertEqual(APIMock.matching(routes, method: "GET", path: "/users/a%20b").count, 1)
    }

    private let examples = [
        APIMock.Example(name: "Found", status: 200, body: Data("found".utf8)),
        APIMock.Example(name: "Missing", status: 404, body: Data("missing".utf8)),
        APIMock.Example(
            name: "Full", status: 200, body: Data("full".utf8), hints: APIMock.Hints(description: "mock-match: query"), query: [BruPair(key: "full", value: "1")]
        ),
    ]

    private func pick(_ target: String = "/x", _ headers: [(name: String, value: String)] = []) -> (String?, String) {
        let (example, reason) = APIMock.choose(examples, for: APIMock.Request(method: "GET", target: target, headers: headers))
        return (example?.name, reason)
    }

    func testChoosingAmongExamples() {
        XCTAssertEqual(pick().0, "Found", "the first success when nothing says otherwise")
        XCTAssertTrue(pick().1.contains("first success"), pick().1)
        XCTAssertEqual(pick("/x", [("X-Mock-Example", "missing")]).0, "Missing", "named, case aside")
        XCTAssertEqual(pick("/x", [("Prefer", "example=Missing")]).0, "Missing")
        XCTAssertEqual(pick("/x", [("Prefer", "code=404")]).0, "Missing", "by its status")
        XCTAssertEqual(pick("/x", [("X-Mock-Status", "404")]).0, "Missing")
        XCTAssertNil(pick("/x", [("X-Mock-Example", "Nope")]).0, "a name it hasn't is said, not guessed")
        XCTAssertNil(pick("/x", [("X-Mock-Status", "500")]).0)
        XCTAssertEqual(pick("/x?full=1").0, "Full", "its conditions met, the most specific")
        XCTAssertEqual(pick("/x?full=2").0, "Found", "an unmet condition leaves it out")
    }

    func testHintsComeFromTheDescription() {
        let hints = APIMock.Hints(description: "Slow one.\nmock-match: headers, body\nmock-delay: 250 ms")
        XCTAssertEqual(hints, APIMock.Hints(matchHeaders: true, matchBody: true, delay: 250))
        XCTAssertEqual(APIMock.Hints(description: "mock-delay: 999999").delay, 30_000, "capped")
        XCTAssertEqual(APIMock.Hints(description: "nothing here"), APIMock.Hints())
    }

    func testMatchingOnHeadersAndBody() {
        let example = APIMock.Example(
            name: "x", status: 200, hints: APIMock.Hints(matchHeaders: true, matchBody: true), requestHeaders: [BruPair(key: "X-Key", value: "{{key}}"), BruPair(key: "Accept", value: "text/csv")],
            requestBody: "{\"a\": 1, \"b\": [2]}")
        let good = APIMock.Request(method: "POST", target: "/", headers: [("x-key", "anything"), ("accept", "text/csv")], body: Data(#"{"b":[2],"a":1}"#.utf8))
        XCTAssertTrue(APIMock.meets(example, good), "a variable any value, JSON compared as JSON")
        var wrong = good
        wrong.body = Data(#"{"a":2}"#.utf8)
        XCTAssertFalse(APIMock.meets(example, wrong))
        wrong = good
        wrong.headers = [("x-key", "k")]
        XCTAssertFalse(APIMock.meets(example, wrong))
    }

    func testAnUnmatchedRequestGetsTheNearestRoutes() throws {
        let routes = [route("GET", "{{baseUrl}}/users/:id"), route("GET", "{{baseUrl}}/orders"), route("POST", "{{baseUrl}}/users"), route("GET", "{{baseUrl}}/health")]
        let answer = APIMock.answer(APIMock.Request(method: "GET", target: "/user/7"), routes: routes)
        XCTAssertEqual(answer.status, 404)
        XCTAssertNil(answer.route)
        XCTAssertTrue(String(decoding: answer.body, as: UTF8.self).contains("\"/users/:id\""), "paths written as they read, no \\/")
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: answer.body) as? [String: Any])
        let nearest = try XCTUnwrap(body["nearest"] as? [[String: String]])
        XCTAssertEqual(nearest.count, 3)
        XCTAssertEqual(nearest.first?["path"], "/users/:id")
        XCTAssertEqual(nearest.first?["method"], "GET")
        XCTAssertEqual(body["error"] as? String, "No mock route for GET /user/7.")
    }

    func testARouteWithoutExamplesSaysSo() throws {
        let answer = APIMock.answer(APIMock.Request(method: "GET", target: "/orders"), routes: [route("GET", "{{baseUrl}}/orders", [])])
        XCTAssertEqual(answer.status, 501)
        XCTAssertEqual(answer.route, "GET /orders")
        XCTAssertTrue(String(decoding: answer.body, as: UTF8.self).contains("Save as Example"))
    }

    func testTheAnswerSaysWhichExample() {
        let routes = [route("GET", "{{baseUrl}}/users/:id", examples)]
        let answer = APIMock.answer(APIMock.Request(method: "GET", target: "/users/7", headers: [("Prefer", "code=404")]), routes: routes)
        XCTAssertEqual(answer.status, 404)
        XCTAssertEqual(answer.example, "Missing")
        XCTAssertTrue(answer.headers.contains { $0.name == "X-Mock-Example" && $0.value == "Missing" })
        let head = APIMock.answer(APIMock.Request(method: "HEAD", target: "/users/7"), routes: routes)
        XCTAssertEqual(head.status, 200, "HEAD as GET")
        XCTAssertTrue(head.body.isEmpty)
    }

    func testOpenAPIRoutesFromExamplesAndSchemas() throws {
        let document: [String: Any] = [
            "openapi": "3.0.0", "servers": [["url": "https://api.example.com/v2"]],
            "paths": [
                "/pets/{petId}": [
                    "get": [
                        "summary": "Get pet",
                        "responses": [
                            "200": ["content": ["application/json": ["example": ["id": 1, "name": "Rex"]]]],
                            "404": ["content": ["application/json": ["examples": ["gone": ["value": ["error": "gone"]]]]]],
                        ],
                    ]
                ],
                "/pets": [
                    "post": [
                        "responses": [
                            "201": [
                                "content": ["application/json": ["schema": ["type": "object", "properties": ["id": ["type": "integer"]]]]]
                            ]
                        ]
                    ]
                ],
            ],
        ]
        let routes = APIMock.routes(openAPI: document)
        XCTAssertEqual(routes.map(\.title).sorted(), ["GET /v2/pets/:petId", "POST /v2/pets"])
        let get = try XCTUnwrap(routes.first { $0.method == "GET" })
        XCTAssertEqual(get.examples.map(\.name), ["200", "gone"])
        XCTAssertEqual(get.examples.map(\.source), [.openAPI, .openAPI])
        let made = try XCTUnwrap(routes.first { $0.method == "POST" }?.examples.first)
        XCTAssertEqual(made.source, .schema)
        XCTAssertEqual(made.status, 201)
        XCTAssertEqual(try JSONSerialization.jsonObject(with: made.body) as? [String: Int], ["id": 0])
    }
}

/// The server itself, and the window's API client that runs it.
@MainActor
final class APIMockServerTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("mock-\(UUID().uuidString)", isDirectory: true)
        let api = dir.appendingPathComponent("api", isDirectory: true)
        try FileManager.default.createDirectory(at: api.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try #"{"version":"1","name":"Shop"}"#.write(to: api.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try "vars {\n  baseUrl: https://shop.example.com\n}\n".write(
            to: api.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        try BruExampleTests.request.write(to: api.appendingPathComponent("Get user.bru"), atomically: true, encoding: .utf8)
        try BruFile.newRequest(name: "Orders", url: "{{baseUrl}}/orders", seq: 2).text.write(
            to: api.appendingPathComponent("Orders.bru"), atomically: true, encoding: .utf8)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func get(_ url: String, headers: [String: String] = [:]) async throws -> (Int, String, [AnyHashable: Any]) {
        var request = URLRequest(url: URL(string: url)!, timeoutInterval: 10)
        for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
        let (data, response) = try await URLSession(configuration: .ephemeral).data(for: request)
        let http = response as! HTTPURLResponse
        return (http.statusCode, String(decoding: data, as: UTF8.self), http.allHeaderFields)
    }

    func testItListensOnLoopbackOnlyAndAnswersFromExamples() async throws {
        let server = APIMockServer(routes: [
            APIMock.Route(
                method: "GET", path: "/hello", name: "Hello",
                examples: [APIMock.Example(name: "hi", status: 200, headers: [(name: "Content-Type", value: "text/plain")], body: Data("hi".utf8))])
        ])
        let port = try server.start()
        defer { server.stop() }
        XCTAssertGreaterThan(port, 0, "a port of the system's")
        XCTAssertEqual(server.boundAddress, "127.0.0.1", "never 0.0.0.0")
        let (status, body, headers) = try await get("http://127.0.0.1:\(port)/hello")
        XCTAssertEqual(status, 200)
        XCTAssertEqual(body, "hi")
        XCTAssertEqual(headers["X-Mock-Example"] as? String, "hi")
        let (missing, text, _) = try await get("http://127.0.0.1:\(port)/hullo")
        XCTAssertEqual(missing, 404)
        XCTAssertTrue(text.contains("/hello"), "the nearest route named: \(text)")
        XCTAssertEqual(server.log.map(\.status), [200, 404])
        XCTAssertEqual(server.log.first?.example, "hi")
    }

    func testADelayIsWaited() async throws {
        let server = APIMockServer(routes: [
            APIMock.Route(method: "GET", path: "/slow", name: "Slow", examples: [APIMock.Example(name: "s", status: 200, hints: APIMock.Hints(delay: 300))])
        ])
        let port = try server.start()
        defer { server.stop() }
        let started = Date()
        _ = try await get("http://127.0.0.1:\(port)/slow")
        XCTAssertGreaterThanOrEqual(Date().timeIntervalSince(started), 0.28)
    }

    func testStoppedItRefusesAndIsForgotten() async throws {
        let server = APIMockServer(routes: [])
        let port = try server.start()
        XCTAssertGreaterThan(APIMockServer.running, 0)
        server.stop()
        XCTAssertFalse(server.isRunning)
        XCTAssertEqual(server.port, 0)
        do {
            _ = try await get("http://127.0.0.1:\(port)/")
            XCTFail("a stopped mock answers nothing")
        } catch {}
    }

    private func workspace() -> APIWorkspace {
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.overrides = APIEnvironmentOverrides(url: dir.appendingPathComponent("overrides.json"))
        workspace.setRoot(dir)
        workspace.loadNow()
        return workspace
    }

    /// Start Mock Server on a collection: its examples served; Use Mock
    /// points {{baseUrl}} at it for the session, the file untouched; closing
    /// the window (stopAllMocks) stops it and gives the value back.
    func testACollectionsMockAndUseMock() async throws {
        let workspace = workspace()
        let collection = try XCTUnwrap(workspace.collection)
        let session = try await workspace.startMock(collection)
        XCTAssertTrue(workspace.mock(for: collection) === session)
        XCTAssertEqual(session.servedRoutes, 1)
        XCTAssertEqual(session.routes.count, 2)

        let (status, body, found) = try await get(session.url + "/users/7?full=1")
        XCTAssertEqual(status, 200)
        XCTAssertTrue(body.contains("Ada"), body)
        XCTAssertNil(found["X-Trace Id"], "a header HTTP can't carry left out, the answer still sent")
        XCTAssertEqual(found["Content-Type"] as? String, "application/json")
        let (missing, _, headers) = try await get(session.url + "/users/7?full=0")
        XCTAssertEqual(missing, 404, "Missing's mock-match: query is met")
        XCTAssertEqual(headers["X-Mock-Example"] as? String, "Missing")
        let (none, text, _) = try await get(session.url + "/orders")
        XCTAssertEqual(none, 501, text)

        XCTAssertEqual(session.variable, "baseUrl")
        XCTAssertEqual(APIWorkspace.mockVariable(for: collection), "baseUrl")
        let envFile = collection.root.appendingPathComponent("environments/Local.bru")
        let before = try Data(contentsOf: envFile)
        workspace.useMock(session, variable: "baseUrl", environment: "Local")
        XCTAssertEqual(workspace.environmentValues(collection, name: "Local")["baseUrl"], session.url)
        XCTAssertEqual(try Data(contentsOf: envFile), before, "nothing written to the environment's file")
        workspace.stopUsingMock(session)
        XCTAssertEqual(workspace.environmentValues(collection, name: "Local")["baseUrl"], "https://shop.example.com")
        workspace.useMock(session, variable: "baseUrl", environment: nil)
        XCTAssertEqual(workspace.runtimeVariables(collection)["baseUrl"], session.url)

        let port = session.port
        workspace.stopAllMocks()
        XCTAssertNil(workspace.mock(for: collection))
        XCTAssertFalse(session.server.isRunning)
        XCTAssertNil(workspace.runtimeVariables(collection)["baseUrl"], "given back when it stops")
        do {
            _ = try await get("http://127.0.0.1:\(port)/users/7")
            XCTFail("stopped with its window")
        } catch {}
    }

    /// An example saved to a file is served once the routes are read again.
    func testRoutesFollowTheFiles() async throws {
        let workspace = workspace()
        let collection = try XCTUnwrap(workspace.collection)
        let session = try await workspace.startMock(collection)
        defer { workspace.stopAllMocks() }
        let orders = collection.root.appendingPathComponent("Orders.bru")
        var file = BruFile(parsing: try String(contentsOf: orders, encoding: .utf8))
        file.addExample(BruExample(name: "Empty", url: "{{baseUrl}}/orders", status: 200, statusText: "OK", bodyType: "json", body: "[]"))
        try file.text.write(to: orders, atomically: true, encoding: .utf8)
        workspace.loadNow()
        let served = await eventually { session.servedRoutes == 2 }
        XCTAssertTrue(served)
        let (status, body, _) = try await get(session.url + "/orders")
        XCTAssertEqual(status, 200)
        XCTAssertEqual(body, "[]")
    }

    private func eventually(_ seconds: Double = 3, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(30))
        }
        return condition()
    }
}
