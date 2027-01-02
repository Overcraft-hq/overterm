import XCTest

@testable import OvertermCore

/// A Bruno collection read from disk (`BrunoCollection`, `APIItem`,
/// `DotEnv`, `BrunoClientCertificate`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). Each case is a folder's files, written to a
/// temporary folder of the test's own and read back.
final class APICollectionAnswerTests: XCTestCase {
    static let request = "meta {\n  name: %@\n  type: http\n  seq: %@\n}\n\n%@ {\n  url: {{baseUrl}}/x\n}\n"

    static func request(_ name: String, seq: String = "1", method: String = "get", docs: Bool = false) -> String {
        String(format: request, name, seq, method) + (docs ? "\ndocs {\n  Read me.\n}\n" : "")
    }

    static let collections: [[String: String]] = [
        [
            "bruno.json":
                #"{"version": "1", "name": "Shop", "type": "collection", "ignore": ["skip"], "scripts": {"flow": "sequential"}, "protobuf": {"protoFiles": [{"path": "protos/a.proto"}, {"type": "x"}], "importPaths": [{"path": "protos", "enabled": true}, {"path": "off", "enabled": false}, {"path": "other"}]}, "clientCertificates": {"enabled": true, "certs": [{"domain": "*.shop.test", "type": "cert", "certFilePath": "c.pem", "keyFilePath": "k.pem", "passphrase": "{{pass}}"}, {"domain": "  "}, {"domain": "pay.test:8443", "type": "pfx", "pfxFilePath": "p.pfx"}]}}"#,
            "collection.bru": "meta {\n  name: Shop API\n}\n\nauth {\n  mode: bearer\n}\n\ndocs {\n  Shared.\n}\n",
            ".env": "# secrets\nexport TOKEN = abc \nQUOTED=\"a\\nb\"\nSINGLE='x # y'\nCOMMENT=value # note\n=nokey\nnoequals\nEMPTY=\n",
            "Health.bru": request("Health", seq: "3"),
            "Login.bru": request("", seq: "1", method: "post"),
            "Zeta.bru": "meta {\n  name: Zeta\n}\n\nget {\n  url: x\n}\n",
            "alpha.bru": "meta {\n  name: alpha\n}\n\nget {\n  url: x\n}\n",
            "Notes.txt": "not a request",
            "folder.bru": "meta {\n  name: Not a request\n}\n",
            "Docs only.bru": "meta {\n  name: Docs only\n}\n\ndocs {\n  x\n}\n",
            "users/folder.bru": "meta {\n  name: People\n  seq: 2\n}\n\ndocs {\n  Users.\n}\n",
            "users/Get user.bru": request("Get user", seq: "2", docs: true),
            "users/List users.bru": request("List users", seq: "1"),
            "users/Item 10.bru": request("Item 10", seq: "x"),
            "users/Item 9.bru": request("Item 9", seq: "x"),
            "users/deep/Stream.bru": "meta {\n  name: Stream\n  seq: 1\n}\n\ngrpc {\n  url: grpc://x\n}\n",
            "users/deep/Socket.bru": "meta {\n  name: Socket\n  seq: 2\n}\n\nws {\n  url: ws://x\n}\n",
            "orders/Create.bru": request("Create", method: "put"),
            "skip/Hidden.bru": request("Hidden"),
            "node_modules/x/Y.bru": request("Y"),
            ".git/Z.bru": request("Z"),
            ".hidden/W.bru": request("W"),
            "environments/Local.bru": "vars {\n  baseUrl: http://localhost\n}\n",
            "environments/prod 10.bru": "vars {\n}\n",
            "environments/prod 9.bru": "vars {\n}\n",
            "environments/notes.md": "x",
            "environments/Nested/Inner.bru": request("Inner"),
            "empty/.keep": "",
        ],
        ["bruno.json": "not json", "A.bru": request("A")],
        ["bruno.json": #"{"clientCertificates": {"enabled": false, "certs": [{"domain": "x"}]}}"#],
        ["requests/A.bru": request("A")],
    ]

    static func write(_ files: [String: String], to root: URL) throws {
        for (path, text) in files {
            let url = root.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
    }

    static func relative(_ url: URL, _ root: URL) -> String {
        let path = url.standardizedFileURL.path
        let base = root.standardizedFileURL.path
        return path == base ? "" : String(path.dropFirst(base.count + 1))
    }

    static func item(_ item: APIItem, _ root: URL) -> [String: Any] {
        [
            "path": relative(item.url, root), "name": item.name, "method": item.method ?? NSNull(), "seq": item.seq ?? NSNull(),
            "hasDocs": item.hasDocs, "children": item.children.map { $0.map { Self.item($0, root) } } ?? NSNull(),
        ]
    }

    static func certificate(_ it: BrunoClientCertificate) -> [Any] {
        [it.domain, it.type, it.certFilePath, it.keyFilePath, it.pfxFilePath, it.passphrase, it.isPKCS12]
    }

    func testCollectionsRead() throws {
        var cases: [SharedAnswers.Case] = []
        for files in Self.collections {
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)").appendingPathComponent("My Shop")
            try Self.write(files, to: root)
            defer { try? FileManager.default.removeItem(at: root.deletingLastPathComponent()) }
            guard let collection = BrunoCollection.load(root) else {
                cases.append(SharedAnswers.Case(["files": files], NSNull()))
                continue
            }
            cases.append(
                SharedAnswers.Case(
                    ["files": files],
                    [
                        "name": collection.name, "ignore": collection.ignore.sorted(), "scriptFlow": collection.scriptFlow,
                        "protoFiles": collection.protoFiles, "protoImportPaths": collection.protoImportPaths,
                        "clientCertificates": collection.clientCertificates.map(Self.certificate), "tree": Self.item(collection.tree, root),
                        "environments": collection.environments.map { [$0.name, Self.relative($0.url, root)] },
                        "requests": collection.requests.map { Self.relative($0.url, root) },
                        "folders": collection.requests.map { request in collection.folders(containing: request.url).map { Self.relative($0, root) } },
                        "collectionFile": collection.collectionFile?.text ?? NSNull(), "dotEnv": collection.dotEnv,
                        "filtered": ["user", "ZETA", "nothing", "get user.bru", ""].map { query in
                            collection.tree.filtered(query).map { Self.item($0, root) as Any } ?? NSNull()
                        },
                    ]))
        }
        SharedAnswers.check("api", "collection", cases)
    }

    static let checkouts: [[String: String]] = [
        [
            "api/bruno.json": "{}", "api/inner/bruno.json": "{}", "docs/app/api/bruno.json": "{}", "node_modules/x/bruno.json": "{}",
            ".hidden/bruno.json": "{}", "a/b/c/d/e/f/bruno.json": "{}", "a/b/c/d/e/f/g/bruno.json": "{}", "Build/bruno.json": "{}", "z/bruno.json": "{}", "B/bruno.json": "{}",
        ],
        ["bruno.json": "{}", "sub/bruno.json": "{}"],
        ["README.md": "x"],
    ]

    func testCollectionsFoundInACheckout() throws {
        var cases: [SharedAnswers.Case] = []
        for files in Self.checkouts {
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)")
            try Self.write(files, to: root)
            defer { try? FileManager.default.removeItem(at: root) }
            cases.append(SharedAnswers.Case(["files": files], BrunoCollection.find(in: root).map { Self.relative($0, root) }))
        }
        SharedAnswers.check("api", "collection-find", cases)
    }

    func testTheSmallPieces() {
        var cases: [SharedAnswers.Case] = []
        let names = ["b", "A", "a", "Item 10", "Item 9", "item 9", "_x", "Zeta", "é", "e", "10", "9", "x-1", "x 1", "Ab", "aB"]
        cases.append(
            SharedAnswers.Case(
                ["sorted": names], BrunoCollection.sorted(names.map { APIItem(url: URL(fileURLWithPath: "/\($0)"), name: $0) }).map(\.name)))
        let seqs: [(String, Int?)] = [("c", 2), ("a", nil), ("b", 1), ("d", 2), ("e", nil), ("f", -1)]
        cases.append(
            SharedAnswers.Case(
                ["sortedBySeq": seqs.map { [$0.0, $0.1 ?? NSNull()] as [Any] }],
                BrunoCollection.sorted(seqs.map { APIItem(url: URL(fileURLWithPath: "/\($0.0)"), name: $0.0, seq: $0.1) }).map(\.name)))
        let certificate = BrunoClientCertificate(domain: "*.shop.test", type: "cert")
        for (host, port, domain) in [
            ("api.shop.test", 443, nil), ("shop.test", 443, nil), ("API.SHOP.TEST", 443, nil), ("pay.test", 8443, "pay.test:8443"), ("pay.test", 443, "pay.test:8443"),
            ("a.b", 1, "a.b"), ("axb", 1, "a.b"), ("x", 1, "   "), ("h", 80, "*"), ("h", 80, "(h)"),
        ] as [(String, Int, String?)] {
            cases.append(
                SharedAnswers.Case(["host": host, "port": port, "domain": domain ?? NSNull()], certificate.matches(host: host, port: port, domain: domain)))
        }
        for text in ["A=1\r\nB=2", "export  C=3", "D=\"un", "E=\"q\\\"x\"", "F= 'a' ", "G=a #b #c", "H=#x", "I=a#b", "J==k"] {
            cases.append(SharedAnswers.Case(["dotEnv": text], DotEnv.parse(text)))
        }
        SharedAnswers.check("api", "collection-pieces", cases)
    }
}
