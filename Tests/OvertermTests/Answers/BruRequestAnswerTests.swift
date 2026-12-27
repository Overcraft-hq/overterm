import XCTest

@testable import OvertermCore

/// What a request file says (`BruFile`'s request extension) and how an edit
/// is written, for the Rust side (`SharedAnswers`, docs/rust-answers.md).
final class BruRequestAnswerTests: XCTestCase {
    static let files: [String] =
        BruFileAnswerTests.files + [
            BruFile.newGRPCRequest(name: "Say hello", url: "grpc://localhost:50051", seq: 2).text,
            BruFile.newWebSocketRequest(name: "Chat", url: "ws://localhost:8080/chat", seq: 4).text,
            BruFile.newGraphQLRequest(name: "Users", url: "{{baseUrl}}/graphql", seq: 5).text,
            "meta {\n  name: Folder\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{token}}\n}\n",
            "vars {\n  baseUrl: http://localhost:3000\n  ~old: x\n}\n\nvars:secret [\n  token\n]\n",
            "post {\n  url: x\n  body: formUrlEncoded\n  auth: apikey\n}\n\nbody:form-urlencoded {\n  a: 1\n}\n\nsettings {\n  encodeUrl: false\n  timeout: 2500\n  maxRedirects: 0\n}\n",
            "ws {\n  url: ws://x\n}\n\nbody:ws {\n  name: m\n  type: text\n  selected: true\n  content: '''\n    hi\n  '''\n}\n\nsettings {\n  keepAliveInterval: 30000\n}\n",
            "grpc {\n  url: grpc://x\n  method: /a.B/C\n  methodType: server-streaming\n  protoPath: protos/a.proto\n  auth: bearer\n}\n\nmetadata {\n  k: v\n}\n",
            "patch {\n  url: x\n  body: graphql\n  auth: digest\n}\n\nbody:graphql {\n  query { a }\n}\n\nbody:graphql:vars {\n  {\"a\": 1}\n}\n\nsettings {\n  followRedirects: false\n}\n",
        ]

    func testWhatARequestFileSays() {
        SharedAnswers.check("api", "bru-request", Self.files.map { SharedAnswers.Case(["text": $0], Self.model(BruFile(parsing: $0))) })
    }

    static func pairs(_ pairs: [BruPair]) -> [[Any]] { pairs.map { [$0.key, $0.value, $0.enabled] } }

    static func model(_ file: BruFile) -> [String: Any] {
        var out: [String: Any] = [
            "name": file.name, "requestType": file.requestType, "seq": file.seq ?? NSNull(), "isRequest": file.isRequest, "isGRPC": file.isGRPC,
            "isWebSocket": file.isWebSocket, "method": file.method, "url": file.url, "bodyMode": file.bodyMode.rawValue,
            "authMode": file.authMode.rawValue, "defaultAuthMode": file.defaultAuthMode.rawValue, "queryParams": pairs(file.queryParams),
            "pathParams": pairs(file.pathParams), "headers": pairs(file.headers), "formFields": pairs(file.formFields),
            "multipartFields": pairs(file.multipartFields), "graphQLVariables": file.graphQLVariables ?? NSNull(),
            "preRequestVars": pairs(file.preRequestVars), "postResponseVars": pairs(file.postResponseVars), "assertions": pairs(file.assertions),
            "preRequestScript": file.preRequestScript ?? NSNull(), "postResponseScript": file.postResponseScript ?? NSNull(),
            "tests": file.tests ?? NSNull(), "docs": file.docs ?? NSNull(), "encodesURL": file.encodesURL,
            "requestTimeout": file.requestTimeout ?? NSNull(), "followsRedirects": file.followsRedirects.map { $0 as Any } ?? NSNull(),
            "variables": pairs(file.variables), "secretNames": file.secretNames, "grpcURL": file.grpcURL, "grpcMethod": file.grpcMethod,
            "grpcMethodType": file.grpcMethodType, "protoPath": file.protoPath, "grpcAuthMode": file.grpcAuthMode.rawValue,
            "metadata": pairs(file.metadata), "grpcMessages": file.grpcMessages.map { [$0.name, $0.content] },
            "webSocketMessages": file.webSocketMessages.map { [$0.name, $0.type, $0.content, $0.selected] as [Any] },
            "keepAliveInterval": file.keepAliveInterval ?? NSNull(),
        ]
        var bodies: [String: Any] = [:]
        for mode in BruFile.BodyMode.allCases { bodies[mode.rawValue] = file.body(mode) ?? NSNull() }
        out["bodies"] = bodies
        var auths: [String: Any] = [:]
        for mode in BruFile.AuthMode.allCases { auths[mode.rawValue] = pairs(file.auth(mode)) }
        out["auths"] = auths
        return out
    }

    /// Each edit on its own, on the request file and on an empty one.
    static let edits: [(String, @Sendable (inout BruFile) -> Void)] = [
        ("name=Renamed", { $0.name = "Renamed" }), ("seq=nil", { $0.seq = nil }), ("seq=9", { $0.seq = 9 }), ("method=PUT", { $0.method = "PUT" }),
        ("method=bogus", { $0.method = "bogus" }), ("url=http://new", { $0.url = "http://new" }), ("bodyMode=xml", { $0.bodyMode = .xml }),
        ("authMode=basic", { $0.authMode = .basic }), ("defaultAuthMode=bearer", { $0.defaultAuthMode = .bearer }),
        ("queryParams", { $0.queryParams = [BruPair(key: "q", value: "1")] }), ("headers=[]", { $0.headers = [] }),
        ("setAuth bearer", { $0.setAuth(.bearer, [BruPair(key: "token", value: "t")]) }), ("setBody json", { $0.setBody(.json, "{}") }),
        ("setBody none", { $0.setBody(.none, "x") }), ("graphQLVariables", { $0.graphQLVariables = "{}" }),
        ("preRequestScript empty", { $0.preRequestScript = "" }), ("tests=x", { $0.tests = "test()" }), ("docs=nil", { $0.docs = nil }),
        ("encodesURL=false", { $0.encodesURL = false }), ("requestTimeout=500", { $0.requestTimeout = 500 }), ("requestTimeout=nil", { $0.requestTimeout = nil }),
        ("followsRedirects=true", { $0.followsRedirects = true }), ("followsRedirects=false", { $0.followsRedirects = false }),
        ("followsRedirects=nil", { $0.followsRedirects = nil }), ("variables", { $0.variables = [BruPair(key: "a", value: "b")] }),
        ("secretNames", { $0.secretNames = ["token"] }), ("grpcURL", { $0.grpcURL = "grpc://y" }), ("grpcMethod empty", { $0.grpcMethod = "" }),
        ("grpcMethodType", { $0.grpcMethodType = "bidi-streaming" }), ("protoPath", { $0.protoPath = "x.proto" }), ("grpcAuthMode", { $0.grpcAuthMode = .apikey }),
        ("metadata", { $0.metadata = [BruPair(key: "m", value: "1")] }),
        ("grpcMessages", { $0.grpcMessages = [BruFile.GRPCMessage(name: "a", content: "{}"), BruFile.GRPCMessage(name: "b", content: "x\ny")] }),
        (
            "webSocketMessages",
            {
                $0.webSocketMessages = [
                    BruFile.WebSocketMessage(name: "a", type: "", content: "x"), BruFile.WebSocketMessage(name: "b", content: "{}", selected: true),
                ]
            }
        ),
    ]

    func testEditsAsBrunoWritesThem() {
        var cases: [SharedAnswers.Case] = []
        for index in [0, 3, 15, 16, 20, 21, 22, 23] {
            for (name, edit) in Self.edits {
                var file = BruFile(parsing: Self.files[index])
                edit(&file)
                cases.append(SharedAnswers.Case(["text": Self.files[index], "edit": name], file.text))
            }
        }
        SharedAnswers.check("api", "bru-request-edit", cases)
    }

    func testNewFiles() {
        let made: [(String, BruFile)] = [
            ("request get", BruFile.newRequest(name: "List", url: "{{baseUrl}}/users", seq: 1)),
            ("request POST", BruFile.newRequest(name: "Make", method: "POST", seq: 2)),
            ("graphql", BruFile.newGraphQLRequest(name: "G", seq: 3)), ("grpc", BruFile.newGRPCRequest(name: "R", seq: 4)),
            ("ws", BruFile.newWebSocketRequest(name: "W", seq: 5)),
        ]
        SharedAnswers.check("api", "bru-new", made.map { SharedAnswers.Case(["made": $0.0], $0.1.text) })
    }
}
