import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// A request file made into what goes out, and sent to a server on this
/// machine that answers with what it got.
final class APIRequestTests: XCTestCase {
    private func file(_ text: String) -> BruFile { BruFile(parsing: text) }

    private func plan(_ text: String, context: APIRequestPlan.Context = .init()) throws -> APIRequestPlan {
        try APIRequestPlan.make(file(text), context: context)
    }

    // MARK: Planning

    func testVariablesPathParamsAndTheQueryMakeTheURL() throws {
        var context = APIRequestPlan.Context()
        context.variables.environment = ["baseUrl": "http://localhost:3000", "id": "7"]
        let made = try plan(
            "get {\n  url: {{baseUrl}}/users/:id/posts?draft=true\n}\n\nparams:path {\n  id: {{id}}\n}\n", context: context)
        XCTAssertEqual(made.url.absoluteString, "http://localhost:3000/users/7/posts?draft=true")
        XCTAssertEqual(made.method, "GET")
    }

    func testAnAddressWithoutASchemeIsHTTPAndSpacesAreEncoded() throws {
        XCTAssertEqual(try plan("get {\n  url: localhost:8080/a b?q=x y\n}\n").url.absoluteString, "http://localhost:8080/a%20b?q=x%20y")
        XCTAssertThrowsError(try plan("get {\n  url: \n}\n"))
    }

    /// The collection's headers, a folder's, the request's: the nearest wins, case aside.
    func testHeadersLayerAndTheNearestWins() throws {
        var context = APIRequestPlan.Context()
        context.collectionFile = file("headers {\n  X-App: overterm\n  Accept: text/plain\n}\n")
        context.folderFiles = [file("headers {\n  accept: application/xml\n  X-Folder: 1\n}\n")]
        let made = try plan("get {\n  url: http://x\n}\n\nheaders {\n  ACCEPT: application/json\n  ~X-Off: 1\n}\n", context: context)
        XCTAssertEqual(made.headers.map(\.name), ["X-App", "X-Folder", "ACCEPT"])
        XCTAssertEqual(made.header("accept"), "application/json")
        XCTAssertNil(made.header("X-Off"))
    }

    func testAuthIsTheRequestsOrInheritedFromTheNearestFolderThenTheCollection() throws {
        var context = APIRequestPlan.Context()
        context.variables.environment = ["token": "abc"]
        context.collectionFile = file("auth {\n  mode: basic\n}\n\nauth:basic {\n  username: u\n  password: p\n}\n")
        let inherit = "get {\n  url: http://x\n  auth: inherit\n}\n"
        XCTAssertEqual(try plan(inherit, context: context).header("Authorization"), "Basic dTpw")
        context.folderFiles = [
            file("auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{token}}\n}\n"), file("auth {\n  mode: inherit\n}\n"),
        ]
        XCTAssertEqual(try plan(inherit, context: context).header("Authorization"), "Bearer abc")
        let own = "get {\n  url: http://x\n  auth: apikey\n}\n\nauth:apikey {\n  key: api_key\n  value: k\n  placement: queryparams\n}\n"
        let keyed = try plan(own, context: context)
        XCTAssertEqual(keyed.url.absoluteString, "http://x?api_key=k")
        XCTAssertNil(keyed.header("Authorization"))
        XCTAssertNil(try plan("get {\n  url: http://x\n  auth: none\n}\n", context: context).header("Authorization"))
        XCTAssertNil(try plan("get {\n  url: http://x\n  auth: awsv4\n}\n").header("Authorization"), "AWS Sig v4 with no key: left unsigned")
        XCTAssertThrowsError(try plan("get {\n  url: http://x\n  auth: digest\n}\n")) { error in
            XCTAssertEqual(error as? APIRequestPlan.Problem, .unsupportedAuth("Digest Auth"))
        }
    }

    /// API-G4: AWS Sig v4 signs the request as it goes — the same each
    /// time at the same moment, so Copy as cURL is what Send sends.
    func testAWSSigV4SignsTheRequestAsItGoes() throws {
        var context = APIRequestPlan.Context()
        context.variables.environment = ["secret": "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"]
        context.signedAt = Date(timeIntervalSince1970: 1_700_000_000)
        let text = """
            post {
              url: https://abc.execute-api.eu-west-1.amazonaws.com/prod/a%20b?x=1
              body: json
              auth: awsv4
            }

            body:json {
              {"n": 1}
            }

            auth:awsv4 {
              accessKeyId: AKIDEXAMPLE
              secretAccessKey: {{secret}}
              sessionToken: tok
              service: execute-api
              region: eu-west-1
              profileName:
            }

            """
        let made = try plan(text, context: context)
        let authorization = try XCTUnwrap(made.header("Authorization"))
        XCTAssertTrue(authorization.hasPrefix("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20231114/eu-west-1/execute-api/aws4_request, "), authorization)
        XCTAssertTrue(authorization.contains("SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date;x-amz-security-token,"), authorization)
        XCTAssertEqual(made.header("x-amz-date"), "20231114T221320Z")
        XCTAssertEqual(made.header("x-amz-security-token"), "tok")
        XCTAssertEqual(made.header("x-amz-content-sha256"), S3Signer.sha256(Data(#"{"n": 1}"#.utf8)))
        XCTAssertEqual(try plan(text, context: context).header("Authorization"), authorization, "the same moment, the same signature")
        XCTAssertFalse(authorization.contains("wJalr"), "the secret signs, it isn't sent")
        // Every service but S3 signs the path encoded twice.
        let url = try XCTUnwrap(URL(string: "https://x/prod/a%20b"))
        XCTAssertEqual(S3Signer.canonicalPath(url, encodedTwice: true), "/prod/a%2520b")
        XCTAssertEqual(S3Signer.canonicalPath(url), "/prod/a%20b")
        // A profile isn't read from ~/.aws.
        XCTAssertThrowsError(try plan("get {\n  url: http://x\n  auth: awsv4\n}\n\nauth:awsv4 {\n  profileName: work\n}\n")) { error in
            XCTAssertEqual(error as? APIRequestPlan.Problem, .awsProfile("work"))
        }
    }

    func testAJSONBodyIsFilledInAndGetsItsContentType() throws {
        var context = APIRequestPlan.Context()
        context.variables.environment = ["name": "Ada"]
        let made = try plan("post {\n  url: http://x\n  body: json\n}\n\nbody:json {\n  {\"name\": \"{{name}}\"}\n}\n", context: context)
        XCTAssertEqual(made.body.map { String(decoding: $0, as: UTF8.self) }, "{\"name\": \"Ada\"}")
        XCTAssertEqual(made.header("Content-Type"), "application/json")
        let typed = try plan(
            "post {\n  url: http://x\n  body: json\n}\n\nheaders {\n  content-type: application/vnd.api+json\n}\n\nbody:json {\n  {}\n}\n")
        XCTAssertEqual(typed.headers.filter { $0.name.lowercased() == "content-type" }.map(\.value), ["application/vnd.api+json"])
    }

    func testAFormIsURLEncodedTheWayBrunoEncodesIt() throws {
        let made = try plan(
            "post {\n  url: http://x\n  body: formUrlEncoded\n}\n\nbody:form-urlencoded {\n  q: a b&c\n  ~off: 1\n  n: é\n}\n")
        XCTAssertEqual(made.body.map { String(decoding: $0, as: UTF8.self) }, "q=a%20b%26c&n=%C3%A9")
        XCTAssertEqual(made.header("Content-Type"), "application/x-www-form-urlencoded")
    }

    func testGraphQLIsAJSONQueryWithItsVariables() throws {
        let made = try plan(
            "post {\n  url: http://x/graphql\n  body: graphql\n}\n\nbody:graphql {\n  query { me { id } }\n}\n\nbody:graphql:vars {\n  {\"a\": 1}\n}\n")
        let json = try XCTUnwrap(try JSONSerialization.jsonObject(with: XCTUnwrap(made.body)) as? [String: Any])
        XCTAssertEqual(json["query"] as? String, "query { me { id } }")
        XCTAssertEqual((json["variables"] as? [String: Int])?["a"], 1)
        XCTAssertThrowsError(
            try plan("post {\n  url: http://x\n  body: graphql\n}\n\nbody:graphql {\n  q\n}\n\nbody:graphql:vars {\n  {nope\n}\n"))
    }

    func testAMultipartFormCarriesFieldsAndFilesFromTheCollection() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("multipart-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("hello".utf8).write(to: root.appendingPathComponent("note.txt"))
        var context = APIRequestPlan.Context()
        context.collectionRoot = root
        let made = try plan(
            "post {\n  url: http://x\n  body: multipartForm\n}\n\nbody:multipart-form {\n  title: Hi\n  doc: @file(note.txt)\n  meta: {} @contentType(application/json)\n}\n",
            context: context)
        let type = try XCTUnwrap(made.header("Content-Type"))
        XCTAssertTrue(type.hasPrefix("multipart/form-data; boundary="))
        let body = String(decoding: try XCTUnwrap(made.body), as: UTF8.self)
        XCTAssertTrue(body.contains("name=\"title\"\r\n\r\nHi\r\n"))
        XCTAssertTrue(body.contains("name=\"doc\"; filename=\"note.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n"))
        XCTAssertTrue(body.contains("name=\"meta\"\r\nContent-Type: application/json\r\n\r\n{}\r\n"))
        XCTAssertTrue(body.hasSuffix("--\(type.components(separatedBy: "boundary=")[1])--\r\n"))
        XCTAssertThrowsError(
            try plan("post {\n  url: http://x\n  body: multipartForm\n}\n\nbody:multipart-form {\n  f: @file(gone.bin)\n}\n", context: context))
    }

    func testTheURLIsWorkedOutWithoutReadingTheBodysFiles() throws {
        var context = APIRequestPlan.Context()
        context.collectionRoot = FileManager.default.temporaryDirectory.appendingPathComponent("no-such-\(UUID().uuidString)")
        context.variables.environment = ["host": "api.example.com", "key": "k"]
        // A multipart body naming a file that isn't there: make refuses it,
        // the address bar's URL is still worked out — nothing was read.
        let multipart = file(
            "post {\n  url: https://{{host}}/up\n  body: multipartForm\n  auth: apikey\n}\n\nauth:apikey {\n  key: api_key\n  value: {{key}}\n  placement: queryparams\n}\n\nbody:multipart-form {\n  f: @file(gone.bin)\n}\n"
        )
        XCTAssertThrowsError(try APIRequestPlan.make(multipart, context: context))
        XCTAssertEqual(APIRequestPlan.url(multipart, context: context)?.absoluteString, "https://api.example.com/up?api_key=k")
        let fileBody = file("post {\n  url: {{host}}/x\n  body: file\n}\n\nbody:file {\n  file: @file(gone.bin)\n}\n")
        XCTAssertEqual(APIRequestPlan.url(fileBody, context: context)?.absoluteString, "http://api.example.com/x")
        XCTAssertNil(APIRequestPlan.url(file("get {\n  url: \n}\n"), context: context))
    }

    func testRequestAndFolderVariablesAreLayered() throws {
        var context = APIRequestPlan.Context()
        context.collectionFile = file("vars:pre-request {\n  host: collection\n  path: c\n}\n")
        context.folderFiles = [file("vars:pre-request {\n  path: folder\n}\n")]
        context.variables.environment = ["host": "env"]
        let made = try plan("get {\n  url: http://{{host}}/{{path}}/{{leaf}}\n}\n\nvars:pre-request {\n  leaf: request\n}\n", context: context)
        XCTAssertEqual(made.url.absoluteString, "http://env/folder/request")
    }

    func testUnresolvedVariablesAreNamed() throws {
        XCTAssertEqual(try plan("get {\n  url: http://x/{{id}}\n}\n\nheaders {\n  a: {{token}}\n}\n").unresolved, ["id", "token"])
    }

    func testCurlSaysWhatSendWould() throws {
        let made = try plan("post {\n  url: http://x/a\n  body: json\n}\n\nheaders {\n  X-Q: it's\n}\n\nbody:json {\n  {\"a\":1}\n}\n")
        XCTAssertEqual(
            made.curl,
            "curl -X POST 'http://x/a' \\\n  -H 'X-Q: it'\\''s' \\\n  -H 'Content-Type: application/json' \\\n  --data-raw '{\"a\":1}'")
    }

    /// Only the whitespace changes: keys stay in the server's order, and
    /// what is inside strings — braces, escapes, unicode — stays as sent.
    func testJSONIsIndentedWithoutBeingReEncoded() {
        let sent = #"{"z":1,"a":{"b":[1,2,{}],"c":[]},"s":"a{b}[c],d:\"e\" \u00e9","t":true}"#
        XCTAssertEqual(
            APIResponse.indentJSON(sent),
            """
            {
              "z": 1,
              "a": {
                "b": [
                  1,
                  2,
                  {}
                ],
                "c": []
              },
              "s": "a{b}[c],d:\\"e\\" \\u00e9",
              "t": true
            }
            """)
        XCTAssertEqual(APIResponse.indentJSON("[]"), "[]")
        XCTAssertEqual(APIResponse.indentJSON(" 42 "), "42")
    }

    /// A body is formatted once, when it is set — and a huge one is cut
    /// for the pane, the whole kept for Copy.
    func testABodyIsFormattedWhenSetAndAHugeOneCutForThePane() {
        var response = APIResponse(status: 200, headers: [], body: Data(#"{"a":1}"#.utf8), duration: 1)
        XCTAssertTrue(response.isJSON)
        XCTAssertEqual(response.display, "{\n  \"a\": 1\n}")
        response.body = Data("plain".utf8)
        XCTAssertFalse(response.isJSON)
        XCTAssertEqual(response.display, "plain")
        let huge = Data(repeating: UInt8(ascii: "x"), count: APIResponse.displayLimit + 10)
        let big = APIResponse(status: 200, headers: [], body: huge, duration: 1)
        XCTAssertLessThan(big.display.utf8.count, APIResponse.displayLimit + 200)
        XCTAssertTrue(big.display.hasSuffix("Copy takes the whole body."))
        XCTAssertEqual(big.prettyText.utf8.count, huge.count)
    }

    /// What the pane shows a body as (API-U6): by the media type, else by its
    /// first bytes — never a binary body decoded as text.
    func testABodysKindComesFromItsTypeElseItsBytes() {
        func kind(_ type: String, _ bytes: [UInt8]) -> APIResponse.BodyKind {
            APIResponse(status: 200, headers: type.isEmpty ? [] : [.init(name: "Content-Type", value: type)], body: Data(bytes), duration: 1)
                .bodyKind
        }
        let png: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D]
        XCTAssertEqual(kind("image/png", png), .image)
        XCTAssertEqual(kind("", png), .image, "a PNG without a type, by its bytes")
        XCTAssertEqual(kind("application/octet-stream", Array("%PDF-1.7\n".utf8)), .pdf)
        XCTAssertEqual(kind("application/pdf; charset=binary", [1, 2]), .pdf)
        XCTAssertEqual(kind("application/json; charset=utf-8", Array(#"{"a":1}"#.utf8)), .text)
        XCTAssertEqual(kind("image/svg+xml", Array("<svg/>".utf8)), .text, "an SVG is XML")
        XCTAssertEqual(kind("application/octet-stream", [0x00, 0xFF, 0x10, 0x00]), .binary)
        XCTAssertEqual(kind("", Array("plain words".utf8)), .text)
        XCTAssertEqual(kind("", [0xC3, 0x28, 0x41]), .binary, "not UTF-8")
        XCTAssertEqual(kind("application/zip", []), .text, "nothing to show is no binary")
        // A multi-byte character cut by the 8 KB look is still text.
        let long = Array(String(repeating: "€", count: 4000).utf8)
        XCTAssertEqual(kind("", long), .text)
    }

    /// Save Body As… offers the server's name, the URL's, or the type's
    /// extension; a path in Content-Disposition never names a folder.
    func testSaveBodyAsOffersANameAndWritesTheBytes() throws {
        func response(_ headers: [APIResponse.Header], url: String? = nil, body: Data = Data([0, 1, 2])) -> APIResponse {
            APIResponse(status: 200, headers: headers, body: body, duration: 1, url: url.flatMap(URL.init(string:)))
        }
        XCTAssertEqual(
            response([.init(name: "Content-Disposition", value: #"attachment; filename="../../report.pdf""#)]).suggestedFileName, "report.pdf")
        XCTAssertEqual(response([], url: "http://x/files/logo.png").suggestedFileName, "logo.png")
        XCTAssertEqual(response([.init(name: "Content-Type", value: "image/png")], url: "http://x/logo").suggestedFileName, "response.png")
        XCTAssertEqual(response([], url: "http://x/").suggestedFileName, "response.bin")
        XCTAssertNil(APIResponse.dispositionFileName("inline"))

        // The bytes as they came, not the indented text the pane shows.
        let json = Data(#"{"a":1}"#.utf8)
        let shown = response([.init(name: "Content-Type", value: "application/json")], body: json)
        XCTAssertNotEqual(Data(shown.display.utf8), json)
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let target = folder.appendingPathComponent("body.json")
        try shown.writeBody(to: target)
        XCTAssertEqual(try Data(contentsOf: target), json)
    }

    /// A param's value holding & or # stays one param, both ways round.
    func testQueryDelimitersInAParamStayInIt() {
        let url = APIRequestModel.url("{{base}}/s#top", withQuery: [BruPair(key: "q", value: "a&b#c"), BruPair(key: "k=1", value: "")])
        XCTAssertEqual(url, "{{base}}/s?q=a%26b%23c&k%3D1=#top")
        XCTAssertEqual(APIRequestModel.queryPairs(of: url), [BruPair(key: "q", value: "a&b#c"), BruPair(key: "k=1", value: "")])
        XCTAssertEqual(APIRequestModel.queryPairs(of: "http://x/?a=1&b=%2F"), [BruPair(key: "a", value: "1"), BruPair(key: "b", value: "%2F")])
    }

    // MARK: Sending

    private var server: E2EEchoServer!

    override func setUpWithError() throws {
        server = E2EEchoServer()
        try server.start()
    }

    override func tearDown() {
        server.stop()
    }

    private func echo(_ response: APIResponse) throws -> [String: Any] {
        try XCTUnwrap(response.json as? [String: Any])
    }

    func testARequestReachesTheServerAsPlanned() async throws {
        var context = APIRequestPlan.Context()
        context.variables.environment = ["base": server.baseURL]
        let made = try plan(
            "put {\n  url: {{base}}/things?x=1\n  body: json\n}\n\nheaders {\n  X-Test: yes\n}\n\nbody:json {\n  {\"ok\": true}\n}\n", context: context)
        let response = try await APIClient().send(made)
        XCTAssertEqual(response.status, 200)
        XCTAssertEqual(response.header("x-echo"), "1")
        let echoed = try echo(response)
        XCTAssertEqual(echoed["method"] as? String, "PUT")
        XCTAssertEqual(echoed["path"] as? String, "/things")
        XCTAssertEqual((echoed["query"] as? [String: String])?["x"], "1")
        XCTAssertEqual((echoed["headers"] as? [String: String])?["x-test"], "yes")
        XCTAssertEqual(echoed["body"] as? String, "{\"ok\": true}")
        XCTAssertGreaterThan(response.duration, 0)
        XCTAssertNotNil(response.timeline)
        XCTAssertTrue(response.prettyText.contains("\n  \"method\": \"PUT\""), response.prettyText)
        XCTAssertEqual(response.statusText, "OK")
    }

    func testAnErrorStatusIsAResponseNotAFailure() async throws {
        let response = try await APIClient().send(try plan("get {\n  url: \(server.baseURL)/status/404\n}\n"))
        XCTAssertEqual(response.status, 404)
        XCTAssertEqual(response.statusText, "Not Found")
    }

    func testRedirectsAreFollowedUnlessTheOptionsSayNot() async throws {
        let made = try plan("get {\n  url: \(server.baseURL)/redirect\n}\n")
        let followed = try await APIClient().send(made)
        XCTAssertEqual(followed.status, 200)
        XCTAssertEqual(followed.url?.path, "/echo")
        let stopped = try await APIClient().send(made, options: .init(followRedirects: false))
        XCTAssertEqual(stopped.status, 302)
        XCTAssertEqual(stopped.header("Location"), "/echo")
    }

    /// A collection's client keeps its cookies; another client has none.
    func testCookiesStayWithTheirClient() async throws {
        let client = APIClient()
        _ = try await client.send(try plan("get {\n  url: \(server.baseURL)/cookie/set?session=s1\n}\n"))
        let back = try await client.send(try plan("get {\n  url: \(server.baseURL)/cookie/get\n}\n"))
        XCTAssertEqual(back.text, "session=s1")
        XCTAssertEqual(client.cookies.map(\.name), ["session"])
        let other = try await APIClient().send(try plan("get {\n  url: \(server.baseURL)/cookie/get\n}\n"))
        XCTAssertEqual(other.text, "")
        client.clearCookies()
        XCTAssertEqual(client.cookies, [])
    }

    /// API-G6: the Cookie the session added is said with the response,
    /// and a collection's cookies are listed and deleted one at a time.
    /// API-G7: the headers come as Foundation's dictionary — listed by
    /// name, and the Headers tab says what that loses.
    func testHeadersAreListedByNameAndTheTabSaysWhy() async throws {
        let response = try await APIClient().send(try plan("get {\n  url: \(server.baseURL)/echo\n}\n"))
        let names = response.headers.map { $0.name.lowercased() }
        XCTAssertEqual(names, names.sorted())
        for words in ["sorted by name", "order", "case", "twice"] {
            XCTAssertTrue(APIResponseView.headersNote.contains(words), words)
        }
    }

    @MainActor
    func testTheCookiesSentAreSaidAndCanBeDeleted() async throws {
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("cookies-\(UUID().uuidString)")
        let client = workspace.client(for: root)
        let first = try await client.send(try plan("get {\n  url: \(server.baseURL)/cookie/set?session=s1\n}\n"))
        XCTAssertNil(first.sentCookie, "none kept yet")
        _ = try await client.send(try plan("get {\n  url: \(server.baseURL)/cookie/set?theme=dark\n}\n"))
        let back = try await client.send(try plan("get {\n  url: \(server.baseURL)/cookie/get\n}\n"))
        XCTAssertEqual(back.sentCookie.map { Set($0.components(separatedBy: "; ")) }, ["session=s1", "theme=dark"])
        XCTAssertEqual(workspace.cookies(for: root).map(\.name), ["session", "theme"])
        let session = try XCTUnwrap(workspace.cookies(for: root).first { $0.name == "session" })
        workspace.deleteCookie(session, for: root)
        XCTAssertEqual(workspace.cookies(for: root).map(\.name), ["theme"])
        let after = try await client.send(try plan("get {\n  url: \(server.baseURL)/cookie/get\n}\n"))
        XCTAssertEqual(after.text, "theme=dark")
        workspace.clearCookies(for: root)
        XCTAssertTrue(workspace.cookies(for: root).isEmpty)
        XCTAssertTrue(workspace.cookies(for: nil).isEmpty, "another collection's are its own")
    }

    func testANetworkErrorIsThrown() async throws {
        let closed = E2EEchoServer()
        try closed.start()
        let port = closed.port
        closed.stop()
        do {
            _ = try await APIClient().send(try plan("get {\n  url: http://127.0.0.1:\(port)/\n}\n"), options: .init(timeout: 3))
            XCTFail("a closed port answered")
        } catch {
            XCTAssertTrue(error is URLError)
        }
    }
}
