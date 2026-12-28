import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// What the API panel offers to start from in a checkout (`APIDiscovery`):
/// the files it finds and what each is, and a source's title, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md). Probing a server is the
/// Rust side's own test, against a server of its own.
final class APIDiscoveryAnswerTests: XCTestCase {
    static let checkouts: [[String: String]] = [
        [
            "openapi.json": #"{"openapi": "3.0.0"}"#, "swagger.yaml": "swagger: '2.0'\n", "docs/api.openapi.yml": "openapi: 3.1.0\n",
            "docs/my-openapi.json": #"{"swagger": "2.0"}"#, "api-docs.json": #"{"openapi": "3"}"#, "Shop.postman_collection.json": "{}",
            "requests/users.http": "GET /users\n", "requests/b.REST": "GET /\n", "package.json": #"{"name": "openapi"}"#, "openapi.txt": "openapi",
            "notes.json": #"{"openapi": "3"}"#, "API-DOCS.YML": "openapi: 3", "swagger.json": #"{"info": {}}"#,
        ],
        [
            "node_modules/x/openapi.json": #"{"openapi": "3"}"#, "build/a.http": "GET /", "dist/a.http": "GET /", "target/a.http": "GET /",
            "vendor/a.http": "GET /", "Pods/a.http": "GET /", "DerivedData/a.http": "GET /", "bruno/a.http": "GET /", ".hidden/a.http": "GET /",
            ".git/a.http": "GET /", "api/bruno.json": "{}", "api/a.http": "GET /", "src/z.http": "GET /",
        ],
        [
            "a/b/c/d/deep.http": "GET /", "a/b/c/d/e/deeper.http": "GET /", "a/b/c/three.http": "GET /", "top.http": "GET /",
        ],
        Dictionary(uniqueKeysWithValues: (0..<25).map { (String(format: "f%02d.http", $0), "GET /") }),
        ["openapi.yaml": String(repeating: " ", count: 4096) + "openapi: 3\n", "swagger.yml": String(repeating: "#", count: 4090) + "swagger"],
    ]

    func testFilesFound() throws {
        var cases: [SharedAnswers.Case] = []
        for files in Self.checkouts {
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)").appendingPathComponent("checkout")
            try APICollectionAnswerTests.write(files, to: root)
            defer { try? FileManager.default.removeItem(at: root.deletingLastPathComponent()) }
            let found = APIDiscovery.findFiles(in: root).map { source -> [String] in
                guard case .file(let url, let kind) = source else { return [] }
                return [APICollectionAnswerTests.relative(url, root), kind.rawValue, source.title]
            }
            let kinds = files.keys.sorted().map { path in
                [path, APIDiscovery.kind(of: root.appendingPathComponent(path))?.rawValue ?? NSNull()] as [Any]
            }
            cases.append(SharedAnswers.Case(["files": files], ["found": found, "kinds": kinds]))
        }
        SharedAnswers.check("api", "discovery-files", cases)
    }

    func testServerTitles() {
        let servers: [(String, String, String)] = [
            ("http://localhost:8000", "http://localhost:8000/openapi.json", "Shop API"), ("http://127.0.0.1:3000", "http://127.0.0.1:3000/v3/api-docs", "An API"),
            ("http://localhost", "http://localhost/swagger.json", "No port"),
        ]
        SharedAnswers.check(
            "api", "discovery-titles",
            servers.map { base, spec, title in
                let source = APIDiscovery.Source.server(base: URL(string: base)!, spec: URL(string: spec)!, title: title)
                return SharedAnswers.Case(["base": base, "spec": spec, "title": title], ["title": source.title, "id": source.id])
            } + [SharedAnswers.Case(["specPaths": true], APIDiscovery.specPaths)])
    }
}
