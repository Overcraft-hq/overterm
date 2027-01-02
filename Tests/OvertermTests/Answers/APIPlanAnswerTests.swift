import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// The API client's variables and a request made into what goes out
/// (`APIVariables`, `APIRequestPlan`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). Pure: nothing is sent, no file is read.
final class APIPlanAnswerTests: XCTestCase {
    nonisolated(unsafe) static let layers: [String: Any] = [
        "collection": ["host": "c.example", "who": "collection", "deep": "{{level1}}"],
        "environment": ["host": "e.example", "token": "env-token", "level1": "{{level2}}", "level2": "{{level3}}"],
        "folders": [["who": "outer", "level3": "{{level4}}"], ["who": "inner"]],
        "request": ["id": "42", "loop": "{{loop}}"],
        "runtime": ["started": "1", "level4": "{{level5}}", "level5": "{{level6}}", "level6": "done"],
        "processEnv": ["HOME_URL": "http://p.example"],
    ]

    static func variables(_ layers: [String: Any]) -> APIVariables {
        var vars = APIVariables()
        vars.collection = layers["collection"] as? [String: String] ?? [:]
        vars.environment = layers["environment"] as? [String: String] ?? [:]
        vars.folders = layers["folders"] as? [[String: String]] ?? []
        vars.request = layers["request"] as? [String: String] ?? [:]
        vars.runtime = layers["runtime"] as? [String: String] ?? [:]
        vars.processEnv = layers["processEnv"] as? [String: String] ?? [:]
        return vars
    }

    static let texts = [
        "", "plain", "{{host}}", "{{ host }}", "{{who}}", "{{deep}}", "{{loop}}", "{{missing}}", "{{process.env.HOME_URL}}/x",
        "{{process.env.NOPE}}", "{{$guid}}", "{{$unknown}}", "{{host", "a}}b{{", "{{}}", "{{{host}}}", "x {{id}} y {{id}} z {{missing}} {{other}}",
        "{{token}}{{started}}", "{{ \thost\t }}", "Ünï {{host}} 🙂",
    ]

    func testVariablesFilledIn() {
        let vars = Self.variables(Self.layers)
        SharedAnswers.check(
            "api", "variables",
            Self.texts.map { text in
                let filled = text.contains("{{$guid}}") ? "dynamic" : vars.interpolate(text)
                return SharedAnswers.Case(["layers": Self.layers, "text": text], ["filled": filled, "unresolved": vars.unresolved(in: text)])
            })
    }

    func testPairsAsAMap() {
        let lists: [[BruPair]] = [
            [], [BruPair(key: "a", value: "1"), BruPair(key: "a", value: "2")], [BruPair(key: "@local", value: "x"), BruPair(key: "off", value: "y", enabled: false)],
            [BruPair(key: "@a", value: "1"), BruPair(key: "a", value: "2")],
        ]
        SharedAnswers.check(
            "api", "variables-map",
            lists.map { pairs in SharedAnswers.Case(pairs.map { [$0.key, $0.value, $0.enabled] as [Any] }, APIVariables.map(pairs)) })
    }

    func testPieces() {
        var cases: [SharedAnswers.Case] = []
        for (name, value, address) in [
            ("id", "42", "http://x/users/:id"), ("id", "42", "http://x/users/:id/posts?a=:id#:id"), ("id", "4/2", "http://x/:id"), ("i", "1", "http://x/:id"),
            ("id", "", "http://x/:id/"), ("id", "z", ":id"),
        ] {
            cases.append(SharedAnswers.Case(["piece": "pathParam", "name": name, "value": value, "address": address], APIRequestPlan.replacePathParam(name, with: value, in: address)))
        }
        for address in [
            "", "http://x", "http://x/a b", "http://x/ü", "http://x/%20", "http://x/a?b=c d#e f", "http://x:8080/p?q", "https://user:pw@host/p", "x",
            "http://", "http://[::1]:80/", "http://x/{{a}}", "http://x/a|b", "http://x/\"q\"", "mailto:a@b", "http://x/a%zz", "http://exa mple.com/",
            "http://x/a\\b", "http://x/?a=1&b=2", "http://x/#frag ment", "file:///tmp/x",
        ] {
            for encode in [true, false] {
                cases.append(
                    SharedAnswers.Case(["piece": "makeURL", "address": address, "encode": encode], (APIRequestPlan.makeURL(address, encode: encode)?.absoluteString).map { $0 as Any } ?? NSNull()))
            }
        }
        for text in ["", "a b", "a+b&c=d", "ü🙂", "-._~", "!*'();:@&=+$,/?#[]", "%20"] {
            cases.append(SharedAnswers.Case(["piece": "formEncode", "text": text], APIRequestPlan.formEncode(text)))
        }
        for value in [
            "@file(a.txt)", " @file(/abs/b.png) ", "@file()", "@file(a", "file(a)", "x @contentType(text/plain)", "@file(a.json) @contentType(application/json)", "a @contentType(", "@contentType(x)",
        ] {
            let (rest, type) = APIRequestPlan.splitContentType(value)
            cases.append(
                SharedAnswers.Case(
                    ["piece": "fileValue", "value": value],
                    [
                        "filePath": APIRequestPlan.filePath(value).map { $0 as Any } ?? NSNull(), "value": rest,
                        "contentType": type.map { $0 as Any } ?? NSNull(),
                    ] as [String: Any]))
        }
        let parts = [
            APIRequestPlan.MultipartPart(name: "a", value: "1"), APIRequestPlan.MultipartPart(name: "q\"uote", value: "two\nlines", contentType: "text/plain"),
            APIRequestPlan.MultipartPart(name: "empty"),
        ]
        cases.append(
            SharedAnswers.Case(
                ["piece": "multipart", "boundary": "B"], String(decoding: (try? APIRequestPlan.multipartBody(parts, boundary: "B")) ?? Data(), as: UTF8.self)))
        SharedAnswers.check("api", "plan-pieces", cases)
    }

    /// Requests made with a collection, folders and variables around them.
    static let requests: [(String, [String], String, [String])] = {
        let collection =
            "headers {\n  x-collection: {{who}}\n  x-shared: collection\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{token}}\n}\n\nvars:pre-request {\n  who: collection-file\n}\n"
        let folder = "headers {\n  X-Shared: folder\n}\n\nauth {\n  mode: basic\n}\n\nauth:basic {\n  username: ada\n  password: {{pw}}\n}\n\nvars:pre-request {\n  pw: s3cret\n}\n"
        let inheritFolder = "auth {\n  mode: inherit\n}\n"
        func request(_ method: String, _ url: String, body: String = "none", auth: String = "inherit", _ more: String = "") -> String {
            "meta {\n  name: R\n}\n\n\(method) {\n  url: \(url)\n  body: \(body)\n  auth: \(auth)\n}\n" + (more.isEmpty ? "" : "\n" + more)
        }
        return [
            ("inherit from the folder", [collection, folder], request("get", "{{host}}/users/:id?verbose=true", "params:path {\n  id: {{id}}\n}\n"), []),
            ("inherit through an inheriting folder", [collection, inheritFolder], request("post", "https://{{host}}/x", body: "json", "body:json {\n  {\"who\": \"{{who}}\"}\n}\n"), []),
            ("no auth anywhere", [], request("get", "example.com/a b"), []),
            (
                "bearer of its own", [collection],
                request("delete", "http://x/{{missing}}", auth: "bearer", "headers {\n  X-Missing: {{nope}}\n  ~X-Off: {{off}}\n}\n\nauth:bearer {\n  token: own\n}\n"), ["x-shared"]
            ),
            ("api key in a header", [], request("get", "http://x", auth: "apikey", "auth:apikey {\n  key: X-Key\n  value: {{token}}\n  placement: header\n}\n"), []),
            ("api key in the query", [], request("get", "http://x/p?a=1", auth: "apikey", "auth:apikey {\n  key: api_key\n  value: v 1\n  placement: queryparams\n}\n"), []),
            ("digest isn't sent", [], request("get", "http://x", auth: "digest"), []),
            ("bad url", [], request("get", "{{nothing}}"), []),
            ("empty url", [], request("get", ""), []),
            ("form", [], request("put", "http://x", body: "formUrlEncoded", "body:form-urlencoded {\n  a b: c&d\n  ~off: 1\n  who: {{who}}\n}\n"), []),
            ("text with its own type", [], request("patch", "http://x", body: "text", "headers {\n  content-type: text/x-custom\n}\n\nbody:text {\n  hello {{who}}\n}\n"), []),
            ("xml", [], request("post", "http://x", body: "xml", "body:xml {\n  <a/>\n}\n"), []),
            (
                "graphql", [],
                request("post", "http://x/graphql", body: "graphql", "body:graphql {\n  query { user(id: \"{{id}}\") { name } }\n}\n\nbody:graphql:vars {\n  {\"id\": \"{{id}}\", \"n\": 2}\n}\n"), []
            ),
            ("graphql bad variables", [], request("post", "http://x/graphql", body: "graphql", "body:graphql {\n  query { a }\n}\n\nbody:graphql:vars {\n  {nope\n}\n"), []),
            ("aws profile", [], request("get", "http://x", auth: "awsv4", "auth:awsv4 {\n  profileName: dev\n}\n"), []),
            (
                "aws signed", [],
                request(
                    "post", "https://api.example.com/prod/items/a b/c%2Fd?b=2&a=1&z", body: "json",
                    "headers {\n  X-Amz-Date: old\n  Content-Type: application/json\n}\n\nauth:awsv4 {\n  accessKeyId: AKID\n  secretAccessKey: {{token}}\n  sessionToken: tok\n  service: execute-api\n  region: eu-west-1\n}\n\nbody:json {\n  {\"a\": 1}\n}\n"
                ), []
            ),
            (
                "aws s3, defaults", [],
                request("get", "https://bucket.s3.amazonaws.com:8443/a b/k%2Fey", auth: "awsv4", "auth:awsv4 {\n  accessKeyId: AKID\n  secretAccessKey: s\n  service: s3\n}\n"), []
            ),
            ("aws no service or region", [], request("get", "http://localhost:80/x", auth: "awsv4", "auth:awsv4 {\n  accessKeyId: AKID\n  secretAccessKey: s\n}\n"), []),
            ("aws without a key", [], request("get", "http://x", auth: "awsv4", "auth:awsv4 {\n  secretAccessKey: s\n}\n"), []),
            ("not encoded", [], request("get", "http://x/a b", "settings {\n  encodeUrl: false\n}\n"), []),
            ("basic with nothing", [], request("get", "http://x", auth: "basic"), []),
            ("websocket", [], "ws {\n  url: ws://{{host}}/chat\n  auth: bearer\n}\n\nauth:bearer {\n  token: t\n}\n", []),
            ("collection auth none", ["auth {\n  mode: none\n}\n"], request("get", "http://x"), []),
        ]
    }()

    static func plan(_ file: BruFile, files: [String], removed: [String]) -> APIRequestPlan.Context {
        var context = APIRequestPlan.Context()
        context.collectionFile = files.first.map { BruFile(parsing: $0) }
        context.folderFiles = files.dropFirst().map { BruFile(parsing: $0) }
        context.variables = variables(layers)
        context.removedHeaders = Set(removed)
        context.signedAt = Date(timeIntervalSince1970: 1_700_000_000)
        return context
    }

    func testRequestsMade() {
        SharedAnswers.check(
            "api", "plan",
            Self.requests.map { name, files, text, removed in
                let file = BruFile(parsing: text)
                let context = Self.plan(file, files: files, removed: removed)
                var answer: [String: Any] = [
                    "url": APIRequestPlan.url(file, context: context).map { $0.absoluteString as Any } ?? NSNull(),
                    "unresolved": APIRequestPlan.unresolved(file, context: context),
                    "effectiveAuth": APIRequestPlan.effectiveAuth(file, context: context).1.rawValue,
                ]
                do {
                    let plan = try APIRequestPlan.make(file, context: context)
                    let isGraphQL = file.bodyMode == .graphql
                    answer["plan"] = [
                        "method": plan.method, "url": plan.url.absoluteString, "headers": plan.headers.map { [$0.name, $0.value] },
                        "body": plan.body.map { body in
                            isGraphQL ? (try? JSONSerialization.jsonObject(with: body)) ?? NSNull() : String(decoding: body, as: UTF8.self) as Any
                        } ?? NSNull(),
                        "unresolved": plan.unresolved, "curl": isGraphQL ? "graphql" : plan.curl,
                    ]
                } catch {
                    answer["problem"] = error.localizedDescription
                }
                return SharedAnswers.Case(["name": name, "files": files, "text": text, "removedHeaders": removed, "layers": Self.layers], answer)
            })
    }
}
