import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// A .bru file's grpc block made into a call (`GRPCPlan.make`): metadata,
/// auth, messages, .proto files and the client certificate bruno.json
/// names, for the Rust side (`SharedAnswers`, docs/rust-answers.md).
/// Nothing is sent; the collection is written to a folder of the test's own.
final class APIGRPCPlanAnswerTests: XCTestCase {
    nonisolated(unsafe) static let layers: [String: Any] = [
        "collection": ["who": "collection"],
        "environment": ["host": "api.shop.test", "token": "env-token", "pass": "s3cret", "certs": "certs", "id": "42"],
        "folders": [["who": "outer"], ["who": "inner"]],
        "request": [:] as [String: String],
        "runtime": ["started": "1"],
        "processEnv": [:] as [String: String],
    ]

    static let bruno =
        #"{"version": "1", "name": "Shop", "type": "collection", "protobuf": {"protoFiles": [{"path": "protos/shop.proto"}, {"path": "./protos/../other/b.proto"}], "importPaths": [{"path": "protos"}, {"path": "../shared", "enabled": true}, {"path": "off", "enabled": false}]}, "clientCertificates": {"enabled": true, "certs": [{"domain": "*.shop.test", "type": "cert", "certFilePath": "{{certs}}/client.pem", "keyFilePath": " certs/client.key ", "passphrase": "{{pass}}"}, {"domain": "pay.test:8443", "type": "pfx", "pfxFilePath": "/etc/pay.p12", "passphrase": "{{nope}}"}, {"domain": "home.test", "type": "cert", "certFilePath": "~/c.pem", "keyFilePath": ""}, {"domain": "{{host}}", "type": "cert", "certFilePath": "never.pem", "keyFilePath": "never.key"}]}}"#
    static let brunoOff =
        #"{"version": "1", "name": "Shop", "type": "collection", "clientCertificates": {"enabled": false, "certs": [{"domain": "*", "certFilePath": "c.pem", "keyFilePath": "k.pem"}]}}"#

    static func request(url: String, auth: String = "none", method: String = "/shop.Shop/Get", _ more: String = "") -> String {
        "meta {\n  name: Call\n  type: grpc\n}\n\ngrpc {\n  url: \(url)\n  method: \(method)\n  auth: \(auth)\n}\n" + (more.isEmpty ? "" : "\n" + more)
    }

    static let collectionFile =
        "headers {\n  x-collection: {{who}}\n  X-Shared: collection\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{token}}\n}\n\nvars:pre-request {\n  who: collection-file\n}\n"
    static let folderFile =
        "headers {\n  x-shared: folder\n  ~x-off: no\n}\n\nauth {\n  mode: basic\n}\n\nauth:basic {\n  username: ada\n  password: {{pw}}\n}\n\nvars:pre-request {\n  pw: p@ss:word\n}\n"
    static let inheritingFolder = "auth {\n  mode: inherit\n}\n"

    /// name, bruno.json (nil: none), collection.bru then folders, the request.
    static let cases: [(String, String?, [String], String)] = [
        (
            "metadata layered", bruno, [collectionFile, folderFile],
            request(url: "grpc://localhost:50051", "metadata {\n  X-SHARED: request\n  x-who: {{who}}\n  ~x-gone: {{who}}\n  x-missing: {{missing}}\n}\n")
        ),
        ("inherit from the folder", bruno, [collectionFile, folderFile], request(url: "grpc://localhost:50051", auth: "inherit")),
        ("inherit through an inheriting folder", bruno, [collectionFile, inheritingFolder], request(url: "grpc://localhost:50051", auth: "inherit")),
        ("inherit with nothing around", nil, [], request(url: "grpc://localhost:50051", auth: "inherit")),
        ("collection says none", nil, ["auth {\n  mode: none\n}\n"], request(url: "grpc://localhost", auth: "inherit")),
        ("bearer of its own", nil, [], request(url: "grpc://localhost", auth: "bearer", "auth:bearer {\n  token: own-{{id}}\n}\n")),
        ("bearer empty", nil, [], request(url: "grpc://localhost", auth: "bearer", "auth:bearer {\n  token: \n}\n")),
        ("basic", nil, [], request(url: "grpc://localhost", auth: "basic", "auth:basic {\n  username: ünï\n  password: {{pass}}\n}\n")),
        ("basic with nothing", nil, [], request(url: "grpc://localhost", auth: "basic")),
        (
            "api key replaces metadata", nil, [],
            request(url: "grpc://localhost", auth: "apikey", "metadata {\n  x-key: old\n}\n\nauth:apikey {\n  key: X-Key\n  value: {{token}}\n}\n")
        ),
        ("api key without a key", nil, [], request(url: "grpc://localhost", auth: "apikey", "auth:apikey {\n  value: v\n}\n")),
        ("digest isn't sent", nil, [], request(url: "grpc://localhost", auth: "digest")),
        ("oauth2 isn't sent", nil, [], request(url: "grpc://localhost", auth: "oauth2")),
        ("aws isn't sent", nil, [collectionFile, "auth {\n  mode: awsv4\n}\n"], request(url: "grpc://localhost", auth: "inherit")),
        ("an unknown auth is none", nil, [], request(url: "grpc://localhost", auth: "magic")),
        (
            "messages", nil, [],
            request(
                url: "grpc://localhost",
                "body:grpc {\n  name: first\n  content: '''\n    {\"id\": {{id}}, \"name\": \"{{who}}\", \"tags\": [\"a\", true, null, 1.5]}\n  '''\n}\n\nbody:grpc {\n  name: empty\n  content: '''\n    \n  '''\n}\n\nbody:grpc {\n  name: list\n  content: '''\n    [1, 2]\n  '''\n}\n"
            )
        ),
        ("a message that isn't JSON", nil, [], request(url: "grpc://localhost", "body:grpc {\n  name: broken\n  content: '''\n    {\"id\": \n  '''\n}\n")),
        ("a number as a message", nil, [], request(url: "grpc://localhost", "body:grpc {\n  name: n\n  content: '''\n    7\n  '''\n}\n")),
        (
            "its own proto", bruno, [],
            request(url: "grpc://localhost", "grpc:settings {\n  x: y\n}\n").replacingOccurrences(of: "  auth: none\n", with: "  auth: none\n  protoPath: protos/../own.proto\n")
        ),
        ("the collection's protos", bruno, [], request(url: "grpc://localhost")),
        ("no collection, no protos", nil, [], request(url: "grpc://localhost").replacingOccurrences(of: "  auth: none\n", with: "  auth: none\n  protoPath: a.proto\n")),
        ("certificate by wildcard", bruno, [], request(url: "grpcs://{{host}}")),
        ("certificate by host and port", bruno, [], request(url: " pay.test:8443/api/ ")),
        ("not that port", bruno, [], request(url: "pay.test:9443")),
        ("certificate at home", bruno, [], request(url: "https://home.test")),
        ("no certificate without TLS", bruno, [], request(url: "grpc://api.shop.test")),
        ("no certificate for localhost", bruno, [], request(url: "localhost:50051")),
        ("no matching domain", bruno, [], request(url: "grpcs://elsewhere.test")),
        ("certificates switched off", brunoOff, [], request(url: "grpcs://api.shop.test")),
        ("an empty address", bruno, [], request(url: "")),
        ("an address that isn't one", bruno, [], request(url: "grpcs://user@host")),
        ("no method", nil, [], request(url: "grpc://localhost", method: "")),
    ]

    static func shown(_ url: URL?, root: URL) -> Any {
        guard let url else { return NSNull() }
        let path = url.path
        let base = root.standardizedFileURL.path
        let home = NSHomeDirectory()
        let above = root.standardizedFileURL.deletingLastPathComponent().path
        if path.hasPrefix(base + "/") { return "<root>/" + path.dropFirst(base.count + 1) }
        if path.hasPrefix(above + "/") { return "<above>/" + path.dropFirst(above.count + 1) }
        if path.hasPrefix(home + "/") { return "<home>/" + path.dropFirst(home.count + 1) }
        return path
    }

    func testRequestsMadeIntoCalls() throws {
        var answers: [SharedAnswers.Case] = []
        for (name, bruno, files, text) in Self.cases {
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)").appendingPathComponent("Shop")
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: root.deletingLastPathComponent()) }
            if let bruno { try bruno.write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8) }
            let collection = bruno == nil ? nil : BrunoCollection.load(root)
            var context = APIRequestPlan.Context()
            context.collectionFile = files.first.map { BruFile(parsing: $0) }
            context.folderFiles = files.dropFirst().map { BruFile(parsing: $0) }
            context.variables = APIPlanAnswerTests.variables(Self.layers)
            context.collectionRoot = bruno == nil ? nil : root
            let file = BruFile(parsing: text)
            let answer: Any
            do {
                let plan = try GRPCPlan.make(file, context: context, collection: collection)
                let messages = try plan.messages.map { try JSONSerialization.jsonObject(with: JSONEncoder().encode($0), options: .fragmentsAllowed) }
                let endpoint = GRPCConnection.endpoint(plan.address).map { [$0.host, $0.port, $0.tls, $0.prefix] as [Any] }
                answer =
                    [
                        "address": plan.address, "method": plan.method, "metadata": plan.metadata.map { [$0.0, $0.1] }, "messages": messages,
                        "protoFiles": plan.protoFiles.map { Self.shown($0, root: root) }, "importPaths": plan.importPaths.map { Self.shown($0, root: root) },
                        "clientCertificate": plan.clientCertificate.map { source in
                            [
                                "domain": source.domain, "certificate": Self.shown(source.certificate, root: root), "key": Self.shown(source.key, root: root),
                                "bundle": Self.shown(source.bundle, root: root), "passphrase": source.passphrase, "summary": source.summary,
                            ] as [String: Any]
                        } ?? NSNull(),
                        "endpoint": endpoint ?? NSNull(),
                    ] as [String: Any]
            } catch {
                answer = ["problem": error.localizedDescription]
            }
            answers.append(
                SharedAnswers.Case(["name": name, "bruno": bruno ?? NSNull(), "files": files, "text": text, "layers": Self.layers], answer))
        }
        SharedAnswers.check("api", "grpc-plan", answers)
    }
}
