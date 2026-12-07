import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-N8: a gRPC request called as gRPC wherever a request is run, and a
/// GraphQL or gRPC request's schema as an agent reads it.
@MainActor
final class APISchemaTests: XCTestCase {
    private var dir: URL!
    private var server: E2EEchoServer!
    private var workspace: APIWorkspace!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-schema-\(UUID().uuidString)", isDirectory: true)
        server = E2EEchoServer()
        try server.start()
        func write(_ path: String, _ text: String) throws {
            let url = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        try write("api/bruno.json", #"{"version":"1","name":"Schemas","type":"collection"}"#)
        try write("api/environments/Local.bru", "vars {\n  base: \(server.baseURL)\n}\n")
        try write("api/Graph.bru", BruFile.newGraphQLRequest(name: "Graph", url: "{{base}}/graphql", seq: 1).text)
        try write("api/Plain.bru", BruFile.newRequest(name: "Plain", url: "{{base}}/users", seq: 2).text)
        try write("api/Unreachable.bru", BruFile.newGRPCRequest(name: "Unreachable", url: "http://127.0.0.1:1", seq: 3).text)
        workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.environmentName = "Local"
        APIMCP.askOverride = { _ in "" }
    }

    override func tearDown() async throws {
        APIMCP.askOverride = nil
        server.stop()
        try? FileManager.default.removeItem(at: dir)
    }

    private func text(_ result: [String: Any]) -> String {
        ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    func testAGraphQLRequestsSchemaIsReadByIntrospection() async throws {
        let schema = text(try await APIMCP.call("api_schema", ["request": "Graph"], api: workspace))
        XCTAssertTrue(schema.contains("GraphQL schema — Query: Query, Mutation: Mutation"), schema)
        XCTAssertTrue(schema.contains("posts: [Post!]!"), schema)
        XCTAssertTrue(schema.contains("ADMIN | MEMBER"), schema)
    }

    func testAPlainRequestHasNoSchema() async throws {
        do {
            _ = try await APIMCP.call("api_schema", ["request": "Plain"], api: workspace)
            XCTFail("an HTTP request has no schema")
        } catch {
            XCTAssertTrue("\(error)".contains("neither a GraphQL nor a gRPC request") || error.localizedDescription.contains("neither"), "\(error)")
        }
    }

    /// api_send on a gRPC file is a gRPC call, asked first, never an HTTP
    /// request to its address.
    func testSendOnAGRPCFileCallsGRPC() async throws {
        var asked: [String] = []
        APIMCP.askOverride = { question in
            asked.append(question.title)
            return ""
        }
        let report = text(try await APIMCP.call("api_send", ["request": "Unreachable"], api: workspace))
        XCTAssertTrue(report.hasPrefix("gRPC "), report)
        XCTAssertTrue(report.contains("Error:"), report)
        XCTAssertEqual(asked.count, 1, "a gRPC call is asked, as a POST is")
        XCTAssertTrue(asked.first?.contains("gRPC") == true, "\(asked)")
        XCTAssertNotNil(workspace.grpcResult(for: dir.appendingPathComponent("api/Unreachable.bru"))?.error, "the editor shows the agent's call")
    }

    func testAGRPCResultAsAnHTTPOne() {
        var ok = GRPCResult(method: "/a.B/C", kind: "unary")
        ok.status = 0
        ok.received = [.object(["id": .int(1)])]
        ok.headers = ["content-type: application/grpc"]
        ok.trailers = ["grpc-status: 0"]
        ok.duration = 0.25
        let made = ok.executionResult
        XCTAssertTrue(made.succeeded)
        XCTAssertEqual(made.response?.status, 200)
        XCTAssertEqual(made.response?.duration, 250)
        XCTAssertEqual(made.response?.header("grpc-status"), "0")
        XCTAssertTrue(made.response?.text.contains("\"id\" : 1") == true, made.response?.text ?? "")

        var failed = ok
        failed.status = 5
        failed.statusMessage = "no such user"
        XCTAssertFalse(failed.executionResult.succeeded)
        XCTAssertEqual(failed.executionResult.error, "gRPC NOT_FOUND (5): no such user")

        let unreached = GRPCResult(method: "/a.B/C", error: "Connection refused")
        XCTAssertEqual(unreached.executionResult.error, "Connection refused")
        XCTAssertNil(unreached.executionResult.response)
    }

    func testAGRPCReportMasksCredentialMetadata() {
        var result = GRPCResult(method: "/a.B/C", kind: "unary")
        result.status = 0
        result.headers = ["authorization: Bearer abcdefghijklmnop", "x-request-id: 42"]
        result.received = [.string("hi")]
        let report = APIMCP.grpcReport(result, address: "grpc://localhost:50051", limit: 1000)
        XCTAssertFalse(report.contains("abcdefghijklmnop"), report)
        XCTAssertTrue(report.contains("x-request-id: 42"), report)
        XCTAssertTrue(report.contains("Status: OK (0)"), report)
        XCTAssertTrue(report.contains("Received (1 message)"), report)
    }

    func testAGRPCSchemasMethodsAndMessages() {
        let field = { (name: String, number: Int, type: Int, typeName: String, repeated: Bool) in
            Protobuf.Field(name: name, jsonName: name, number: number, repeated: repeated, type: type, typeName: typeName, proto3Optional: false)
        }
        let request = Protobuf.Message(fullName: ".users.Get", fields: [field("id", 1, 9, "", false)], isMapEntry: false, oneofs: [])
        let user = Protobuf.Message(
            fullName: ".users.User",
            fields: [field("name", 1, 9, "", false), field("tags", 2, 9, "", true), field("role", 3, 14, ".users.Role", false)], isMapEntry: false, oneofs: [])
        let file = Protobuf.File(
            name: "users.proto", package: "users", dependencies: [], messages: [request, user],
            enums: [Protobuf.Enum(fullName: ".users.Role", values: [(name: "ADMIN", number: 0), (name: "MEMBER", number: 1)])],
            services: [
                Protobuf.Service(
                    fullName: "users.Users",
                    methods: [Protobuf.Method(name: "Get", input: ".users.Get", output: ".users.User", clientStreaming: false, serverStreaming: true)])
            ])
        let text = APISchemaText.grpc(Protobuf.Registry([file]), method: "/users.Users/Get")
        XCTAssertTrue(text.hasPrefix("The request calls /users.Users/Get."), text)
        XCTAssertTrue(text.contains("/users.Users/Get(users.Get) returns (stream users.User) — server-streaming"), text)
        XCTAssertTrue(text.contains("tags: repeated string = 2"), text)
        XCTAssertTrue(text.contains("role: users.Role = 3"), text)
        XCTAssertTrue(text.contains("enum users.Role { ADMIN | MEMBER }"), text)
        XCTAssertTrue(APISchemaText.grpc(Protobuf.Registry([file]), method: "/users.Users/Nope").hasPrefix("The request's method /users.Users/Nope isn't"))
    }
}
